use super::model::{
    self, Attached, Claim, ClaimStatus, Decision, IN_CONTEXT, Item, ItemState, LegacySession,
    MAX_CANDIDATES, MAX_CHECK, MAX_DECISION_FILES, MAX_GOAL, MAX_ITEM, MAX_SUMMARY, NewClaim,
    NewDecision, Operation, Session, Takeover, Update, invalid, required_text, valid_item_id,
};
use crate::stamp::Stamp;
use crate::state::StateDir;
use precept_core::operator::SessionCaps;
use precept_ipc::Error;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{collections::HashMap, sync::Mutex};

#[derive(Deserialize)]
struct Version {
    format: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileV2 {
    format: u32,
    sessions: Vec<Session>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileV1 {
    #[serde(rename = "format")]
    _format: u32,
    sessions: Vec<LegacySession>,
}

const MAX_SESSION_FILE: u64 = 4 * 1024 * 1024;

fn continuation_texts(sessions: &[Session]) -> HashMap<String, String> {
    sessions
        .iter()
        .flat_map(|session| {
            session
                .items
                .iter()
                .filter(|item| !item.text.is_empty())
                .map(|item| (format!("{}/{}", session.id, item.id), item.text.clone()))
        })
        .collect()
}

fn resolve_continuation_text(sessions: &mut [Session]) -> Result<(), Error> {
    let mut texts = continuation_texts(sessions);
    while sessions
        .iter()
        .any(|session| session.items.iter().any(|item| item.text.is_empty()))
    {
        let mut progress = false;
        for session in &mut *sessions {
            for item in session.items.iter_mut().filter(|item| item.text.is_empty()) {
                let Some(text) = item
                    .continues
                    .as_ref()
                    .and_then(|link| texts.get(link))
                    .cloned()
                else {
                    continue;
                };
                item.text = text;
                texts.insert(format!("{}/{}", session.id, item.id), item.text.clone());
                progress = true;
            }
        }
        if !progress {
            return Err(Error::Unavailable);
        }
    }
    Ok(())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn generated_id() -> Result<String, Error> {
    let mut nonce = [0_u8; 4];
    getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
    Ok(nonce.iter().map(|b| format!("{b:02x}")).collect())
}

fn unique_id(items: &[Item]) -> Result<String, Error> {
    for _ in 0..32 {
        let id = generated_id()?;
        if !items.iter().any(|item| item.id == id) {
            return Ok(id);
        }
    }
    Err(Error::Unavailable)
}

fn file_name(project: &str) -> String {
    format!("sessions-{project}.json")
}

pub struct Sessions {
    lock: Mutex<()>,
}

impl Sessions {
    pub fn new() -> Self {
        Self {
            lock: Mutex::new(()),
        }
    }

    fn load(state: &StateDir, project: &str) -> Result<Vec<Session>, Error> {
        let Some(text) = state.read_bounded(&file_name(project), MAX_SESSION_FILE)? else {
            return Ok(Vec::new());
        };
        let version: Version = serde_json::from_str(&text).map_err(|_| Error::Unavailable)?;
        let mut sessions = match version.format {
            1 => {
                let file: FileV1 = serde_json::from_str(&text).map_err(|_| Error::Unavailable)?;
                file.sessions
                    .into_iter()
                    .map(LegacySession::into_session)
                    .collect()
            }
            2 => {
                let file: FileV2 = serde_json::from_str(&text).map_err(|_| Error::Unavailable)?;
                file.sessions
            }
            _ => return Err(Error::Unavailable),
        };
        if sessions.len() > SessionCaps::MAX_SESSIONS {
            return Err(Error::Unavailable);
        }
        resolve_continuation_text(&mut sessions)?;
        for session in &mut sessions {
            for (index, item) in session.items.iter_mut().enumerate() {
                if let Some(owner) = &item.owner {
                    item.owner = model::owner(owner, &format!("items[{index}].owner"))?;
                }
            }
            model::validate_items_bounded(&session.items, SessionCaps::MAX_ITEMS)?;
        }
        Ok(sessions)
    }

    fn ensure_new_session_capacity(
        sessions: &[Session],
        max_sessions: usize,
        continued: Option<&str>,
    ) -> Result<(), Error> {
        if sessions.len() < max_sessions {
            return Ok(());
        }
        let frees_slot = sessions.iter().any(|session| {
            session.status == "closed"
                || session.continued_by.is_some()
                || Some(session.id.as_str()) == continued
        });
        if sessions.len() == max_sessions && frees_slot {
            return Ok(());
        }
        Err(invalid(
            "max_sessions",
            format!(
                "all {max_sessions} session slots contain open sessions or handovers waiting for pickup; close a stale session or continue one with start_session continues_session"
            ),
        ))
    }

    fn save(
        state: &StateDir,
        project: &str,
        mut sessions: Vec<Session>,
        keep: Option<&str>,
        max_sessions: usize,
    ) -> Result<(), Error> {
        sessions.sort_by(|a, b| {
            b.updated_ms
                .cmp(&a.updated_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        while sessions.len() > max_sessions {
            let Some(at) = sessions.iter().rposition(|s| {
                Some(s.id.as_str()) != keep && (s.status == "closed" || s.continued_by.is_some())
            }) else {
                break;
            };
            sessions.remove(at);
        }
        // Keep the inherited text at its source while that session exists.
        // Persist local edits and materialize the text if retention or deletion
        // removed the source.
        let texts = continuation_texts(&sessions);
        for session in &mut sessions {
            let Some(parent) = session.continues_session.as_deref() else {
                continue;
            };
            for item in &mut session.items {
                if let Some(link) = &item.continues
                    && link
                        .split_once('/')
                        .is_some_and(|(source, _)| source == parent)
                    && texts.get(link) == Some(&item.text)
                {
                    item.text.clear();
                }
            }
        }
        let body = serde_json::to_vec(&FileV2 {
            format: 2,
            sessions,
        })
        .map_err(|_| Error::Unavailable)?;
        state.write_bounded(&file_name(project), &body, MAX_SESSION_FILE)
    }

    pub fn list(&self, state: &StateDir, project: &str) -> Result<Vec<Session>, Error> {
        let _held = self.lock.lock().unwrap();
        let mut sessions = Self::load(state, project)?;
        sessions.sort_by_key(|s| std::cmp::Reverse(s.updated_ms));
        Ok(sessions)
    }

    pub fn get(&self, state: &StateDir, project: &str, id: &str) -> Result<Session, Error> {
        let _held = self.lock.lock().unwrap();
        Self::load(state, project)?
            .into_iter()
            .find(|session| session.id == id)
            .ok_or(Error::NotFound)
    }

    /// Sessions a new start might continue instead: those waiting for
    /// pickup, and open ones of other conversations, newest first.
    pub fn candidates(&self, state: &StateDir, project: &str, except: &str) -> Vec<Session> {
        let mut sessions: Vec<Session> = self
            .list(state, project)
            .unwrap_or_default()
            .into_iter()
            .filter(|s| s.id != except && s.status != "closed" && s.continued_by.is_none())
            .collect();
        sessions.sort_by_key(|s| (rank(s), std::cmp::Reverse(s.updated_ms)));
        sessions.truncate(MAX_CANDIDATES);
        sessions
    }

    #[cfg(test)]
    pub fn start(
        &self,
        state: &StateDir,
        project: &str,
        update: Update,
        stamp: Stamp,
    ) -> Result<Session, Error> {
        self.start_with_attached(state, project, update, stamp, None)
    }

    #[cfg(test)]
    pub fn start_with_attached(
        &self,
        state: &StateDir,
        project: &str,
        update: Update,
        stamp: Stamp,
        attached: Option<Attached>,
    ) -> Result<Session, Error> {
        self.start_with_caps(
            state,
            project,
            update,
            stamp,
            attached,
            SessionCaps::default(),
        )
    }

    pub fn start_with_caps(
        &self,
        state: &StateDir,
        project: &str,
        update: Update,
        stamp: Stamp,
        attached: Option<Attached>,
        caps: SessionCaps,
    ) -> Result<Session, Error> {
        if update.operations.is_some() {
            return Err(invalid("operations", "not allowed when starting a session"));
        }
        if update.summary.is_some() {
            return Err(invalid("summary", "not allowed when starting a session"));
        }
        if update.claims.is_some() || update.outcome.is_some() {
            return Err(invalid(
                if update.claims.is_some() {
                    "claims"
                } else {
                    "outcome"
                },
                "only allowed when closing a session",
            ));
        }
        if update.id.is_some() && update.continues_session.is_some() {
            return Err(invalid(
                "continues_session",
                "cannot be combined with resume_session_id",
            ));
        }
        let constraints = constraints(
            update.constraints.as_deref().unwrap_or_default(),
            caps.max_constraints,
        )?;
        let conversation = update
            .conversation
            .as_deref()
            .map(|value| model::text(value, 128, "conversation_id"))
            .transpose()?
            .flatten();
        let agent = update
            .client
            .as_deref()
            .and_then(crate::activity::client_label);
        let has_items = update.items.is_some();
        let initial = update.items.unwrap_or_default();
        let _held = self.lock.lock().unwrap();
        let mut all = Self::load(state, project)?;
        let now = now_ms();

        // Explicit continuation: atomically hand over the old session and start
        // a new one carrying open items (as `continues` links), constraints and
        // active decisions, with mutual pointers between the two sessions.
        if let Some(old_id) = update.continues_session.as_deref() {
            let expected = update
                .expected_rev
                .ok_or_else(|| invalid("expected_rev", "required when continuing a session"))?;
            let old_index = all
                .iter()
                .position(|s| s.id == old_id)
                .ok_or(Error::NotFound)?;
            if expected != all[old_index].rev {
                return Err(Error::Conflict);
            }
            if !matches!(all[old_index].status.as_str(), "open" | "handover")
                || all[old_index].continued_by.is_some()
            {
                return Err(Error::InvalidTransition);
            }
            if conversation.is_some()
                && all
                    .iter()
                    .any(|s| s.id != old_id && s.status == "open" && s.conversation == conversation)
            {
                return Err(invalid(
                    "conversation_id",
                    "this conversation already records an open session; close or hand it over first",
                ));
            }
            let goal = match update.goal.as_deref() {
                Some(raw) => required_text(raw, MAX_GOAL, "goal")?,
                None => all[old_index].goal.clone(),
            };
            let old_items = &all[old_index].items;
            let mut pending: Vec<&Item> = old_items
                .iter()
                .filter(|item| {
                    matches!(
                        item.state,
                        ItemState::Todo | ItemState::Doing | ItemState::Blocked
                    )
                })
                .collect();
            let mut carried_ids = std::collections::HashSet::new();
            // A deferred dependency still blocks an open item. Carry it and
            // its unfinished prerequisites with the rest of the linked work.
            while let Some(item) = pending.pop() {
                if item.state != ItemState::Done && carried_ids.insert(item.id.as_str()) {
                    pending.extend(
                        old_items
                            .iter()
                            .filter(|dep| item.depends_on.contains(&dep.id)),
                    );
                }
            }
            let mut items: Vec<Item> = old_items
                .iter()
                .filter(|item| carried_ids.contains(item.id.as_str()))
                .map(|item| Item {
                    id: item.id.clone(),
                    text: item.text.clone(),
                    kind: item.kind,
                    state: item.state,
                    depends_on: item
                        .depends_on
                        .iter()
                        .filter(|dep| carried_ids.contains(dep.as_str()))
                        .cloned()
                        .collect(),
                    owner: item.owner.clone(),
                    blocked_reason: item.blocked_reason.clone(),
                    changed_on: Some(stamp.clone()),
                    reconciled: false,
                    continues: Some(format!("{old_id}/{}", item.id)),
                })
                .collect();
            let known = continuable(&all, None);
            if items.len() + initial.len() > caps.max_items {
                return Err(invalid(
                    "items",
                    format!(
                        "at most {} items; continue into a new session with start_session continues_session",
                        caps.max_items
                    ),
                ));
            }
            for (index, new) in initial.into_iter().enumerate() {
                check_continues(new.continues.as_deref(), &known, &format!("items[{index}]"))?;
                let id = match new.id.as_deref() {
                    Some(id) if valid_item_id(id) => id.to_owned(),
                    Some(_) => {
                        return Err(invalid(
                            "items.id",
                            "use at most 24 lowercase letters, digits or hyphens",
                        ));
                    }
                    None => unique_id(&items)?,
                };
                let mut item = new.into_item(id, agent.clone());
                item.changed_on = Some(stamp.clone());
                items.push(item);
            }
            model::validate_items_bounded(&items, caps.max_items)?;

            let mut merged_constraints = all[old_index].constraints.clone();
            let mut added_constraints = false;
            for text in constraints {
                if !merged_constraints.contains(&text) {
                    merged_constraints.push(text);
                    added_constraints = true;
                }
            }
            if added_constraints && merged_constraints.len() > caps.max_constraints {
                return Err(invalid(
                    "constraints",
                    format!(
                        "at most {} constraints; remove one with unconstrain or continue into a new session with start_session continues_session",
                        caps.max_constraints
                    ),
                ));
            }

            let new_item_ids: std::collections::HashSet<&str> =
                items.iter().map(|i| i.id.as_str()).collect();
            // Carry the most recent active decisions (at most caps.max_decisions,
            // so a chain of continuations stays bounded); older ones stay
            // readable in the continued session.
            let mut active: Vec<&Decision> = all[old_index]
                .decisions
                .iter()
                .filter(|d| d.is_active())
                .collect();
            if active.len() > caps.max_decisions {
                active.sort_by_key(|d| d.at_ms);
                active.drain(..active.len() - caps.max_decisions);
            }
            let decisions: Vec<Decision> = active
                .into_iter()
                .map(|d| Decision {
                    id: d.id.clone(),
                    text: d.text.clone(),
                    reason: d.reason.clone(),
                    files: d.files.clone(),
                    item: d
                        .item
                        .as_ref()
                        .filter(|id| new_item_ids.contains(id.as_str()))
                        .cloned(),
                    supersedes: None,
                    superseded_by: None,
                    by: d.by.clone(),
                    at_ms: d.at_ms,
                    on: d.on.clone(),
                    carried: true,
                    landed: None,
                })
                .collect();

            let mut nonce = [0_u8; 8];
            getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
            let new_id: String = nonce.iter().map(|b| format!("{b:02x}")).collect();

            Self::ensure_new_session_capacity(&all, caps.max_sessions, Some(old_id))?;

            // Mutate old session: close as handover and point to the new one.
            let old = &mut all[old_index];
            let was_open = old.status == "open";
            old.status = "handover".into();
            old.continued_by = Some(new_id.clone());
            old.updated_ms = now;
            old.updated_on = Some(stamp.clone());
            old.rev += 1;
            if was_open && let Some(attached) = attached {
                old.attached = Some(attached);
            }
            for item in &mut old.items {
                if item.state == ItemState::Doing {
                    item.state = ItemState::Todo;
                    item.blocked_reason = None;
                    item.changed_on = Some(stamp.clone());
                }
            }

            let session = Session {
                id: new_id,
                agent,
                conversation,
                status: "open".into(),
                started_ms: now,
                updated_ms: now,
                closed_ms: None,
                goal,
                items,
                summary: None,
                rev: 1,
                constraints: merged_constraints,
                claims: vec![],
                takeovers: vec![],
                attached: None,
                decisions,
                started_on: Some(stamp.clone()),
                updated_on: Some(stamp),
                closed_on: None,
                abandoned: None,
                continues_session: Some(old_id.to_owned()),
                continued_by: None,
            };
            all.push(session.clone());
            Self::save(state, project, all, Some(&session.id), caps.max_sessions)?;
            return Ok(session);
        }

        let goal = required_text(update.goal.as_deref().unwrap_or(""), MAX_GOAL, "goal")?;
        if let Some(id) = update.id.as_deref() {
            if has_items {
                return Err(invalid(
                    "items",
                    "not allowed when resuming an existing session",
                ));
            }
            let expected = update
                .expected_rev
                .ok_or_else(|| invalid("expected_rev", "required when resuming a session"))?;
            // A conversation works in one session at a time.
            if conversation.is_some()
                && all
                    .iter()
                    .any(|s| s.id != id && s.status == "open" && s.conversation == conversation)
            {
                return Err(invalid(
                    "conversation_id",
                    "this conversation already records an open session; close or hand it over first",
                ));
            }
            let session = all
                .iter_mut()
                .find(|session| session.id == id)
                .ok_or(Error::NotFound)?;
            if !matches!(session.status.as_str(), "open" | "handover")
                || session.continued_by.is_some()
            {
                return Err(Error::InvalidTransition);
            }
            if expected != session.rev {
                return Err(Error::Conflict);
            }
            // An explicit resume is a takeover: who continued, when, on what.
            session.takeovers.push(Takeover {
                by: agent.clone(),
                at_ms: now,
                on: stamp.clone(),
                from: session.status.clone(),
                conversation: conversation.clone(),
            });
            // The taking conversation now owns it; the one that handed it
            // over no longer finds it as its own.
            if conversation.is_some() {
                session.conversation = conversation;
            }
            if session.takeovers.len() > caps.max_takeovers {
                let excess = session.takeovers.len() - caps.max_takeovers;
                session.takeovers.drain(..excess);
            }
            session.status = "open".into();
            for item in &mut session.items {
                item.reconciled = false;
            }
            session.goal = goal;
            let mut added_constraints = false;
            for text in constraints {
                if !session.constraints.contains(&text) {
                    session.constraints.push(text);
                    added_constraints = true;
                }
            }
            if added_constraints && session.constraints.len() > caps.max_constraints {
                return Err(invalid(
                    "constraints",
                    format!(
                        "at most {} constraints; remove one with unconstrain or continue into a new session with start_session continues_session",
                        caps.max_constraints
                    ),
                ));
            }
            session.updated_ms = now;
            session.updated_on = Some(stamp.clone());
            session.rev += 1;
            let found = session.clone();
            Self::save(state, project, all, Some(&found.id), caps.max_sessions)?;
            return Ok(found);
        }
        if conversation.is_some()
            && let Some(session) = all.iter_mut().find(|session| {
                session.status == "open"
                    && session.conversation == conversation
                    && session.agent == agent
            })
        {
            if has_items {
                return Err(invalid(
                    "items",
                    "not allowed when resuming a conversation; update the existing session",
                ));
            }
            if update.expected_rev.is_some_and(|rev| rev != session.rev) {
                return Err(Error::Conflict);
            }
            if !constraints.is_empty() {
                return Err(invalid(
                    "constraints",
                    "not allowed when resuming a conversation; use a constrain operation",
                ));
            }
            session.goal = goal;
            session.updated_ms = now;
            session.updated_on = Some(stamp.clone());
            session.rev += 1;
            let found = session.clone();
            Self::save(state, project, all, Some(&found.id), caps.max_sessions)?;
            return Ok(found);
        }
        if update.expected_rev.is_some() {
            return Err(invalid(
                "expected_rev",
                "only allowed when resuming or continuing an existing session",
            ));
        }
        if initial.len() > caps.max_items {
            return Err(invalid(
                "items",
                format!(
                    "at most {} items; continue into a new session with start_session continues_session",
                    caps.max_items
                ),
            ));
        }
        let known = continuable(&all, None);
        let mut items = Vec::with_capacity(initial.len());
        for (index, new) in initial.into_iter().enumerate() {
            check_continues(new.continues.as_deref(), &known, &format!("items[{index}]"))?;
            let id = match new.id.as_deref() {
                Some(id) if valid_item_id(id) => id.to_owned(),
                Some(_) => {
                    return Err(invalid(
                        "items.id",
                        "use at most 24 lowercase letters, digits or hyphens",
                    ));
                }
                None => unique_id(&items)?,
            };
            let mut item = new.into_item(id, agent.clone());
            item.changed_on = Some(stamp.clone());
            items.push(item);
        }
        model::validate_items_bounded(&items, caps.max_items)?;
        let mut nonce = [0_u8; 8];
        getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
        let session = Session {
            id: nonce.iter().map(|b| format!("{b:02x}")).collect(),
            agent,
            conversation,
            status: "open".into(),
            started_ms: now,
            updated_ms: now,
            closed_ms: None,
            goal,
            items,
            summary: None,
            rev: 1,
            constraints,
            claims: vec![],
            takeovers: vec![],
            attached: None,
            decisions: vec![],
            started_on: Some(stamp.clone()),
            updated_on: Some(stamp),
            closed_on: None,
            abandoned: None,
            continues_session: None,
            continued_by: None,
        };
        Self::ensure_new_session_capacity(&all, caps.max_sessions, None)?;
        all.push(session.clone());
        Self::save(state, project, all, Some(&session.id), caps.max_sessions)?;
        Ok(session)
    }

    #[cfg(test)]
    pub fn update(
        &self,
        state: &StateDir,
        project: &str,
        update: Update,
        close: bool,
        stamp: Stamp,
        attached: Option<Attached>,
    ) -> Result<Session, Error> {
        Ok(self
            .update_detailed(state, project, update, close, stamp, attached)?
            .0)
    }

    #[cfg(test)]
    pub fn update_detailed(
        &self,
        state: &StateDir,
        project: &str,
        update: Update,
        close: bool,
        stamp: Stamp,
        attached: Option<Attached>,
    ) -> Result<(Session, Vec<String>, Vec<String>), Error> {
        self.update_detailed_with_caps(
            state,
            project,
            update,
            close,
            stamp,
            || attached,
            SessionCaps::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_detailed_with_caps(
        &self,
        state: &StateDir,
        project: &str,
        update: Update,
        close: bool,
        stamp: Stamp,
        attached: impl FnOnce() -> Option<Attached>,
        caps: SessionCaps,
    ) -> Result<(Session, Vec<String>, Vec<String>), Error> {
        let id = update
            .id
            .as_deref()
            .ok_or_else(|| invalid("session_id", "required"))?;
        let expected = update
            .expected_rev
            .ok_or_else(|| invalid("expected_rev", "required"))?;
        if update.continues_session.is_some() {
            return Err(invalid(
                "continues_session",
                "only allowed when starting a session",
            ));
        }
        if update.items.is_some() {
            return Err(invalid(
                "items",
                "not allowed when updating a session; use an add operation",
            ));
        }
        if update.conversation.is_some() {
            return Err(invalid(
                "conversation_id",
                "not allowed when updating a session",
            ));
        }
        if update.constraints.is_some() {
            return Err(invalid(
                "constraints",
                "only allowed when starting a session; use a constrain operation",
            ));
        }
        let handover = match update.outcome.as_deref() {
            None | Some("done") => false,
            Some("handover") => true,
            Some(_) => return Err(invalid("outcome", "use done or handover")),
        };
        if update.carry_open_items.is_some() && !(close && handover) {
            return Err(invalid(
                "carry_open_items",
                "only allowed when handing over",
            ));
        }
        if close && update.goal.is_some() {
            return Err(invalid("goal", "not allowed when closing a session"));
        }
        if !close
            && (update.summary.is_some() || update.claims.is_some() || update.outcome.is_some())
        {
            let field = if update.summary.is_some() {
                "summary"
            } else if update.claims.is_some() {
                "claims"
            } else {
                "outcome"
            };
            return Err(invalid(field, "only allowed when closing a session"));
        }
        let _held = self.lock.lock().unwrap();
        let mut all = Self::load(state, project)?;
        let known = continuable(&all, Some(id));
        let session = all
            .iter_mut()
            .find(|session| session.id == id)
            .ok_or(Error::NotFound)?;
        if session.status != "open" {
            return Err(Error::InvalidTransition);
        }
        if expected != session.rev {
            return Err(Error::Conflict);
        }
        let mut changes = Vec::new();
        let mut warnings = Vec::new();
        let prev_items_len = session.items.len();
        if let Some(goal) = &update.goal {
            session.goal = required_text(goal, MAX_GOAL, "goal")?;
            changes.push("updated goal".to_owned());
        }
        let agent = update
            .client
            .as_deref()
            .and_then(crate::activity::client_label);
        // Each item's state before, to stamp the ones that change.
        let before: std::collections::HashMap<String, ItemState> = session
            .items
            .iter()
            .map(|item| (item.id.clone(), item.state))
            .collect();
        if let Some(operations) = &update.operations {
            for (index, operation) in operations.iter().enumerate() {
                let field = format!("operations[{index}]");
                let (summary, warning) = match operation {
                    Operation::Claim { claim } => (
                        add_claim(
                            session,
                            claim,
                            agent.clone(),
                            &stamp,
                            &format!("{field}.claim"),
                            caps.max_claims,
                        )?,
                        None,
                    ),
                    Operation::Decide { decision } => (
                        add_decision(
                            session,
                            decision,
                            agent.clone(),
                            &stamp,
                            &format!("{field}.decision"),
                            caps.max_decisions,
                            caps.max_inactive_decisions,
                        )?,
                        None,
                    ),
                    Operation::Land { id, files } => (
                        land_decision(
                            session,
                            id,
                            files,
                            &stamp,
                            &field,
                            caps.max_inactive_decisions,
                        )?,
                        None,
                    ),
                    Operation::Add { item } => {
                        check_continues(
                            item.continues.as_deref(),
                            &known,
                            &format!("{field}.item"),
                        )?;
                        apply_operation(
                            &mut session.items,
                            operation,
                            agent.as_deref(),
                            index,
                            caps.max_items,
                        )?
                    }
                    Operation::Constrain { text } => {
                        let text = required_text(text, MAX_ITEM, &format!("{field}.text"))?;
                        if !session.constraints.contains(&text) {
                            if session.constraints.len() >= caps.max_constraints {
                                return Err(invalid(
                                    field,
                                    format!(
                                        "at most {} constraints; remove one with unconstrain or continue into a new session with start_session continues_session",
                                        caps.max_constraints
                                    ),
                                ));
                            }
                            session.constraints.push(text.clone());
                            (format!("added constraint: {text}"), None)
                        } else {
                            (
                                format!("kept constraint: {text}"),
                                Some(format!(
                                    "constraint is already active; no change applied: {text}"
                                )),
                            )
                        }
                    }
                    Operation::Unconstrain { text } => {
                        let at = session
                            .constraints
                            .iter()
                            .position(|c| c == text.trim())
                            .ok_or_else(|| {
                                invalid(format!("{field}.text"), "constraint not found")
                            })?;
                        let removed = session.constraints.remove(at);
                        (format!("removed constraint: {removed}"), None)
                    }
                    _ => apply_operation(
                        &mut session.items,
                        operation,
                        agent.as_deref(),
                        index,
                        caps.max_items,
                    )?,
                };
                changes.push(summary);
                warnings.extend(warning);
            }
        }
        if close && let Some(claims) = &update.claims {
            for (index, claim) in claims.iter().enumerate() {
                let summary = add_claim(
                    session,
                    claim,
                    agent.clone(),
                    &stamp,
                    &format!("claims[{index}]"),
                    caps.max_claims,
                )?;
                changes.push(summary);
            }
        }
        if update.goal.is_none()
            && update.operations.as_ref().is_none_or(|ops| ops.is_empty())
            && !close
        {
            return Err(invalid("request", "no changes supplied"));
        }
        model::validate_items_bounded(&session.items, caps.max_items.max(prev_items_len))?;
        if close && handover && update.carry_open_items != Some(true) {
            let untouched: Vec<_> = session
                .items
                .iter()
                .filter(|item| {
                    !item.reconciled
                        && matches!(
                            item.state,
                            ItemState::Todo | ItemState::Doing | ItemState::Blocked
                        )
                })
                .map(|item| format!("`{}` ({})", item.id, item.state.as_str()))
                .collect();
            if !untouched.is_empty() {
                return Err(invalid(
                    "items",
                    format!(
                        "open items unchanged since start or takeover: {}. Reconcile them with update_work_state, or retry handover with carry_open_items: true to explicitly carry the remaining items",
                        untouched.join(", ")
                    ),
                ));
            }
        }
        // Done means finished: open work is completed, deferred, removed or
        // handed over, never left behind in a closed session.
        if close && !handover {
            let open: Vec<String> = session
                .items
                .iter()
                .filter(|item| {
                    matches!(
                        item.state,
                        ItemState::Todo | ItemState::Doing | ItemState::Blocked
                    )
                })
                .map(|item| format!("`{}` ({})", item.id, item.state.as_str()))
                .collect();
            if !open.is_empty() {
                return Err(invalid(
                    "items",
                    format!(
                        "these items block outcome done: {}. Complete, defer or remove them, or close with outcome handover",
                        open.join(", ")
                    ),
                ));
            }
        }
        let now = now_ms();
        session.updated_ms = now;
        session.rev += 1;
        if close {
            session.status = if handover { "handover" } else { "closed" }.into();
            if !handover {
                session.closed_ms = Some(now);
            }
            session.attached = attached();
            for item in &mut session.items {
                if item.state == ItemState::Doing {
                    item.state = ItemState::Todo;
                    item.blocked_reason = None;
                }
            }
            if let Some(summary) = &update.summary {
                session.summary = model::text(summary, MAX_SUMMARY, "summary")?;
            }
            if !handover {
                session.closed_on = Some(stamp.clone());
            }
        }
        for item in &mut session.items {
            if before.get(&item.id) != Some(&item.state) {
                item.changed_on = Some(stamp.clone());
            }
        }
        session.updated_on = Some(stamp);
        let out = session.clone();
        Self::save(state, project, all, Some(&out.id), caps.max_sessions)?;
        Ok((out, changes, warnings))
    }

    pub fn abandon(
        &self,
        state: &StateDir,
        project: &str,
        request: model::Abandon,
        stamp: Stamp,
        attached: Option<Attached>,
    ) -> Result<Session, Error> {
        let reason = required_text(&request.reason, model::MAX_ABANDON_REASON, "reason")?;
        let _held = self.lock.lock().unwrap();
        let mut all = Self::load(state, project)?;
        let session = all
            .iter_mut()
            .find(|session| session.id == request.id)
            .ok_or(Error::NotFound)?;
        if session.status != "open" || session.continued_by.is_some() {
            return Err(Error::InvalidTransition);
        }
        if request.expected_rev != session.rev {
            return Err(Error::Conflict);
        }
        let now = now_ms();
        if !session.is_stale_at(now) {
            return Err(Error::InvalidTransition);
        }
        let handover = session.items.iter().any(|item| {
            matches!(
                item.state,
                ItemState::Todo | ItemState::Doing | ItemState::Blocked
            )
        });
        session.status = if handover { "handover" } else { "closed" }.into();
        session.updated_ms = now;
        session.updated_on = Some(stamp.clone());
        session.rev += 1;
        session.attached = attached;
        session.abandoned = Some(model::Abandoned {
            by: "operator".into(),
            at_ms: now,
            on: stamp.clone(),
            reason,
        });
        if handover {
            for item in &mut session.items {
                if item.state == ItemState::Doing {
                    item.state = ItemState::Todo;
                    item.blocked_reason = None;
                    item.changed_on = Some(stamp.clone());
                }
            }
        } else {
            session.closed_ms = Some(now);
            session.closed_on = Some(stamp.clone());
        }
        let out = session.clone();
        Self::save(
            state,
            project,
            all,
            Some(&out.id),
            SessionCaps::MAX_SESSIONS,
        )?;
        Ok(out)
    }

    pub fn delete(&self, state: &StateDir, project: &str, id: &str) -> Result<(), Error> {
        let _held = self.lock.lock().unwrap();
        let mut sessions = Self::load(state, project)?;
        let before = sessions.len();
        sessions.retain(|session| session.id != id);
        if sessions.len() == before {
            return Err(Error::NotFound);
        }
        Self::save(state, project, sessions, None, SessionCaps::MAX_SESSIONS)
    }
}

/// This conversation's session first, then waiting, open and recent records.
pub fn for_context<'a>(sessions: &'a [Session], own_id: Option<&str>) -> Vec<&'a Session> {
    let mut sessions: Vec<_> = sessions.iter().collect();
    sessions.sort_by_key(|s| {
        (
            Some(s.id.as_str()) != own_id,
            rank(s),
            std::cmp::Reverse(s.updated_ms),
        )
    });
    sessions.truncate(IN_CONTEXT);
    sessions
}

/// Waiting for pickup first, then open, then closed.
fn rank(session: &Session) -> u8 {
    match session.status.as_str() {
        "handover" if session.continued_by.is_none() => 0,
        "open" => 1,
        _ => 2,
    }
}

/// Start constraints: trimmed, distinct, bounded.
fn constraints(raw: &[String], max_constraints: usize) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::new();
    for (index, text) in raw.iter().enumerate() {
        let text = required_text(text, MAX_ITEM, &format!("constraints[{index}]"))?;
        if !out.contains(&text) {
            out.push(text);
        }
    }
    if out.len() > max_constraints {
        return Err(invalid(
            "constraints",
            format!(
                "at most {max_constraints} constraints; remove one with unconstrain or continue into a new session with start_session continues_session"
            ),
        ));
    }
    Ok(out)
}

fn claim_status_str(status: ClaimStatus) -> &'static str {
    match status {
        ClaimStatus::Pass => "PASS",
        ClaimStatus::Fail => "FAIL",
        ClaimStatus::Skipped => "SKIPPED",
        ClaimStatus::NotRun => "NOT_RUN",
    }
}

/// Records one reported claim, stamped now. A claim whose `check` text equals
/// an existing claim's replaces it in place and increments `runs`.
fn add_claim(
    session: &mut Session,
    new: &NewClaim,
    by: Option<String>,
    stamp: &Stamp,
    field: &str,
    max_claims: usize,
) -> Result<String, Error> {
    let check = required_text(&new.check, MAX_CHECK, &format!("{field}.check"))?;
    let reason = new
        .reason
        .as_deref()
        .map(|r| model::text(r, MAX_ITEM, &format!("{field}.reason")))
        .transpose()?
        .flatten();
    if matches!(new.status, ClaimStatus::Skipped | ClaimStatus::NotRun) && reason.is_none() {
        return Err(invalid(
            format!("{field}.reason"),
            "required for SKIPPED and NOT_RUN",
        ));
    }
    if let Some(item) = &new.item
        && !session.items.iter().any(|i| &i.id == item)
    {
        return Err(invalid(format!("{field}.item"), "item not found"));
    }
    let scope = new
        .scope
        .as_deref()
        .map(|s| model::text(s, MAX_CHECK, &format!("{field}.scope")))
        .transpose()?
        .flatten();
    if let Some(target) = &new.reverifies
        && !model::valid_reference(target)
    {
        return Err(invalid(
            format!("{field}.reverifies"),
            "use <session id>/<claim id>",
        ));
    }
    if let Some(commit) = &new.ran_on
        && !model::valid_commit(commit)
    {
        return Err(invalid(
            format!("{field}.ran_on"),
            "use the commit's lowercase hash (at least 7 characters)",
        ));
    }

    if let Some(existing_idx) = session.claims.iter().position(|c| c.check == check) {
        match new.id.as_deref() {
            Some(id) if !valid_item_id(id) => {
                return Err(invalid(
                    format!("{field}.id"),
                    "use at most 24 lowercase letters, digits or hyphens",
                ));
            }
            Some(id)
                if session
                    .claims
                    .iter()
                    .enumerate()
                    .any(|(i, c)| i != existing_idx && c.id == id) =>
            {
                return Err(invalid(
                    format!("{field}.id"),
                    "already used in this session",
                ));
            }
            _ => {}
        }
        let id = session.claims[existing_idx].id.clone();
        let runs = session.claims[existing_idx].runs.saturating_add(1);
        session.claims[existing_idx] = Claim {
            id: id.clone(),
            check: check.clone(),
            status: new.status,
            reason,
            item: new.item.clone(),
            scope,
            reverifies: new
                .reverifies
                .clone()
                .or_else(|| session.claims[existing_idx].reverifies.clone()),
            ran_on: new.ran_on.clone(),
            runs,
            by,
            at_ms: now_ms(),
            on: stamp.clone(),
        };
        return Ok(format!(
            "updated claim `{id}` ({check}): {} (runs: {runs})",
            claim_status_str(new.status)
        ));
    }

    if session.claims.len() >= max_claims {
        return Err(invalid(
            field,
            format!(
                "at most {max_claims} distinct claims; re-recording an existing check replaces it, or continue into a new session with start_session continues_session"
            ),
        ));
    }
    let id = match new.id.as_deref() {
        Some(id) if !valid_item_id(id) => {
            return Err(invalid(
                format!("{field}.id"),
                "use at most 24 lowercase letters, digits or hyphens",
            ));
        }
        Some(id) if session.claims.iter().any(|c| c.id == id) => {
            return Err(invalid(
                format!("{field}.id"),
                "already used in this session",
            ));
        }
        Some(id) => id.to_owned(),
        None => loop {
            let id = generated_id()?;
            if !session.claims.iter().any(|c| c.id == id) {
                break id;
            }
        },
    };
    session.claims.push(Claim {
        id: id.clone(),
        check: check.clone(),
        status: new.status,
        reason,
        item: new.item.clone(),
        scope,
        reverifies: new.reverifies.clone(),
        ran_on: new.ran_on.clone(),
        runs: 1,
        by,
        at_ms: now_ms(),
        on: stamp.clone(),
    });
    Ok(format!(
        "claimed `{id}` ({check}): {}",
        claim_status_str(new.status)
    ))
}

/// `<session id>/<item id>` of every item in other sessions of the project:
/// what a new item may continue.
fn continuable(all: &[Session], except: Option<&str>) -> std::collections::HashSet<String> {
    all.iter()
        .filter(|s| Some(s.id.as_str()) != except)
        .flat_map(|s| s.items.iter().map(move |i| format!("{}/{}", s.id, i.id)))
        .collect()
}

fn check_continues(
    target: Option<&str>,
    known: &std::collections::HashSet<String>,
    field: &str,
) -> Result<(), Error> {
    let Some(target) = target else {
        return Ok(());
    };
    if !model::valid_reference(target) {
        return Err(invalid(
            format!("{field}.continues"),
            "use <session id>/<item id>",
        ));
    }
    if !known.contains(target) {
        return Err(invalid(
            format!("{field}.continues"),
            "no such item in another session of this project",
        ));
    }
    Ok(())
}

/// Records one decision the developer made, as the agent reports it.
/// Optional `supersedes` marks an earlier active decision as superseded so it
/// no longer counts toward the active-decision cap.
fn add_decision(
    session: &mut Session,
    new: &NewDecision,
    by: Option<String>,
    stamp: &Stamp,
    field: &str,
    max_decisions: usize,
    max_inactive_decisions: usize,
) -> Result<String, Error> {
    let supersedes_idx = if let Some(target_id) = new.supersedes.as_deref() {
        if !valid_item_id(target_id) {
            return Err(invalid(
                format!("{field}.supersedes"),
                "use at most 24 lowercase letters, digits or hyphens",
            ));
        }
        let idx = session
            .decisions
            .iter()
            .position(|d| d.id == target_id)
            .ok_or_else(|| {
                invalid(
                    format!("{field}.supersedes"),
                    "decision not found in this session",
                )
            })?;
        if session.decisions[idx].superseded_by.is_some() {
            return Err(invalid(
                format!("{field}.supersedes"),
                "decision is already superseded",
            ));
        }
        if session.decisions[idx].landed.is_some() {
            return Err(invalid(
                format!("{field}.supersedes"),
                "decision has landed; its files carry it now",
            ));
        }
        Some(idx)
    } else {
        None
    };

    let active_count = session
        .decisions
        .iter()
        .filter(|d| d.counts_toward_cap())
        .count();
    // Superseding one of this session's own decisions frees its place;
    // superseding a carried one does not, so the cap still applies.
    let frees_place = supersedes_idx.is_some_and(|idx| session.decisions[idx].counts_toward_cap());
    if !frees_place && active_count >= max_decisions {
        return Err(invalid(
            field,
            format!(
                "at most {max_decisions} active decisions; land one that now lives in its files, supersede an earlier one, or continue into a new session with start_session continues_session"
            ),
        ));
    }
    let text = required_text(&new.text, MAX_ITEM, &format!("{field}.text"))?;
    let reason = new
        .reason
        .as_deref()
        .map(|r| model::text(r, MAX_ITEM, &format!("{field}.reason")))
        .transpose()?
        .flatten();
    if new.files.len() > MAX_DECISION_FILES {
        return Err(invalid(
            format!("{field}.files"),
            format!("at most {MAX_DECISION_FILES} files"),
        ));
    }
    let mut files: Vec<String> = Vec::new();
    add_files(&mut files, &new.files, field)?;
    if let Some(item) = &new.item
        && !session.items.iter().any(|i| &i.id == item)
    {
        return Err(invalid(format!("{field}.item"), "item not found"));
    }
    let id = match new.id.as_deref() {
        Some(id) if !valid_item_id(id) => {
            return Err(invalid(
                format!("{field}.id"),
                "use at most 24 lowercase letters, digits or hyphens",
            ));
        }
        Some(id) if session.decisions.iter().any(|d| d.id == id) => {
            return Err(invalid(
                format!("{field}.id"),
                "already used in this session",
            ));
        }
        Some(id) => id.to_owned(),
        None => loop {
            let id = generated_id()?;
            if !session.decisions.iter().any(|d| d.id == id) {
                break id;
            }
        },
    };
    if let Some(idx) = supersedes_idx {
        session.decisions[idx].superseded_by = Some(id.clone());
    }
    let superseded_label = new.supersedes.clone();
    session.decisions.push(Decision {
        id: id.clone(),
        text: text.clone(),
        reason,
        files,
        item: new.item.clone(),
        supersedes: superseded_label.clone(),
        superseded_by: None,
        by,
        at_ms: now_ms(),
        on: stamp.clone(),
        carried: false,
        landed: None,
    });
    bound_inactive(session, max_inactive_decisions);
    Ok(match superseded_label {
        Some(old) => format!("decided `{id}` (supersedes `{old}`): {text}"),
        None => format!("decided `{id}`: {text}"),
    })
}

/// Adds checked repository-relative paths to `files`, without repeats, up to
/// [`MAX_DECISION_FILES`].
fn add_files(files: &mut Vec<String>, new: &[String], field: &str) -> Result<(), Error> {
    for (index, file) in new.iter().enumerate() {
        let file = file.trim();
        if !model::valid_repo_path(file) {
            return Err(invalid(
                format!("{field}.files[{index}]"),
                "use a repository-relative path",
            ));
        }
        if !files.iter().any(|f| f == file) {
            files.push(file.to_owned());
        }
    }
    if files.len() > MAX_DECISION_FILES {
        return Err(invalid(
            format!("{field}.files"),
            format!("at most {MAX_DECISION_FILES} files"),
        ));
    }
    Ok(())
}

/// Keeps at most `max_inactive` superseded or landed decisions, dropping the
/// oldest.
fn bound_inactive(session: &mut Session, max_inactive: usize) {
    while session.decisions.iter().filter(|d| !d.is_active()).count() > max_inactive {
        match session.decisions.iter().position(|d| !d.is_active()) {
            Some(oldest) => {
                session.decisions.remove(oldest);
            }
            None => break,
        }
    }
}

/// Records the agent's report that an active decision now lives in its
/// contract files. The decision stays readable but leaves the active set, so
/// it no longer counts toward the active cap or carries into a continuation.
fn land_decision(
    session: &mut Session,
    id: &str,
    files: &[String],
    stamp: &Stamp,
    field: &str,
    max_inactive: usize,
) -> Result<String, Error> {
    let idx = session
        .decisions
        .iter()
        .position(|d| d.id == id)
        .ok_or_else(|| invalid(format!("{field}.id"), "decision not found in this session"))?;
    if !session.decisions[idx].is_active() {
        return Err(invalid(
            format!("{field}.id"),
            "decision is not active (already superseded or landed)",
        ));
    }
    let mut merged = session.decisions[idx].files.clone();
    add_files(&mut merged, files, field)?;
    if merged.is_empty() {
        return Err(invalid(
            format!("{field}.files"),
            "name the contract files the decision landed in",
        ));
    }
    let decision = &mut session.decisions[idx];
    decision.files = merged;
    decision.landed = Some(model::Landed {
        at_ms: now_ms(),
        on: stamp.clone(),
    });
    let summary = format!("landed `{id}` in {}", decision.files.join(", "));
    bound_inactive(session, max_inactive);
    Ok(summary)
}

fn require_transition(item: &Item, next: ItemState, field: &str) -> Result<(), Error> {
    let allowed = item.state.next();
    if allowed.contains(&next) {
        return Ok(());
    }
    let allowed = allowed
        .iter()
        .map(|state| state.as_str())
        .collect::<Vec<_>>();
    let reopen = if item.state == ItemState::Done {
        " (use reopen)"
    } else {
        ""
    };
    Err(invalid(
        format!("{field}.id"),
        format!(
            "item `{}` is {}; it can move to {}{reopen}",
            item.id,
            item.state.as_str(),
            allowed.join(", ")
        ),
    ))
}

fn require_done_dependencies(
    item: &Item,
    items: &[Item],
    next: ItemState,
    field: &str,
) -> Result<(), Error> {
    if item.depends_on.iter().any(|id| !model::valid_item_id(id)) {
        return Err(invalid(
            format!("{field}.id"),
            "dependency ids must be valid",
        ));
    }
    let blockers: Vec<_> = item
        .depends_on
        .iter()
        .filter(|dep| {
            !items
                .iter()
                .any(|other| other.id == **dep && other.state == ItemState::Done)
        })
        .collect();
    if blockers.is_empty() {
        return Ok(());
    }
    let blockers = blockers.iter().map(|id| id.as_str()).collect::<Vec<_>>();
    Err(invalid(
        format!("{field}.id"),
        format!(
            "item `{}` is {}; mark dependencies {} done before moving it to {}",
            item.id,
            item.state.as_str(),
            blockers.join(", "),
            next.as_str()
        ),
    ))
}

fn unchanged_state(item: &Item) -> (String, Option<String>) {
    let state = item.state.as_str();
    (
        format!("kept `{}` {state}", item.id),
        Some(format!(
            "item `{}` is already {state}; no change applied",
            item.id
        )),
    )
}

fn apply_operation(
    items: &mut Vec<Item>,
    operation: &Operation,
    default_owner: Option<&str>,
    index: usize,
    max_items: usize,
) -> Result<(String, Option<String>), Error> {
    let field = format!("operations[{index}]");
    let summary = match operation {
        // Session-level operations are applied by the caller.
        Operation::Claim { .. }
        | Operation::Decide { .. }
        | Operation::Land { .. }
        | Operation::Constrain { .. }
        | Operation::Unconstrain { .. } => {
            return Err(Error::Unavailable);
        }
        Operation::Add { item } => {
            if items.len() >= max_items {
                return Err(invalid(
                    field,
                    format!(
                        "at most {max_items} items; continue into a new session with start_session continues_session"
                    ),
                ));
            }
            let id = match item.id.as_deref() {
                Some(id) if valid_item_id(id) => id.to_owned(),
                Some(_) => {
                    return Err(invalid(
                        format!("{field}.item.id"),
                        "use at most 24 lowercase letters, digits or hyphens",
                    ));
                }
                None => unique_id(items)?,
            };
            let mut built = item.clone().into_item(id, default_owner.map(str::to_owned));
            built.reconciled = true;
            let line = format!(
                "added {} `{}`: {}",
                built.kind.as_str(),
                built.id,
                built.text
            );
            items.push(built);
            line
        }
        Operation::Update {
            id,
            text,
            kind,
            depends_on,
            owner,
            blocked_reason,
        } => {
            let item = items
                .iter_mut()
                .find(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            if let Some(value) = text {
                item.text = required_text(value, MAX_ITEM, &format!("{field}.text"))?;
            }
            if let Some(value) = kind {
                item.kind = *value;
            }
            if let Some(value) = depends_on {
                item.depends_on = value.clone();
            }
            if let Some(value) = owner {
                item.owner = model::owner(value, &format!("{field}.owner"))?;
            }
            if let Some(value) = blocked_reason {
                item.blocked_reason = Some(required_text(
                    value,
                    MAX_ITEM,
                    &format!("{field}.blocked_reason"),
                )?);
            }
            item.reconciled = true;
            format!("updated `{id}`")
        }
        Operation::Start { id } => {
            let index = items
                .iter()
                .position(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            if items[index].state == ItemState::Doing {
                return Ok(unchanged_state(&items[index]));
            }
            require_transition(&items[index], ItemState::Doing, &field)?;
            require_done_dependencies(&items[index], items, ItemState::Doing, &field)?;
            let item = &mut items[index];
            item.state = ItemState::Doing;
            item.blocked_reason = None;
            if item.owner.is_none() {
                item.owner = default_owner.map(str::to_owned);
            }
            item.reconciled = true;
            format!("started `{id}`")
        }
        Operation::Complete { id } => {
            let index = items
                .iter()
                .position(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            if items[index].state == ItemState::Done {
                return Ok(unchanged_state(&items[index]));
            }
            require_transition(&items[index], ItemState::Done, &field)?;
            require_done_dependencies(&items[index], items, ItemState::Done, &field)?;
            let item = &mut items[index];
            item.state = ItemState::Done;
            item.blocked_reason = None;
            item.reconciled = true;
            format!("completed `{id}`")
        }
        Operation::Defer { id } => {
            let item = items
                .iter_mut()
                .find(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            if item.state == ItemState::Deferred {
                return Ok(unchanged_state(item));
            }
            require_transition(item, ItemState::Deferred, &field)?;
            item.state = ItemState::Deferred;
            item.blocked_reason = None;
            item.reconciled = true;
            format!("deferred `{id}`")
        }
        Operation::Block { id, reason } => {
            let reason = required_text(reason, MAX_ITEM, &format!("{field}.reason"))?;
            let item = items
                .iter_mut()
                .find(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            if item.state == ItemState::Blocked
                && item.blocked_reason.as_deref() == Some(reason.as_str())
            {
                return Ok(unchanged_state(item));
            }
            require_transition(item, ItemState::Blocked, &field)?;
            item.state = ItemState::Blocked;
            item.blocked_reason = Some(reason.clone());
            item.reconciled = true;
            format!("blocked `{id}`: {reason}")
        }
        Operation::Reopen { id } => {
            let item = items
                .iter_mut()
                .find(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            if item.state == ItemState::Todo {
                return Ok(unchanged_state(item));
            }
            require_transition(item, ItemState::Todo, &field)?;
            item.state = ItemState::Todo;
            item.blocked_reason = None;
            item.reconciled = true;
            format!("reopened `{id}`")
        }
        Operation::Remove { id } => {
            let before = items.len();
            items.retain(|item| &item.id != id);
            if items.len() == before {
                return Err(invalid(format!("{field}.id"), "item not found"));
            }
            format!("removed `{id}`")
        }
    };
    Ok((summary, None))
}
