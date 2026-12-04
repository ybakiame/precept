use super::model::{
    self, Attached, Claim, ClaimStatus, Decision, IN_CONTEXT, Item, ItemState, LegacySession,
    MAX_CANDIDATES, MAX_CHECK, MAX_CLAIMS, MAX_CONSTRAINTS, MAX_DECISION_FILES, MAX_DECISIONS,
    MAX_GOAL, MAX_ITEM, MAX_ITEMS, MAX_SESSIONS, MAX_SUMMARY, MAX_TAKEOVERS, NewClaim, NewDecision,
    Operation, Session, Takeover, Update, invalid, required_text, valid_item_id,
};
use crate::stamp::Stamp;
use crate::state::StateDir;
use precept_ipc::Error;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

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
        let Some(text) = state.read(&file_name(project))? else {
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
        if sessions.len() > MAX_SESSIONS {
            return Err(Error::Unavailable);
        }
        for session in &mut sessions {
            for (index, item) in session.items.iter_mut().enumerate() {
                if let Some(owner) = &item.owner {
                    item.owner = model::owner(owner, &format!("items[{index}].owner"))?;
                }
            }
            model::validate_items(&session.items)?;
        }
        Ok(sessions)
    }

    fn save(
        state: &StateDir,
        project: &str,
        mut sessions: Vec<Session>,
        keep: Option<&str>,
    ) -> Result<(), Error> {
        sessions.sort_by_key(|s| std::cmp::Reverse(s.updated_ms));
        while sessions.len() > MAX_SESSIONS {
            let at = sessions
                .iter()
                .rposition(|s| s.status == "closed" && Some(s.id.as_str()) != keep)
                .or_else(|| sessions.iter().rposition(|s| Some(s.id.as_str()) != keep))
                .ok_or(Error::Unavailable)?;
            sessions.remove(at);
        }
        let body = serde_json::to_vec_pretty(&FileV2 {
            format: 2,
            sessions,
        })
        .map_err(|_| Error::Unavailable)?;
        state.write(&file_name(project), &body)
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

    pub fn for_context(&self, state: &StateDir, project: &str) -> Vec<Session> {
        let mut sessions = self.list(state, project).unwrap_or_default();
        // Waiting for pickup first, then open ones, then the latest closed.
        sessions.sort_by_key(|s| (rank(&s.status), std::cmp::Reverse(s.updated_ms)));
        sessions.truncate(IN_CONTEXT);
        sessions
    }

    /// Sessions a new start might continue instead: those waiting for
    /// pickup, and open ones of other conversations, newest first.
    pub fn candidates(&self, state: &StateDir, project: &str, except: &str) -> Vec<Session> {
        let mut sessions: Vec<Session> = self
            .list(state, project)
            .unwrap_or_default()
            .into_iter()
            .filter(|s| s.id != except && s.status != "closed")
            .collect();
        sessions.sort_by_key(|s| (rank(&s.status), std::cmp::Reverse(s.updated_ms)));
        sessions.truncate(MAX_CANDIDATES);
        sessions
    }

    pub fn start(
        &self,
        state: &StateDir,
        project: &str,
        update: Update,
        stamp: Stamp,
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
        let constraints = constraints(update.constraints.as_deref().unwrap_or_default())?;
        let goal = required_text(update.goal.as_deref().unwrap_or(""), MAX_GOAL, "goal")?;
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
            if session.status != "open" && session.status != "handover" {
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
            if session.takeovers.len() > MAX_TAKEOVERS {
                session.takeovers.remove(0);
            }
            session.status = "open".into();
            session.goal = goal;
            for text in constraints {
                if !session.constraints.contains(&text) {
                    session.constraints.push(text);
                }
            }
            if session.constraints.len() > MAX_CONSTRAINTS {
                return Err(invalid(
                    "constraints",
                    format!("at most {MAX_CONSTRAINTS} constraints"),
                ));
            }
            session.updated_ms = now;
            session.updated_on = Some(stamp.clone());
            session.rev += 1;
            let found = session.clone();
            Self::save(state, project, all, Some(&found.id))?;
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
            Self::save(state, project, all, Some(&found.id))?;
            return Ok(found);
        }
        if update.expected_rev.is_some() {
            return Err(invalid(
                "expected_rev",
                "only allowed when resuming an existing session",
            ));
        }
        if initial.len() > MAX_ITEMS {
            return Err(invalid("items", format!("at most {MAX_ITEMS} items")));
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
        model::validate_items(&items)?;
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
        };
        all.push(session.clone());
        Self::save(state, project, all, Some(&session.id))?;
        Ok(session)
    }

    pub fn update(
        &self,
        state: &StateDir,
        project: &str,
        update: Update,
        close: bool,
        stamp: Stamp,
        attached: Option<Attached>,
    ) -> Result<Session, Error> {
        let id = update
            .id
            .as_deref()
            .ok_or_else(|| invalid("session_id", "required"))?;
        let expected = update
            .expected_rev
            .ok_or_else(|| invalid("expected_rev", "required"))?;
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
        if close {
            if update.goal.is_some() {
                return Err(invalid("goal", "not allowed when closing a session"));
            }
            if update.operations.is_some() {
                return Err(invalid("operations", "not allowed when closing a session"));
            }
        } else if update.summary.is_some() || update.claims.is_some() || update.outcome.is_some() {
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
        if let Some(goal) = &update.goal {
            session.goal = required_text(goal, MAX_GOAL, "goal")?;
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
                match operation {
                    Operation::Claim { claim } => add_claim(
                        session,
                        claim,
                        agent.clone(),
                        &stamp,
                        &format!("{field}.claim"),
                    )?,
                    Operation::Decide { decision } => add_decision(
                        session,
                        decision,
                        agent.clone(),
                        &stamp,
                        &format!("{field}.decision"),
                    )?,
                    Operation::Add { item } => {
                        check_continues(
                            item.continues.as_deref(),
                            &known,
                            &format!("{field}.item"),
                        )?;
                        apply_operation(&mut session.items, operation, agent.as_deref(), index)?
                    }
                    Operation::Constrain { text } => {
                        let text = required_text(text, MAX_ITEM, &format!("{field}.text"))?;
                        if !session.constraints.contains(&text) {
                            if session.constraints.len() >= MAX_CONSTRAINTS {
                                return Err(invalid(
                                    field,
                                    format!("at most {MAX_CONSTRAINTS} constraints"),
                                ));
                            }
                            session.constraints.push(text);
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
                        session.constraints.remove(at);
                    }
                    _ => apply_operation(&mut session.items, operation, agent.as_deref(), index)?,
                }
            }
        }
        if close && let Some(claims) = &update.claims {
            for (index, claim) in claims.iter().enumerate() {
                add_claim(
                    session,
                    claim,
                    agent.clone(),
                    &stamp,
                    &format!("claims[{index}]"),
                )?;
            }
        }
        if update.goal.is_none()
            && update.operations.as_ref().is_none_or(|ops| ops.is_empty())
            && !close
        {
            return Err(invalid("request", "no changes supplied"));
        }
        model::validate_items(&session.items)?;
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
            session.attached = attached;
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
        Self::save(state, project, all, Some(&out.id))?;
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
        Self::save(state, project, sessions, None)
    }
}

/// Waiting for pickup first, then open, then closed.
fn rank(status: &str) -> u8 {
    match status {
        "handover" => 0,
        "open" => 1,
        _ => 2,
    }
}

/// Start constraints: trimmed, distinct, bounded.
fn constraints(raw: &[String]) -> Result<Vec<String>, Error> {
    let mut out: Vec<String> = Vec::new();
    for (index, text) in raw.iter().enumerate() {
        let text = required_text(text, MAX_ITEM, &format!("constraints[{index}]"))?;
        if !out.contains(&text) {
            out.push(text);
        }
    }
    if out.len() > MAX_CONSTRAINTS {
        return Err(invalid(
            "constraints",
            format!("at most {MAX_CONSTRAINTS} constraints"),
        ));
    }
    Ok(out)
}

/// Records one reported claim, stamped now. It can name an item of this
/// session and an earlier claim (`<session id>/<claim id>`) it checks again.
fn add_claim(
    session: &mut Session,
    new: &NewClaim,
    by: Option<String>,
    stamp: &Stamp,
    field: &str,
) -> Result<(), Error> {
    if session.claims.len() >= MAX_CLAIMS {
        return Err(invalid(field, format!("at most {MAX_CLAIMS} claims")));
    }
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
        id,
        check,
        status: new.status,
        reason,
        item: new.item.clone(),
        scope,
        reverifies: new.reverifies.clone(),
        ran_on: new.ran_on.clone(),
        by,
        at_ms: now_ms(),
        on: stamp.clone(),
    });
    Ok(())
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
fn add_decision(
    session: &mut Session,
    new: &NewDecision,
    by: Option<String>,
    stamp: &Stamp,
    field: &str,
) -> Result<(), Error> {
    if session.decisions.len() >= MAX_DECISIONS {
        return Err(invalid(field, format!("at most {MAX_DECISIONS} decisions")));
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
    for (index, file) in new.files.iter().enumerate() {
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
    session.decisions.push(Decision {
        id,
        text,
        reason,
        files,
        item: new.item.clone(),
        by,
        at_ms: now_ms(),
        on: stamp.clone(),
    });
    Ok(())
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

fn apply_operation(
    items: &mut Vec<Item>,
    operation: &Operation,
    default_owner: Option<&str>,
    index: usize,
) -> Result<(), Error> {
    let field = format!("operations[{index}]");
    match operation {
        // Session-level operations are applied by the caller.
        Operation::Claim { .. }
        | Operation::Decide { .. }
        | Operation::Constrain { .. }
        | Operation::Unconstrain { .. } => {
            return Err(Error::Unavailable);
        }
        Operation::Add { item } => {
            if items.len() >= MAX_ITEMS {
                return Err(invalid(field, format!("at most {MAX_ITEMS} items")));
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
            items.push(item.clone().into_item(id, default_owner.map(str::to_owned)));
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
        }
        Operation::Start { id } => {
            let index = items
                .iter()
                .position(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            require_transition(&items[index], ItemState::Doing, &field)?;
            require_done_dependencies(&items[index], items, ItemState::Doing, &field)?;
            let item = &mut items[index];
            item.state = ItemState::Doing;
            item.blocked_reason = None;
            if item.owner.is_none() {
                item.owner = default_owner.map(str::to_owned);
            }
        }
        Operation::Complete { id } => {
            let index = items
                .iter()
                .position(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            require_transition(&items[index], ItemState::Done, &field)?;
            require_done_dependencies(&items[index], items, ItemState::Done, &field)?;
            let item = &mut items[index];
            item.state = ItemState::Done;
            item.blocked_reason = None;
        }
        Operation::Defer { id } => {
            let item = items
                .iter_mut()
                .find(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            require_transition(item, ItemState::Deferred, &field)?;
            item.state = ItemState::Deferred;
            item.blocked_reason = None;
        }
        Operation::Block { id, reason } => {
            let reason = required_text(reason, MAX_ITEM, &format!("{field}.reason"))?;
            let item = items
                .iter_mut()
                .find(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            require_transition(item, ItemState::Blocked, &field)?;
            item.state = ItemState::Blocked;
            item.blocked_reason = Some(reason);
        }
        Operation::Reopen { id } => {
            let item = items
                .iter_mut()
                .find(|item| &item.id == id)
                .ok_or_else(|| invalid(format!("{field}.id"), "item not found"))?;
            require_transition(item, ItemState::Todo, &field)?;
            item.state = ItemState::Todo;
            item.blocked_reason = None;
        }
        Operation::Remove { id } => {
            let before = items.len();
            items.retain(|item| &item.id != id);
            if items.len() == before {
                return Err(invalid(format!("{field}.id"), "item not found"));
            }
        }
    }
    Ok(())
}
