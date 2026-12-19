use crate::stamp::Stamp;
use crate::state::StateDir;
use precept_core::note_match;
use precept_ipc::Error;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use super::evidence::{Action, Origin, Report};
use super::model::{
    BRIEF_BYTES, BRIEF_ENVIRONMENT, BRIEF_RELEVANT, DAY_MS, Dispute, Entry, FORGOTTEN_RETENTION_MS,
    Forgotten, Kind, MAX_BASIS, MAX_BODY, MAX_DISPUTE_REASON, MAX_ENTRIES, MAX_FORGOTTEN,
    MAX_TITLE, PROPOSE_AFTER, Remembered, UNUSED_UPKEEP_DAYS,
};
use super::ranking::terms;
use super::validation::{new_id, normal, text, valid_id};

const MAX_MEMORY_FILE: u64 = 768 * 1024;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    format: u32,
    entries: Vec<Entry>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    forgotten: Vec<Forgotten>,
}

fn prune_forgotten(forgotten: &mut Vec<Forgotten>, now: u64) {
    forgotten.retain(|f| now.saturating_sub(f.forgotten_ms) < FORGOTTEN_RETENTION_MS);
    forgotten.sort_by_key(|f| std::cmp::Reverse(f.forgotten_ms));
    forgotten.truncate(MAX_FORGOTTEN);
}

/// An attempt whose resolving lesson is gone is open again.
fn unlink_missing(all: &mut [Entry]) {
    let lessons: std::collections::BTreeSet<String> = all
        .iter()
        .filter(|e| e.kind == Kind::Lesson)
        .map(|e| e.id.clone())
        .collect();
    for e in all.iter_mut() {
        if e.resolved_by
            .as_ref()
            .is_some_and(|id| !lessons.contains(id))
        {
            e.resolved_by = None;
        }
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
/// The memory store; one lock for every project's file.
pub struct Memory {
    lock: Mutex<()>,
}

fn file_name(project: &str) -> String {
    format!("memory-{project}.json")
}

fn check_current(entry: &Entry) -> Result<(), Error> {
    if entry.replaced_by.is_some() {
        return Err(Error::MemoryReplaced);
    }
    if entry.disputed.is_some() {
        return Err(Error::MemoryDisputed);
    }
    Ok(())
}

impl Memory {
    pub fn new() -> Self {
        Self {
            lock: Mutex::new(()),
        }
    }
    fn read_file(state: &StateDir, project: &str) -> Result<File, Error> {
        let Some(text) = state.read_bounded(&file_name(project), MAX_MEMORY_FILE)? else {
            return Ok(File {
                format: 1,
                entries: Vec::new(),
                forgotten: Vec::new(),
            });
        };
        let file: File = serde_json::from_str(&text).map_err(|_| Error::InvalidRequest)?;
        if file.format != 1
            || file
                .entries
                .iter()
                .chain(file.forgotten.iter().map(|f| &f.entry))
                .any(|e| e.revision == 0 || e.events.len() > 8)
            || file.entries.len() > MAX_ENTRIES
            || file.forgotten.len() > MAX_FORGOTTEN
        {
            return Err(Error::InvalidRequest);
        }
        Ok(file)
    }
    pub fn reuse_stats(
        &self,
        state: &StateDir,
        project: &str,
        since_ms: u64,
    ) -> Result<Value, Error> {
        let _held = self.lock.lock().unwrap();
        let file = Self::read_file(state, project)?;
        let events: Vec<_> = file
            .entries
            .iter()
            .flat_map(|e| &e.events)
            .filter(|e| e.at_ms >= since_ms)
            .collect();
        let count = |action: Action| events.iter().filter(|e| e.action == action).count();
        let retained = json!({
            "total":events.len(),
            "with_task":events.iter().filter(|e| e.origin.task_id.is_some()).count(),
            "with_session":events.iter().filter(|e| e.origin.session.is_some()).count(),
            "index":count(Action::Index),"body":count(Action::Body),"fetch":count(Action::Fetch),
            "used":count(Action::Used),"reaffirmed":count(Action::Reaffirmed),
            "written":count(Action::Written),"disputed":count(Action::Disputed)
        });
        let (mut notes, mut lessons, mut recalled, mut reaffirmed, mut neither) = (0, 0, 0, 0, 0);
        for entry in file
            .entries
            .iter()
            .filter(|e| e.current() && e.created_ms >= since_ms)
        {
            let seen = entry.recalls > 0;
            let affirmed = entry.ever_reaffirmed || entry.confirmations > 0;
            notes += 1;
            lessons += usize::from(entry.kind == Kind::Lesson);
            recalled += usize::from(seen);
            reaffirmed += usize::from(affirmed);
            neither += usize::from(!seen && !affirmed);
        }
        Ok(
            json!({"notes":notes,"lessons":lessons,"recalled":recalled,"reaffirmed":reaffirmed,"neither":neither,"retained":retained}),
        )
    }
    fn load_file(state: &StateDir, project: &str) -> Result<File, Error> {
        let mut file = Self::read_file(state, project)?;
        let before = file.forgotten.len();
        prune_forgotten(&mut file.forgotten, now_ms());
        if file.forgotten.len() != before {
            Self::write_file(state, project, &file)?;
        }
        Ok(file)
    }
    fn write_file(state: &StateDir, project: &str, file: &File) -> Result<(), Error> {
        let body = serde_json::to_vec(file).map_err(|_| Error::Unavailable)?;
        state.write_bounded(&file_name(project), &body, MAX_MEMORY_FILE)
    }
    fn save_file(state: &StateDir, project: &str, mut file: File) -> Result<(), Error> {
        prune_forgotten(&mut file.forgotten, now_ms());
        // Reduce read history first. A burst of reads must not displace a report.
        for (action_is_read, keep) in [(true, 2), (true, 0), (false, 2), (false, 0)] {
            match Self::write_file(state, project, &file) {
                Err(Error::TooLarge) => (),
                result => return result,
            }
            for e in file
                .entries
                .iter_mut()
                .chain(file.forgotten.iter_mut().map(|f| &mut f.entry))
            {
                let mut seen = 0;
                e.events.retain(|event| {
                    if event.action.read() != action_is_read {
                        return true;
                    }
                    seen += 1;
                    seen <= keep
                });
            }
        }
        Self::write_file(state, project, &file)
    }
    /// Every entry, heaviest first (the operator's read).
    pub fn list(&self, state: &StateDir, project: &str) -> Result<Vec<Entry>, Error> {
        let _held = self.lock.lock().unwrap();
        let mut all = Self::load_file(state, project)?.entries;
        let now = now_ms();
        all.sort_by(|a, b| b.weight(now).total_cmp(&a.weight(now)));
        Ok(all)
    }
    /// Every non-expired agent-forgotten entry, newest first (operator only).
    pub fn list_forgotten(&self, state: &StateDir, project: &str) -> Result<Vec<Forgotten>, Error> {
        let _held = self.lock.lock().unwrap();
        let file = Self::load_file(state, project)?;
        Ok(file.forgotten)
    }
    /// Restores a recently forgotten entry back to active memory (operator only).
    pub fn restore_forgotten(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
    ) -> Result<Entry, Error> {
        if !valid_id(id) {
            return Err(Error::InvalidRequest);
        }
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let pos = file
            .forgotten
            .iter()
            .position(|f| f.entry.id == id)
            .ok_or(Error::NotFound)?;
        let candidate = &file.forgotten[pos].entry;
        let key = normal(&candidate.title);
        if file
            .entries
            .iter()
            .any(|e| e.kind == candidate.kind && normal(&e.title) == key)
        {
            return Err(Error::Conflict);
        }
        if file.entries.len() >= MAX_ENTRIES {
            return Err(Error::Capacity);
        }
        let forgotten = file.forgotten.remove(pos);
        let mut restored = forgotten.entry;
        restored.updated_ms = now_ms();
        for attempt in &mut file.entries {
            if attempt.resolved_by.is_none() && forgotten.resolved_attempts.contains(&attempt.id) {
                attempt.resolved_by = Some(restored.id.clone());
            }
        }
        file.entries.push(restored);
        unlink_missing(&mut file.entries);
        let out = file.entries.last().ok_or(Error::Unavailable)?.clone();
        Self::save_file(state, project, file)?;
        Ok(out)
    }
    /// Permanently removes a recently forgotten entry (operator only).
    pub fn delete_forgotten(&self, state: &StateDir, project: &str, id: &str) -> Result<(), Error> {
        if !valid_id(id) {
            return Err(Error::InvalidRequest);
        }
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let pos = file
            .forgotten
            .iter()
            .position(|f| f.entry.id == id)
            .ok_or(Error::NotFound)?;
        file.forgotten.remove(pos);
        Self::save_file(state, project, file)
    }
    /// Adds an entry, or updates the one of the same kind and title: the same
    /// body leaves it unchanged, another body corrects it. Past the bound, the
    /// lightest unpinned entry goes.
    #[allow(clippy::too_many_arguments)]
    pub fn remember(
        &self,
        state: &StateDir,
        project: &str,
        kind: Kind,
        title: &str,
        body: &str,
        by: Option<String>,
        session: Option<String>,
        stamp: &Stamp,
    ) -> Result<(Entry, Remembered), Error> {
        self.remember_linked(
            state,
            project,
            kind,
            title,
            body,
            by,
            &Origin {
                session,
                task_id: None,
            },
            stamp,
            None,
            None,
        )
    }
    /// [`Memory::remember`], where a lesson may name the attempt it
    /// `resolves` (an attempt's id), or a note may replace an earlier note.
    #[allow(clippy::too_many_arguments)]
    pub fn remember_linked(
        &self,
        state: &StateDir,
        project: &str,
        kind: Kind,
        title: &str,
        body: &str,
        by: Option<String>,
        origin: &Origin,
        stamp: &Stamp,
        resolves: Option<&str>,
        replaces: Option<&str>,
    ) -> Result<(Entry, Remembered), Error> {
        let title = text(title, MAX_TITLE)?;
        let body = text(body, MAX_BODY)?;
        if resolves.is_some_and(|id| kind != Kind::Lesson || !valid_id(id))
            || replaces.is_some_and(|id| !valid_id(id))
        {
            return Err(Error::InvalidRequest);
        }
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let all = &mut file.entries;
        let replaced_index = if let Some(id) = replaces {
            let index = all.iter().position(|e| e.id == id).ok_or(Error::NotFound)?;
            check_current(&all[index])?;
            Some(index)
        } else {
            None
        };
        if let Some(id) = resolves {
            match all.iter().find(|e| e.id == id) {
                Some(e) if e.kind == Kind::Attempt => check_current(e)?,
                Some(_) => return Err(Error::InvalidRequest),
                None => return Err(Error::NotFound),
            }
        }
        let now = now_ms();
        let key = normal(&title);
        let matching = all
            .iter_mut()
            .find(|e| e.kind == kind && normal(&e.title) == key);
        let author = by.clone();
        let session = origin.session.clone();
        let (entry, what) = match matching {
            Some(e) => {
                check_current(e)?;
                if let Some(id) = replaces {
                    return Err(if e.id == id {
                        Error::MemorySelfReplacement
                    } else {
                        Error::Conflict
                    });
                }
                if e.body == body {
                    (e.clone(), Remembered::Unchanged)
                } else {
                    e.correct(body, by, session, now, stamp)?;
                    e.edited_by_operator = false;
                    e.record(Action::Written, origin, now);
                    (e.clone(), Remembered::Corrected)
                }
            }
            None => {
                let mut e = Entry {
                    revision: 1,
                    events: vec![],
                    scope: None,
                    checked_in: None,
                    id: new_id()?,
                    kind,
                    title,
                    body,
                    pinned: false,
                    confirmations: 0,
                    ever_reaffirmed: false,
                    recalls: 0,
                    created_ms: now,
                    updated_ms: now,
                    confirmed_ms: now,
                    edited_by_operator: false,
                    created_by: by.clone(),
                    by,
                    session,
                    history: vec![],
                    changes: vec![],
                    proposed: None,
                    basis: None,
                    written_on: Some(stamp.clone()),
                    confirmed_on: None,
                    resolved_by: None,
                    replaced_by: None,
                    disputed: None,
                };
                e.record(Action::Written, origin, now);
                all.push(e.clone());
                (e, Remembered::Added)
            }
        };
        if let Some(index) = replaced_index {
            all[index].replace(entry.id.clone(), author, now);
        }
        while all.len() > MAX_ENTRIES {
            let lightest = all
                .iter()
                .enumerate()
                .filter(|(_, e)| {
                    !e.pinned
                        && e.disputed.is_none()
                        && e.id != entry.id
                        && replaces != Some(e.id.as_str())
                        && resolves != Some(e.id.as_str())
                })
                .min_by(|a, b| a.1.weight(now).total_cmp(&b.1.weight(now)))
                .map(|(i, _)| i)
                .ok_or(Error::Capacity)?;
            all.remove(lightest);
        }
        if let Some(attempt) = resolves.and_then(|id| all.iter_mut().find(|e| e.id == id)) {
            attempt.resolved_by = Some(entry.id.clone());
        }
        unlink_missing(all);
        Self::save_file(state, project, file)?;
        Ok((entry, what))
    }
    #[cfg(test)]
    pub fn reaffirm(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
        basis: &str,
        stamp: &Stamp,
    ) -> Result<Entry, Error> {
        self.report(
            state,
            project,
            Report {
                id: id.into(),
                revision: self.get(state, project, id)?.revision,
                basis: Some(basis.to_owned()),
                ..Default::default()
            },
            stamp,
            &Origin::default(),
        )
    }

    pub fn report(
        &self,
        state: &StateDir,
        project: &str,
        report: Report,
        stamp: &Stamp,
        origin: &Origin,
    ) -> Result<Entry, Error> {
        report.validate()?;
        let basis = report
            .basis
            .as_deref()
            .map(|b| text(b, MAX_BASIS))
            .transpose()?;
        self.change(state, project, &report.id, |e, now| {
            check_current(e)?;
            if report.revision != e.revision
                || (!report.use_only && e.scope.is_some() && report.scope != e.scope)
            {
                return Err(Error::Conflict);
            }
            if report.use_only {
                e.record(Action::Used, origin, now);
            } else {
                e.confirm(now, stamp);
                e.basis = basis;
                e.scope = report.scope;
                e.checked_in = report.checkout;
                e.record(Action::Reaffirmed, origin, now);
            }
            Ok(())
        })
    }

    pub fn dispute(
        &self,
        state: &StateDir,
        project: &str,
        challenge: super::Challenge,
        by: Option<String>,
        origin: &Origin,
    ) -> Result<Entry, Error> {
        let reason = challenge
            .reason
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let reason = text(&reason, MAX_DISPUTE_REASON)?;
        self.change(state, project, &challenge.id, |e, now| {
            check_current(e)?;
            if challenge.revision != e.revision || challenge.scope != e.scope {
                return Err(Error::Conflict);
            }
            e.record(Action::Disputed, origin, now);
            e.disputed = Some(Dispute {
                by,
                at_ms: now,
                reason,
            });
            e.updated_ms = now;
            Ok(())
        })
    }
    /// One entry by id, in full (a recall index line's follow-up read);
    /// counts no recall.
    pub fn fetch(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
        origin: &Origin,
    ) -> Result<Entry, Error> {
        self.change(state, project, id, |e, now| {
            e.record(Action::Fetch, origin, now);
            Ok(())
        })
    }
    #[cfg(test)]
    pub fn get(&self, state: &StateDir, project: &str, id: &str) -> Result<Entry, Error> {
        if !valid_id(id) {
            return Err(Error::InvalidRequest);
        }
        let _held = self.lock.lock().unwrap();
        let file = Self::load_file(state, project)?;
        file.entries
            .into_iter()
            .find(|e| e.id == id)
            .ok_or(Error::NotFound)
    }
    /// Whether `e` should now be filed as a suggested rule: a caution, lesson
    /// or attempt confirmed [`PROPOSE_AFTER`] times, not filed before.
    pub fn ripe(e: &Entry) -> bool {
        e.current()
            && e.kind != Kind::Environment
            && e.confirmations >= PROPOSE_AFTER
            && e.proposed.is_none()
    }
    /// Records the suggestion a note was filed as.
    pub fn mark_proposed(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
        rule: &str,
    ) -> Result<Entry, Error> {
        let rule = rule.to_owned();
        self.change(state, project, id, move |e, _| {
            e.proposed = Some(rule);
            Ok(())
        })
    }
    /// Removes an entry. An agent's `forget` moves the entry to the bounded
    /// 14-day recently-forgotten list so the operator can recover or purge it;
    /// the operator's delete removes it immediately.
    #[cfg(test)]
    pub fn forget(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
        agent: bool,
    ) -> Result<(), Error> {
        self.forget_by(state, project, id, agent, None)
    }
    pub fn forget_by(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
        agent: bool,
        by: Option<String>,
    ) -> Result<(), Error> {
        if !valid_id(id) {
            return Err(Error::InvalidRequest);
        }
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let index = file
            .entries
            .iter()
            .position(|e| e.id == id)
            .ok_or(Error::NotFound)?;
        if agent {
            check_current(&file.entries[index])?;
            if file.entries[index].pinned || file.entries[index].edited_by_operator {
                return Err(Error::MemoryProtected);
            }
            let removed = file.entries.remove(index);
            let resolved_attempts = file
                .entries
                .iter()
                .filter(|e| e.resolved_by.as_deref() == Some(removed.id.as_str()))
                .map(|e| e.id.clone())
                .collect();
            file.forgotten.insert(
                0,
                Forgotten {
                    entry: removed,
                    forgotten_ms: now_ms(),
                    forgotten_by: by,
                    resolved_attempts,
                },
            );
        } else {
            file.entries.remove(index);
        }
        unlink_missing(&mut file.entries);
        Self::save_file(state, project, file)
    }
    /// Removes multiple entries atomically (the operator's batch delete).
    pub fn forget_batch(
        &self,
        state: &StateDir,
        project: &str,
        ids: &[String],
    ) -> Result<usize, Error> {
        if ids.is_empty() || ids.len() > MAX_ENTRIES || ids.iter().any(|id| !valid_id(id)) {
            return Err(Error::InvalidRequest);
        }
        let targets: std::collections::BTreeSet<&str> = ids.iter().map(String::as_str).collect();
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let before = file.entries.len();
        file.entries.retain(|e| !targets.contains(e.id.as_str()));
        let removed = before - file.entries.len();
        if removed > 0 {
            unlink_missing(&mut file.entries);
            Self::save_file(state, project, file)?;
        }
        Ok(removed)
    }
    /// Removes every active entry (the operator's clear).
    pub fn clear(&self, state: &StateDir, project: &str) -> Result<usize, Error> {
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let n = file.entries.len();
        file.entries.clear();
        Self::save_file(state, project, file)?;
        Ok(n)
    }
    /// The operator's edit: a new title or body (a correction by the
    /// operator), or the pin.
    #[allow(clippy::too_many_arguments)]
    pub fn edit(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
        title: Option<&str>,
        body: Option<&str>,
        pinned: Option<bool>,
        stamp: &Stamp,
    ) -> Result<Entry, Error> {
        let title = title.map(|t| text(t, MAX_TITLE)).transpose()?;
        let body = body.map(|b| text(b, MAX_BODY)).transpose()?;
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let all = &mut file.entries;
        if let Some(t) = &title {
            let (kind, key) = match all.iter().find(|e| e.id == id) {
                Some(e) => (e.kind, normal(t)),
                None => return Err(Error::NotFound),
            };
            if all
                .iter()
                .any(|e| e.id != id && e.kind == kind && normal(&e.title) == key)
            {
                return Err(Error::Conflict);
            }
        }
        let now = now_ms();
        let e = all.iter_mut().find(|e| e.id == id).ok_or(Error::NotFound)?;
        let renamed = title.as_ref().is_some_and(|t| t != &e.title);
        if renamed || body.as_ref().is_some_and(|b| b != &e.body) {
            let b = body.unwrap_or_else(|| e.body.clone());
            e.correct(b, Some("operator".into()), None, now, stamp)?;
            if let Some(t) = title
                && renamed
            {
                e.history[0].title = Some(std::mem::replace(&mut e.title, t));
            }
            e.record(Action::Written, &Origin::default(), now);
            e.edited_by_operator = true;
        }
        if let Some(p) = pinned {
            e.pinned = p;
        }
        e.updated_ms = now;
        let out = e.clone();
        Self::save_file(state, project, file)?;
        Ok(out)
    }
    /// Clears the dispute, optionally putting back an earlier body.
    pub fn restore(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
        index: Option<usize>,
        stamp: &Stamp,
    ) -> Result<Entry, Error> {
        self.change(state, project, id, |e, now| {
            if let Some(index) = index {
                let body = e.history.get(index).ok_or(Error::NotFound)?.body.clone();
                e.correct(body, Some("operator".into()), None, now, stamp)?;
                e.record(Action::Written, &Origin::default(), now);
                e.edited_by_operator = true;
            } else if e.disputed.is_none() {
                return Err(Error::InvalidRequest);
            }
            e.disputed = None;
            e.updated_ms = now;
            Ok(())
        })
    }
    fn change(
        &self,
        state: &StateDir,
        project: &str,
        id: &str,
        f: impl FnOnce(&mut Entry, u64) -> Result<(), Error>,
    ) -> Result<Entry, Error> {
        if !valid_id(id) {
            return Err(Error::InvalidRequest);
        }
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let now = now_ms();
        let e = file
            .entries
            .iter_mut()
            .find(|e| e.id == id)
            .ok_or(Error::NotFound)?;
        f(e, now)?;
        let out = e.clone();
        Self::save_file(state, project, file)?;
        Ok(out)
    }
    /// Entries matching `query` (case-insensitive, in title or body) and
    /// `kind`, heaviest first, at most `limit`; each returned counts a
    /// recall.
    #[cfg(test)]
    pub fn recall(
        &self,
        state: &StateDir,
        project: &str,
        query: Option<&str>,
        kind: Option<Kind>,
        limit: usize,
    ) -> Result<Vec<Entry>, Error> {
        self.recall_filtered(
            state,
            project,
            query,
            kind,
            None,
            None,
            limit,
            false,
            &Origin::default(),
        )
    }
    /// Filtered [`Self::recall`]: optional `mine` (Some(caller_label) filters
    /// to notes written or last updated by that label) and `since_ms`
    /// (`updated_ms >= since_ms`).
    #[allow(clippy::too_many_arguments)]
    pub fn recall_filtered(
        &self,
        state: &StateDir,
        project: &str,
        query: Option<&str>,
        kind: Option<Kind>,
        mine: Option<Option<&str>>,
        since_ms: Option<u64>,
        limit: usize,
        index: bool,
        origin: &Origin,
    ) -> Result<Vec<Entry>, Error> {
        let query = query
            .map(|q| q.trim().to_lowercase())
            .filter(|q| !q.is_empty());
        if query.as_ref().is_some_and(|q| q.chars().count() > 200) {
            return Err(Error::InvalidRequest);
        }
        let _held = self.lock.lock().unwrap();
        let mut file = Self::load_file(state, project)?;
        let all = &mut file.entries;
        let now = now_ms();
        let terms = query.as_deref().map(terms).unwrap_or_default();
        // Each entry's score: matched terms, a title match counting double;
        // with a query, an entry must match at least one term.
        let mut hits: Vec<(usize, usize)> = all
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                e.current()
                    && kind.is_none_or(|k| e.kind == k)
                    && matches_mine(e, mine)
                    && since_ms.is_none_or(|ts| e.updated_ms >= ts)
            })
            .filter_map(|(i, e)| {
                if terms.is_empty() {
                    return Some((i, 0));
                }
                let (title, body) = (e.title.to_lowercase(), e.body.to_lowercase());
                let score: usize = terms
                    .iter()
                    .map(|t| {
                        if title.contains(t.as_str()) {
                            2
                        } else {
                            usize::from(body.contains(t.as_str()))
                        }
                    })
                    .sum();
                (score > 0).then_some((i, score))
            })
            .collect();
        hits.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then(all[b.0].weight(now).total_cmp(&all[a.0].weight(now)))
        });
        let mut hits: Vec<usize> = hits.into_iter().map(|(i, _)| i).collect();
        hits.truncate(limit.clamp(1, 20));
        for i in &hits {
            all[*i].record(
                if index { Action::Index } else { Action::Body },
                origin,
                now,
            );
            all[*i].recalls = all[*i].recalls.saturating_add(1);
        }
        let out = hits.iter().map(|i| all[*i].clone()).collect();
        Self::save_file(state, project, file)?;
        Ok(out)
    }

    /// Upkeep index for tidying project memory, without counting recalls.
    /// Lists candidates strictly in this order:
    /// 1. notes this session wrote,
    /// 2. duplicates (same kind and near-identical title),
    /// 3. notes never recalled or reaffirmed and older than [`UNUSED_UPKEEP_DAYS`],
    /// 4. fading notes,
    /// 5. unresolved attempts,
    /// 6. disputed notes.
    #[allow(clippy::too_many_arguments)]
    pub fn upkeep(
        &self,
        state: &StateDir,
        project: &str,
        session: Option<&str>,
        kind: Option<Kind>,
        mine: Option<Option<&str>>,
        since_ms: Option<u64>,
        limit: usize,
    ) -> Result<Vec<Value>, Error> {
        let _held = self.lock.lock().unwrap();
        let file = Self::load_file(state, project)?;
        let now = now_ms();
        Ok(build_upkeep(
            &file.entries,
            now,
            session,
            kind,
            mine,
            since_ms,
            limit,
        ))
    }

    /// The notes eligible for suggestions, without bodies or recall side effects.
    pub fn index(&self, state: &StateDir, project: &str) -> Result<Value, Error> {
        let all = self.list(state, project)?;
        let now = now_ms();
        let notes: Vec<_> = all
            .iter()
            .filter(|e| e.suggestible(now))
            .map(Entry::summary)
            .collect();
        Ok(json!(notes))
    }

    pub fn relevant(&self, state: &StateDir, project: &str, text: &str) -> Value {
        let all = self.list(state, project).unwrap_or_default();
        let query = note_match::terms(text);
        let now = now_ms();
        let mut hits: Vec<_> = all
            .iter()
            .filter(|e| e.suggestible(now))
            .filter_map(|e| {
                let title = note_match::terms(&e.title);
                let body = note_match::terms(&e.body);
                let score = 2 * query.intersection(&title).count()
                    + query
                        .intersection(&body)
                        .filter(|term| !title.contains(*term))
                        .count();
                (score > 0).then_some((e, score))
            })
            .collect();
        // Stable sort keeps the store's weight order for equal scores.
        hits.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
        json!(
            hits.into_iter()
                .take(3)
                .map(|(e, _)| e.summary())
                .collect::<Vec<_>>()
        )
    }
    /// What a context carries: counts by kind, every environment entry (up
    /// to [`BRIEF_ENVIRONMENT`]), then the heaviest others (up to
    /// [`BRIEF_RELEVANT`]), selected within [`BRIEF_BYTES`] of note text. Only
    /// titles and recall metadata are sent.
    pub fn for_context(&self, state: &StateDir, project: &str) -> serde_json::Value {
        let all = self.list(state, project).unwrap_or_default();
        let now = now_ms();
        let mut counts = serde_json::Map::new();
        for k in Kind::ALL {
            counts.insert(
                k.as_str().into(),
                all.iter()
                    .filter(|e| e.kind == k && e.current())
                    .count()
                    .into(),
            );
        }
        let mut budget = BRIEF_BYTES;
        let mut take = |e: &Entry| -> Option<serde_json::Value> {
            let size = e.title.len() + e.body.len();
            if size > budget {
                return None;
            }
            budget -= size;
            Some(serde_json::json!({
                "id": e.id, "kind": e.kind, "title": e.title,
                "pinned": e.pinned,
                "unstable": e.unstable(now),
            }))
        };
        let environment: Vec<_> = all
            .iter()
            .filter(|e| e.kind == Kind::Environment && e.current())
            .take(BRIEF_ENVIRONMENT)
            .filter_map(&mut take)
            .collect();
        let relevant: Vec<_> = all
            .iter()
            .filter(|e| e.kind != Kind::Environment && e.suggestible(now))
            .take(BRIEF_RELEVANT)
            .filter_map(&mut take)
            .collect();
        serde_json::json!({"counts": counts, "environment": environment, "relevant": relevant})
    }
}

fn matches_mine(entry: &Entry, mine: Option<Option<&str>>) -> bool {
    match mine {
        None => true,
        Some(Some(label)) => {
            entry.by.as_deref() == Some(label)
                || entry
                    .created_by
                    .as_deref()
                    .or_else(|| entry.history.last().and_then(|old| old.by.as_deref()))
                    == Some(label)
        }
        Some(None) => false,
    }
}

fn canonical_title_words(title: &str) -> Vec<char> {
    title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_lowercase().next().unwrap_or(c)
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .collect()
}

fn near_duplicate_title(a: &[char], b: &[char]) -> bool {
    if a == b {
        return !a.is_empty();
    }
    if a.len().min(b.len()) < 6 {
        return false;
    }
    if a.len().abs_diff(b.len()) > 2 {
        return false;
    }
    // Only cells within two edits of the diagonal can affect the result.
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![3; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        let row = i + 1;
        let first = row.saturating_sub(2).max(1);
        let last = (row + 2).min(b.len());
        curr[first - 1] = if first == 1 { row } else { 3 };
        if last < b.len() {
            curr[last + 1] = 3;
        }
        let mut row_min = curr[first - 1];
        for col in first..=last {
            let cost = usize::from(*ca != b[col - 1]);
            curr[col] = (prev[col] + 1)
                .min(curr[col - 1] + 1)
                .min(prev[col - 1] + cost);
            row_min = row_min.min(curr[col]);
        }
        if row_min > 2 {
            return false;
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()] <= 2
}

pub(super) fn build_upkeep(
    entries: &[Entry],
    now: u64,
    session: Option<&str>,
    kind: Option<Kind>,
    mine: Option<Option<&str>>,
    since_ms: Option<u64>,
    limit: usize,
) -> Vec<Value> {
    // Only non-replaced notes matching optional filters enter upkeep.
    let candidates: Vec<&Entry> = entries
        .iter()
        .filter(|e| {
            e.replaced_by.is_none()
                && kind.is_none_or(|k| e.kind == k)
                && matches_mine(e, mine)
                && since_ms.is_none_or(|ts| e.updated_ms >= ts)
        })
        .collect();

    // Detect near-duplicate siblings among current notes of the same kind
    // (comparing against all current notes of the project so filtered views
    // still surface duplicates accurately).
    let mut duplicate_of: std::collections::HashMap<&str, (&str, &str)> =
        std::collections::HashMap::new();
    let current_all: Vec<_> = entries
        .iter()
        .filter(|e| e.current())
        .map(|e| (e, canonical_title_words(&e.title)))
        .collect();
    for (i, (a, title_a)) in current_all.iter().enumerate() {
        for (b, title_b) in current_all.iter().skip(i + 1) {
            if a.kind == b.kind && near_duplicate_title(title_a, title_b) {
                duplicate_of
                    .entry(a.id.as_str())
                    .or_insert((b.id.as_str(), b.title.as_str()));
                duplicate_of
                    .entry(b.id.as_str())
                    .or_insert((a.id.as_str(), a.title.as_str()));
            }
        }
    }

    let reasons_for = |e: &Entry| -> Vec<(&'static str, String)> {
        let mut r = Vec::new();
        let unverified_days = now.saturating_sub(e.confirmed_ms) / DAY_MS;
        if session.is_some() && e.session.as_deref() == session && e.current() {
            r.push(("this_session", "written in this session".to_owned()));
        }
        if e.current()
            && let Some((other_id, other_title)) = duplicate_of.get(e.id.as_str())
        {
            r.push((
                "duplicate",
                format!("possible duplicate of {other_id} ({other_title})"),
            ));
        }
        if e.current()
            && !e.pinned
            && !e.edited_by_operator
            && e.recalls == 0
            && !e.ever_reaffirmed
            && e.confirmations == 0
            && unverified_days >= UNUSED_UPKEEP_DAYS
        {
            r.push((
                "unused",
                format!("never recalled or reaffirmed ({unverified_days}d old)"),
            ));
        }
        if e.current() && e.fading(now) {
            r.push((
                "fading",
                format!("fading ({unverified_days}d since last confirmation)"),
            ));
        }
        if e.current() && e.kind == Kind::Attempt && e.resolved_by.is_none() {
            r.push(("unresolved_attempt", "unresolved attempt".to_owned()));
        }
        if let Some(d) = &e.disputed {
            r.push(("disputed", format!("disputed: {}", d.reason)));
        }
        r
    };

    // Bucket strictly in priority order, deduplicating each note at its first bucket.
    let mut ranked: Vec<(u8, u64, &Entry, &'static str, Vec<String>)> = Vec::new();
    for e in candidates {
        let r = reasons_for(e);
        let Some(primary_cat) = r.first().map(|(c, _)| *c) else {
            continue;
        };
        let bucket = match primary_cat {
            "this_session" => 0,
            "duplicate" => 1,
            "unused" => 2,
            "fading" => 3,
            "unresolved_attempt" => 4,
            _ => 5,
        };
        let sort_key = match bucket {
            0 | 5 => u64::MAX.saturating_sub(e.updated_ms),
            _ => e.confirmed_ms,
        };
        let reasons: Vec<String> = r.into_iter().map(|(_, text)| text).collect();
        ranked.push((bucket, sort_key, e, primary_cat, reasons));
    }
    ranked.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.id.cmp(&b.2.id))
    });
    ranked.truncate(limit.clamp(1, 50));
    ranked
        .into_iter()
        .map(|(_, _, e, category, reasons)| {
            let reason = reasons.join("; ");
            let unverified_days = now.saturating_sub(e.confirmed_ms) / DAY_MS;
            json!({
                "id": e.id,
                "kind": e.kind,
                "title": e.title,
                "category": category,
                "reason": reason,
                "reasons": reasons,
                "pinned": e.pinned,
                "edited_by_operator": e.edited_by_operator,
                "confirmations": e.confirmations,
                "recalls": e.recalls,
                "unverified_days": unverified_days,
            })
        })
        .collect()
}
