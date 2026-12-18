use super::model::{
    self, ArchivedTask, Attached, Claim, ClaimStatus, ConstraintState, Decision, FileV3,
    IN_CONTEXT, Item, ItemState, MAX_CANDIDATES, MAX_CHECK, MAX_DECISION_FILES, MAX_GOAL, MAX_ITEM,
    MAX_SUMMARY, NewClaim, NewDecision, Operation, Session, Takeover, Task, TaskConstraint,
    TaskStatus, Update, invalid, required_text, valid_item_id,
};
use crate::evidence::nearest_rank;
use crate::stamp::Stamp;
use crate::state::StateDir;
use precept_core::operator::SessionCaps;
use precept_ipc::{Error, transport::new_private};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
    sync::Mutex,
};

#[derive(Deserialize)]
struct Version {
    format: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileV2 {
    format: u32,
    sessions: Vec<Session>,
}

pub const MAX_ARCHIVED_TASKS: usize = 100;
pub const MAX_SESSION_FILE: u64 = 4 * 1024 * 1024;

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

fn valid_task_id(id: &str) -> bool {
    id.len() == 8
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn unique_task_id(tasks: &[Task]) -> Result<String, Error> {
    for _ in 0..32 {
        let id = generated_id()?;
        if !tasks.iter().any(|task| task.id == id) {
            return Ok(id);
        }
    }
    Err(Error::Unavailable)
}

fn validate_sessions(sessions: &mut [Session]) -> Result<(), Error> {
    if sessions.len() > SessionCaps::MAX_SESSIONS {
        return Err(Error::Unavailable);
    }
    resolve_continuation_text(sessions)?;
    let mut ids = HashSet::new();
    for session in sessions {
        if session.id.is_empty()
            || session.id.len() > 32
            || !ids.insert(session.id.clone())
            || !matches!(session.status.as_str(), "open" | "handover" | "closed")
            || session.constraints.len() > SessionCaps::MAX_CONSTRAINTS
            || session.claims.len() > SessionCaps::MAX_CLAIMS
            || session.takeovers.len() > SessionCaps::MAX_TAKEOVERS
            || session.decisions.len() > SessionCaps::MAX_DECISIONS * 2
        {
            return Err(Error::Unavailable);
        }
        required_text(&session.goal, MAX_GOAL, "goal").map_err(|_| Error::Unavailable)?;
        if let Some(usage) = &session.client_usage {
            model::validate_client_usage(usage).map_err(|_| Error::Unavailable)?;
        }
        if let Some(summary) = &session.summary {
            model::text(summary, MAX_SUMMARY, "summary").map_err(|_| Error::Unavailable)?;
        }
        for (index, constraint) in session.constraints.iter().enumerate() {
            required_text(constraint, MAX_ITEM, &format!("constraints[{index}]"))
                .map_err(|_| Error::Unavailable)?;
        }
        for (index, item) in session.items.iter_mut().enumerate() {
            if let Some(owner) = &item.owner {
                item.owner = model::owner(owner, &format!("items[{index}].owner"))
                    .map_err(|_| Error::Unavailable)?;
            }
        }
        model::validate_items_bounded(&session.items, SessionCaps::MAX_ITEMS)
            .map_err(|_| Error::Unavailable)?;
    }
    Ok(())
}

fn validate_v3(file: &mut FileV3) -> Result<(), Error> {
    if file.format != 3
        || file.tasks.len() > SessionCaps::MAX_SESSIONS
        || file.archived_tasks.len() > MAX_ARCHIVED_TASKS
    {
        return Err(Error::Unavailable);
    }
    validate_sessions(&mut file.sessions)?;
    let sessions: HashMap<_, _> = file.sessions.iter().map(|s| (s.id.as_str(), s)).collect();
    for session in &file.sessions {
        let mut current = session;
        let mut visited = HashSet::new();
        while let Some(parent) = current.delegated_by.as_deref() {
            current = sessions.get(parent).ok_or(Error::Unavailable)?;
            if current.task_id != session.task_id || !visited.insert(parent) {
                return Err(Error::Unavailable);
            }
        }
    }
    let mut ids = HashSet::new();
    for task in &file.tasks {
        if !valid_task_id(&task.id)
            || !ids.insert(task.id.clone())
            || task.constraints.len() > SessionCaps::MAX_CONSTRAINTS
            || task.parent_task_id.is_some()
            || task.external_ref.as_ref().is_some_and(|reference| {
                reference.id.is_empty()
                    || reference.id.chars().count() > 128
                    || reference.id.chars().any(char::is_control)
            })
        {
            return Err(Error::Unavailable);
        }
        required_text(&task.goal, MAX_GOAL, "goal").map_err(|_| Error::Unavailable)?;
        for constraint in &task.constraints {
            required_text(&constraint.text, MAX_ITEM, "constraint")
                .map_err(|_| Error::Unavailable)?;
            if constraint.state == ConstraintState::Recorded
                && (constraint.acknowledged_by.is_some() || constraint.acknowledged_at_ms.is_some())
            {
                return Err(Error::Unavailable);
            }
        }
    }
    if file.sessions.iter().any(|session| {
        !valid_task_id(&session.task_id)
            || !file.tasks.iter().any(|task| task.id == session.task_id)
    }) {
        return Err(Error::Unavailable);
    }
    Ok(())
}

pub(super) fn migrate_v2(mut sessions: Vec<Session>) -> Result<FileV3, Error> {
    validate_sessions(&mut sessions)?;
    let count = sessions.len();
    let by_id: HashMap<&str, usize> = sessions
        .iter()
        .enumerate()
        .map(|(index, session)| (session.id.as_str(), index))
        .collect();
    let mut parents: Vec<usize> = (0..count).collect();
    fn root(parents: &mut [usize], mut index: usize) -> usize {
        while parents[index] != index {
            let parent = parents[index];
            parents[index] = parents[parent];
            index = parents[index];
        }
        index
    }
    for (index, session) in sessions.iter().enumerate() {
        for target in [
            session.continues_session.as_deref(),
            session.continued_by.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if let Some(&other) = by_id.get(target) {
                let a = root(&mut parents, index);
                let b = root(&mut parents, other);
                if a != b {
                    parents[b] = a;
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for index in 0..count {
        let root = root(&mut parents, index);
        groups.entry(root).or_default().push(index);
    }
    let mut groups: Vec<Vec<usize>> = groups.into_values().collect();
    groups.sort_by_key(|group| {
        group
            .iter()
            .map(|&index| sessions[index].started_ms)
            .min()
            .unwrap_or(0)
    });
    let mut tasks = Vec::with_capacity(groups.len());
    for mut group in groups {
        group.sort_by_key(|&index| (sessions[index].started_ms, sessions[index].id.clone()));
        let root = group
            .iter()
            .copied()
            .find(|&index| sessions[index].continues_session.is_none())
            .unwrap_or(group[0]);
        let open = group.iter().any(|&index| {
            sessions[index].status == "open"
                || (sessions[index].status == "handover" && sessions[index].continued_by.is_none())
        });
        let abandoned = group
            .iter()
            .any(|&index| sessions[index].abandoned.is_some());
        let status = if open {
            TaskStatus::Open
        } else if abandoned {
            TaskStatus::Abandoned
        } else {
            TaskStatus::Done
        };
        let mut constraints: Vec<TaskConstraint> = Vec::new();
        let mut ordered = group.clone();
        ordered.sort_by_key(|&index| {
            (
                sessions[index].updated_ms,
                sessions[index].started_ms,
                sessions[index].id.clone(),
            )
        });
        for index in ordered {
            let session = &sessions[index];
            for text in &session.constraints {
                if let Some(existing) = constraints.iter_mut().find(|c| &c.text == text) {
                    if session.updated_ms >= existing.added_at_ms {
                        existing.added_by = session.agent.clone();
                        existing.added_at_ms = session.updated_ms;
                    }
                } else {
                    constraints.push(TaskConstraint {
                        text: text.clone(),
                        state: ConstraintState::Recorded,
                        added_by: session.agent.clone(),
                        added_at_ms: session.updated_ms,
                        acknowledged_by: None,
                        acknowledged_at_ms: None,
                    });
                }
            }
        }
        if constraints.len() > SessionCaps::MAX_CONSTRAINTS {
            return Err(Error::Unavailable);
        }
        let updated_ms = group
            .iter()
            .map(|&index| sessions[index].updated_ms)
            .max()
            .unwrap_or(0);
        let closed_ms = (status != TaskStatus::Open).then(|| {
            group
                .iter()
                .map(|&index| {
                    sessions[index]
                        .closed_ms
                        .unwrap_or(sessions[index].updated_ms)
                })
                .max()
                .unwrap_or(updated_ms)
        });
        let closed_reason = group
            .iter()
            .filter_map(|&index| {
                sessions[index]
                    .abandoned
                    .as_ref()
                    .map(|a| (a.at_ms, a.reason.clone()))
            })
            .max_by_key(|(at_ms, _)| *at_ms)
            .map(|(_, reason)| reason)
            .or_else(|| {
                group
                    .iter()
                    .filter_map(|&index| {
                        sessions[index]
                            .summary
                            .as_ref()
                            .map(|summary| (sessions[index].updated_ms, summary.clone()))
                    })
                    .max_by_key(|(at_ms, _)| *at_ms)
                    .map(|(_, summary)| summary)
            });
        let task = Task {
            id: unique_task_id(&tasks)?,
            goal: sessions[root].goal.clone(),
            status,
            implicit: true,
            parent_task_id: None,
            constraints,
            external_ref: None,
            created_ms: sessions[root].started_ms,
            updated_ms,
            closed_ms,
            closed_reason,
            rev: group
                .iter()
                .map(|&index| sessions[index].rev)
                .max()
                .unwrap_or(1),
        };
        for index in group {
            sessions[index].task_id = task.id.clone();
        }
        tasks.push(task);
    }
    let mut file = FileV3 {
        format: 3,
        tasks,
        sessions,
        archived_tasks: vec![],
    };
    validate_v3(&mut file)?;
    Ok(file)
}

fn backup_path(state: &StateDir, project: &str) -> PathBuf {
    let base = file_name(project).replace(".json", ".v2.bak");
    let first = state.path().join(&base);
    if !first.exists() {
        return first;
    }
    let stamped = state.path().join(format!("{base}-{}", now_ms()));
    if !stamped.exists() {
        return stamped;
    }
    for suffix in 2..=100 {
        let candidate = state.path().join(format!("{base}-{}-{suffix}", now_ms()));
        if !candidate.exists() {
            return candidate;
        }
    }
    stamped
}

pub(super) fn persist_migration(
    state: &StateDir,
    project: &str,
    original: &str,
    file: &FileV3,
    before_rename: impl FnOnce() -> Result<(), Error>,
) -> Result<(), Error> {
    let body = serde_json::to_vec(file).map_err(|_| Error::Unavailable)?;
    if body.len() as u64 > MAX_SESSION_FILE {
        return Err(Error::TooLarge);
    }
    let backup = backup_path(state, project);
    let mut backup_file = new_private(&backup)?;
    if let Err(error) = backup_file
        .write_all(original.as_bytes())
        .and_then(|_| backup_file.sync_all())
        .map_err(|_| Error::Unavailable)
    {
        let _ = std::fs::remove_file(backup);
        return Err(error);
    }
    let name = file_name(project);
    let temporary = state
        .path()
        .join(format!(".{name}.v3.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    let written = new_private(&temporary).and_then(|mut output| {
        output
            .write_all(&body)
            .and_then(|_| output.sync_all())
            .map_err(|_| Error::Unavailable)
    });
    if let Err(error) = written.and_then(|_| before_rename()).and_then(|_| {
        std::fs::rename(&temporary, state.path().join(name)).map_err(|_| Error::Unavailable)
    }) {
        let _ = std::fs::remove_file(temporary);
        return Err(error);
    }
    Ok(())
}

fn clear_parent(file: &mut FileV3, id: &str) {
    for session in &mut file.sessions {
        if session.delegated_by.as_deref() == Some(id) {
            session.delegated_by = None;
        }
    }
}

fn evict_session(file: &mut FileV3, keep: Option<&str>) -> bool {
    let Some(at) = file.sessions.iter().rposition(|session| {
        Some(session.id.as_str()) != keep
            && (session.status == "closed" || session.continued_by.is_some())
            && file
                .tasks
                .iter()
                .any(|task| task.id == session.task_id && task.status != TaskStatus::Open)
    }) else {
        return false;
    };
    let removed = file.sessions.remove(at);
    clear_parent(file, &removed.id);
    true
}

fn compact_tasks(file: &mut FileV3, session_counts: &HashMap<String, usize>) {
    let mut archived = Vec::new();
    file.tasks.retain(|task| {
        let has_sessions = file
            .sessions
            .iter()
            .any(|session| session.task_id == task.id);
        if has_sessions {
            return true;
        }
        if task.status != TaskStatus::Open {
            archived.push(ArchivedTask {
                id: task.id.clone(),
                goal: task.goal.clone(),
                status: task.status,
                constraint_count: task.constraints.len(),
                session_count: session_counts.get(&task.id).copied().unwrap_or(0),
                created_ms: task.created_ms,
                closed_ms: task.closed_ms,
                closed_reason: task.closed_reason.clone(),
            });
        }
        false
    });
    file.archived_tasks.extend(archived);
    file.archived_tasks
        .sort_by(|a, b| b.closed_ms.cmp(&a.closed_ms).then_with(|| b.id.cmp(&a.id)));
    if file.archived_tasks.len() > MAX_ARCHIVED_TASKS {
        file.archived_tasks.truncate(MAX_ARCHIVED_TASKS);
    }
}

fn prepare_sessions_for_save(sessions: &mut [Session]) {
    let texts = continuation_texts(sessions);
    for session in sessions {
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
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ClientUsageTotals {
    pub input_tokens: Option<u64>,
    pub cached_input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub cost_usd_micros: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct WorkloadStats {
    pub tasks: u64,
    pub sessions: u64,
    pub sessions_with_client_usage: u64,
    pub avg_rev_tenths: u64,
    pub total_claims: u64,
    pub total_constraints: u64,
    pub calls_p50: u64,
    pub calls_p90: u64,
    pub delivered_bytes: u64,
    pub delivered_bytes_p50: u64,
    pub delivered_bytes_p90: u64,
    pub client_usage_totals: ClientUsageTotals,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Workloads {
    pub short_single_session: WorkloadStats,
    pub multi_session_relay: WorkloadStats,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SessionCoverage {
    pub sessions_with_model: u64,
    pub model_switches: u64,
    pub multi_model_tasks: u64,
    pub multi_client_tasks: u64,
    pub delegated_sessions: u64,
    pub inclusive_reports: u64,
    pub sessions_with_token_pair: u64,
    pub sessions_with_cost: u64,
    pub decisions: u64,
    pub decisions_with_reason: u64,
    pub total_sessions: u64,
    pub sessions_with_client_usage: u64,
    pub sessions_linked_to_task: u64,
}

// Summaries have no constraint states or per-session evidence.
#[derive(Default, Serialize)]
pub struct TaskHistory {
    pub retained_tasks: usize,
    pub archived_tasks: usize,
    pub archived_constraints: usize,
    pub recorded_constraints: usize,
    pub acknowledged_constraints: usize,
    pub supported_constraints: usize,
}

impl TaskHistory {
    fn since(file: &FileV3, since_ms: u64) -> Self {
        let mut history = Self::default();
        for task in file.tasks.iter().filter(|t| t.created_ms >= since_ms) {
            history.retained_tasks += 1;
            for constraint in &task.constraints {
                match constraint.state {
                    ConstraintState::Recorded => history.recorded_constraints += 1,
                    ConstraintState::Acknowledged => history.acknowledged_constraints += 1,
                    ConstraintState::SupportedByEvidence => history.supported_constraints += 1,
                }
            }
        }
        for task in file
            .archived_tasks
            .iter()
            .filter(|t| t.created_ms >= since_ms)
        {
            history.archived_tasks += 1;
            history.archived_constraints = history
                .archived_constraints
                .saturating_add(task.constraint_count);
        }
        history
    }
}

pub struct SessionActivityStats {
    pub history: TaskHistory,
    pub workloads: Workloads,
    pub coverage: SessionCoverage,
}

/// Prefer full sessions when trimming the oldest summaries alone would suffice.
/// Leave the archive intact if another session must be evicted anyway.
pub(super) fn encode_within_limit(
    file: &mut FileV3,
    limit: usize,
) -> Result<Option<Vec<u8>>, Error> {
    let body = serde_json::to_vec(file).map_err(|_| Error::Unavailable)?;
    if body.len() <= limit {
        return Ok(Some(body));
    }
    let mut excess = body.len() - limit;
    for (i, task) in file.archived_tasks.iter().enumerate().rev() {
        let bytes = serde_json::to_vec(task)
            .map_err(|_| Error::Unavailable)?
            .len();
        // The first element has no preceding comma.
        excess = excess.saturating_sub(bytes + usize::from(i > 0));
        if excess == 0 {
            file.archived_tasks.truncate(i);
            return serde_json::to_vec(file)
                .map(Some)
                .map_err(|_| Error::Unavailable);
        }
    }
    Ok(None)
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

    fn load(state: &StateDir, project: &str) -> Result<FileV3, Error> {
        let Some(text) = state.read_bounded(&file_name(project), MAX_SESSION_FILE)? else {
            return Ok(FileV3::empty());
        };
        let version: Version = serde_json::from_str(&text).map_err(|_| Error::Unavailable)?;
        match version.format {
            2 => {
                let file: FileV2 = serde_json::from_str(&text).map_err(|_| Error::Unavailable)?;
                if file.format != 2 {
                    return Err(Error::Unavailable);
                }
                let migrated = migrate_v2(file.sessions)?;
                persist_migration(state, project, &text, &migrated, || Ok(()))?;
                Ok(migrated)
            }
            3 => {
                let mut file: FileV3 =
                    serde_json::from_str(&text).map_err(|_| Error::Unavailable)?;
                validate_v3(&mut file)?;
                Ok(file)
            }
            _ => Err(Error::Unavailable),
        }
    }

    fn ensure_new_session_capacity(
        file: &FileV3,
        max_sessions: usize,
        new_task: bool,
    ) -> Result<(), Error> {
        let active = file
            .tasks
            .iter()
            .filter(|task| task.status == TaskStatus::Open)
            .count();
        if new_task && active >= max_sessions {
            return Err(invalid(
                "max_sessions",
                format!(
                    "all {max_sessions} active Task slots are occupied; close a stale session or abandon stale work before starting a fresh Task"
                ),
            ));
        }
        if file.sessions.len() < max_sessions {
            return Ok(());
        }
        let frees_slot = file.sessions.iter().any(|session| {
            (session.status == "closed" || session.continued_by.is_some())
                && file
                    .tasks
                    .iter()
                    .any(|task| task.id == session.task_id && task.status != TaskStatus::Open)
        });
        if file.sessions.len() == max_sessions && frees_slot {
            return Ok(());
        }
        Err(invalid(
            "max_sessions",
            format!(
                "all {max_sessions} hot session slots belong to open Tasks; close or abandon stale work before starting another session"
            ),
        ))
    }

    fn save(
        state: &StateDir,
        project: &str,
        mut file: FileV3,
        keep: Option<&str>,
        max_sessions: usize,
    ) -> Result<(), Error> {
        let session_counts = file
            .sessions
            .iter()
            .fold(HashMap::new(), |mut counts, session| {
                *counts.entry(session.task_id.clone()).or_insert(0) += 1;
                counts
            });
        file.sessions.sort_by(|a, b| {
            b.updated_ms
                .cmp(&a.updated_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        loop {
            while file.sessions.len() > max_sessions && evict_session(&mut file, keep) {}
            compact_tasks(&mut file, &session_counts);
            prepare_sessions_for_save(&mut file.sessions);
            if let Some(body) = encode_within_limit(&mut file, MAX_SESSION_FILE as usize)? {
                return state.write_bounded(&file_name(project), &body, MAX_SESSION_FILE);
            }
            if !evict_session(&mut file, keep) {
                return Err(Error::TooLarge);
            }
        }
    }

    pub(super) fn history(&self, state: &StateDir, project: &str) -> Result<FileV3, Error> {
        let _held = self.lock.lock().unwrap();
        Self::load(state, project)
    }

    pub fn list(&self, state: &StateDir, project: &str) -> Result<Vec<Session>, Error> {
        let mut file = self.history(state, project)?;
        file.sessions
            .sort_by_key(|s| std::cmp::Reverse(s.updated_ms));
        Ok(file.sessions)
    }

    pub fn tasks(&self, state: &StateDir, project: &str) -> Result<Vec<Task>, Error> {
        let _held = self.lock.lock().unwrap();
        Ok(Self::load(state, project)?.tasks)
    }

    /// Workload totals and coverage for retained v3 Tasks and sessions started
    /// in the window. Session-only evidence has no direct Task id, so an event
    /// carrying both ids is counted only in `activity_by_task`.
    pub fn activity_stats(
        &self,
        state: &StateDir,
        project: &str,
        since_ms: u64,
        activity_by_task: &BTreeMap<String, crate::evidence::TaskActivity>,
        activity_by_session: &BTreeMap<String, crate::evidence::TaskActivity>,
    ) -> Result<SessionActivityStats, Error> {
        let _held = self.lock.lock().unwrap();
        let file = Self::load(state, project)?;
        let mut workloads = Workloads::default();
        let mut coverage = SessionCoverage::default();
        let task_ids: HashSet<&str> = file.tasks.iter().map(|task| task.id.as_str()).collect();
        for session in file
            .sessions
            .iter()
            .filter(|session| session.started_ms >= since_ms)
        {
            coverage.total_sessions = coverage.total_sessions.saturating_add(1);
            coverage.delegated_sessions += u64::from(session.delegated_by.is_some());
            for decision in session.decisions.iter().filter(|d| !d.carried) {
                coverage.decisions += 1;
                coverage.decisions_with_reason += u64::from(decision.reason.is_some());
            }
            if let Some(usage) = &session.client_usage {
                coverage.sessions_with_model +=
                    u64::from(usage.model.as_ref().is_some_and(|m| !m.trim().is_empty()));
                coverage.model_switches += usage.model_changes.len() as u64;
                coverage.inclusive_reports += u64::from(usage.includes_children == Some(true));
                if usage.countable() {
                    coverage.sessions_with_client_usage += 1;
                    coverage.sessions_with_token_pair +=
                        u64::from(usage.input_tokens.is_some() && usage.output_tokens.is_some());
                    coverage.sessions_with_cost += u64::from(usage.cost_usd_micros.is_some());
                }
            }
            coverage.sessions_linked_to_task = coverage
                .sessions_linked_to_task
                .saturating_add(u64::from(task_ids.contains(session.task_id.as_str())));
        }
        let mut short_calls = Vec::new();
        let mut short_bytes = Vec::new();
        let mut relay_calls = Vec::new();
        let mut relay_bytes = Vec::new();
        for task in &file.tasks {
            let sessions: Vec<&Session> = file
                .sessions
                .iter()
                .filter(|session| session.task_id == task.id && session.started_ms >= since_ms)
                .collect();
            if sessions.is_empty() {
                continue;
            }
            let mut models = HashSet::new();
            let mut clients = HashSet::new();
            for session in &sessions {
                if let Some(agent) = &session.agent {
                    clients.insert(agent.as_str());
                }
                if let Some(usage) = &session.client_usage {
                    models.extend(
                        usage
                            .model
                            .iter()
                            .chain(&usage.model_changes)
                            .map(|m| m.trim())
                            .filter(|m| !m.is_empty()),
                    );
                }
            }
            coverage.multi_model_tasks += u64::from(models.len() > 1);
            coverage.multi_client_tasks += u64::from(clients.len() > 1);
            let all_sessions: Vec<&Session> = file
                .sessions
                .iter()
                .filter(|session| session.task_id == task.id)
                .collect();
            let relay = !task.implicit
                || all_sessions.len() > 1
                || all_sessions.iter().any(|session| {
                    session.status == "handover"
                        || session.continues_session.is_some()
                        || session.continued_by.is_some()
                        || !session.takeovers.is_empty()
                });
            let (workload, calls, bytes) = if relay {
                (
                    &mut workloads.multi_session_relay,
                    &mut relay_calls,
                    &mut relay_bytes,
                )
            } else {
                (
                    &mut workloads.short_single_session,
                    &mut short_calls,
                    &mut short_bytes,
                )
            };
            let mut task_activity = activity_by_task.get(&task.id).copied().unwrap_or_default();
            for session in &all_sessions {
                if let Some(activity) = activity_by_session.get(&session.id) {
                    task_activity.calls = task_activity.calls.saturating_add(activity.calls);
                    task_activity.response_bytes = task_activity
                        .response_bytes
                        .saturating_add(activity.response_bytes);
                }
            }
            workload.tasks = workload.tasks.saturating_add(1);
            workload.sessions = workload.sessions.saturating_add(sessions.len() as u64);
            workload.delivered_bytes = workload
                .delivered_bytes
                .saturating_add(task_activity.response_bytes);
            calls.push(task_activity.calls);
            bytes.push(task_activity.response_bytes);
            for session in sessions {
                workload.avg_rev_tenths = workload
                    .avg_rev_tenths
                    .saturating_add(session.rev.saturating_mul(10));
                workload.total_claims = workload
                    .total_claims
                    .saturating_add(session.claims.len() as u64);
                workload.total_constraints = workload
                    .total_constraints
                    .saturating_add(session.constraints.len() as u64);
                if let Some(usage) = session.client_usage.as_ref().filter(|u| u.countable()) {
                    workload.sessions_with_client_usage =
                        workload.sessions_with_client_usage.saturating_add(1);
                    let totals = &mut workload.client_usage_totals;
                    for (total, reported) in [
                        (&mut totals.input_tokens, usage.input_tokens),
                        (&mut totals.cached_input_tokens, usage.cached_input_tokens),
                        (&mut totals.output_tokens, usage.output_tokens),
                        (&mut totals.cost_usd_micros, usage.cost_usd_micros),
                    ] {
                        if let Some(value) = reported {
                            *total = Some(total.unwrap_or_default().saturating_add(value));
                        }
                    }
                }
            }
        }
        for (workload, mut calls, mut bytes) in [
            (
                &mut workloads.short_single_session,
                short_calls,
                short_bytes,
            ),
            (&mut workloads.multi_session_relay, relay_calls, relay_bytes),
        ] {
            workload.avg_rev_tenths = workload
                .avg_rev_tenths
                .checked_div(workload.sessions)
                .unwrap_or(0);
            calls.sort_unstable();
            bytes.sort_unstable();
            workload.calls_p50 = nearest_rank(&calls, 50);
            workload.calls_p90 = nearest_rank(&calls, 90);
            workload.delivered_bytes_p50 = nearest_rank(&bytes, 50);
            workload.delivered_bytes_p90 = nearest_rank(&bytes, 90);
        }
        Ok(SessionActivityStats {
            history: TaskHistory::since(&file, since_ms),
            workloads,
            coverage,
        })
    }

    pub fn task(&self, state: &StateDir, project: &str, id: &str) -> Result<Task, Error> {
        let _held = self.lock.lock().unwrap();
        Self::load(state, project)?
            .tasks
            .into_iter()
            .find(|task| task.id == id)
            .ok_or(Error::NotFound)
    }

    pub fn get(&self, state: &StateDir, project: &str, id: &str) -> Result<Session, Error> {
        let _held = self.lock.lock().unwrap();
        Self::load(state, project)?
            .sessions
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
        if update.claims.is_some() || update.outcome.is_some() || update.client_usage.is_some() {
            return Err(invalid(
                if update.claims.is_some() {
                    "claims"
                } else if update.outcome.is_some() {
                    "outcome"
                } else {
                    "client_usage"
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
        if update.task_id.is_some() && (update.id.is_some() || update.continues_session.is_some()) {
            return Err(invalid(
                "task_id",
                "cannot be combined with resume_session_id or continues_session",
            ));
        }
        update
            .selector
            .validate()
            .map_err(|_| invalid("selector", "invalid applicability labels"))?;
        if update.delegated_by.is_some() && update.task_id.is_none() {
            return Err(invalid("delegated_by", "requires task_id"));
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
                .sessions
                .iter()
                .position(|s| s.id == old_id)
                .ok_or(Error::NotFound)?;
            if expected != all.sessions[old_index].rev {
                return Err(Error::Conflict);
            }
            if !matches!(all.sessions[old_index].status.as_str(), "open" | "handover")
                || all.sessions[old_index].continued_by.is_some()
            {
                return Err(Error::InvalidTransition);
            }
            if conversation.is_some()
                && all
                    .sessions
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
                None => all.sessions[old_index].goal.clone(),
            };
            let old_items = &all.sessions[old_index].items;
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
            let known = continuable(&all.sessions, None);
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

            let task_id = all.sessions[old_index].task_id.clone();
            let task_index = all
                .tasks
                .iter()
                .position(|task| task.id == task_id)
                .ok_or(Error::Unavailable)?;
            let mut merged_constraints = all.tasks[task_index]
                .constraints
                .iter()
                .map(|constraint| constraint.text.clone())
                .collect::<Vec<_>>();
            for constraint in &all.sessions[old_index].constraints {
                if !merged_constraints.contains(constraint) {
                    merged_constraints.push(constraint.clone());
                }
            }
            let mut added_constraints = false;
            for text in &constraints {
                if !merged_constraints.contains(text) {
                    merged_constraints.push(text.clone());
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
            let mut active: Vec<&Decision> = all.sessions[old_index]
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

            Self::ensure_new_session_capacity(&all, caps.max_sessions, false)?;
            add_task_constraints(&mut all.tasks[task_index], &constraints, agent.clone(), now);
            all.tasks[task_index].updated_ms = now;
            all.tasks[task_index].rev += 1;

            // Mutate old session: close as handover and point to the new one.
            let old = &mut all.sessions[old_index];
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
                task_id,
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
                delegated_by: None,
                client_usage: None,
            };
            all.sessions.push(session.clone());
            Self::save(state, project, all, Some(&session.id), caps.max_sessions)?;
            return Ok(session);
        }

        if let Some(parent) = &update.delegated_by {
            let session = all
                .sessions
                .iter()
                .find(|s| &s.id == parent && Some(&s.task_id) == update.task_id.as_ref())
                .ok_or(Error::NotFound)?;
            if session.status != "open" {
                return Err(Error::InvalidTransition);
            }
        }
        let attached_task = match update.task_id.as_deref() {
            Some(id) => {
                let index = all
                    .tasks
                    .iter()
                    .position(|task| task.id == id)
                    .ok_or(Error::NotFound)?;
                if all.tasks[index].status != TaskStatus::Open {
                    return Err(Error::InvalidTransition);
                }
                Some(index)
            }
            None => None,
        };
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
                    .sessions
                    .iter()
                    .any(|s| s.id != id && s.status == "open" && s.conversation == conversation)
            {
                return Err(invalid(
                    "conversation_id",
                    "this conversation already records an open session; close or hand it over first",
                ));
            }
            let session = all
                .sessions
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
            if let Some(goal) = update.goal.as_deref() {
                session.goal = required_text(goal, MAX_GOAL, "goal")?;
            }
            let mut added_constraints = false;
            for text in &constraints {
                if !session.constraints.contains(text) {
                    session.constraints.push(text.clone());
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
            let mut found = session.clone();
            let task_index = all
                .tasks
                .iter()
                .position(|task| task.id == found.task_id)
                .ok_or(Error::Unavailable)?;
            add_task_constraints(&mut all.tasks[task_index], &constraints, agent.clone(), now);
            all.tasks[task_index].updated_ms = now;
            all.tasks[task_index].rev += 1;
            found.constraints = all.tasks[task_index]
                .constraints
                .iter()
                .map(|constraint| constraint.text.clone())
                .collect();
            if let Some(stored) = all
                .sessions
                .iter_mut()
                .find(|session| session.id == found.id)
            {
                stored.constraints = found.constraints.clone();
            }
            Self::save(state, project, all, Some(&found.id), caps.max_sessions)?;
            return Ok(found);
        }
        let goal = match update.goal.as_deref() {
            Some(raw) => required_text(raw, MAX_GOAL, "goal")?,
            None => match attached_task {
                Some(index) => all.tasks[index].goal.clone(),
                None => required_text("", MAX_GOAL, "goal")?,
            },
        };
        if conversation.is_some()
            && let Some(session) = all.sessions.iter_mut().find(|session| {
                session.status == "open"
                    && session.conversation == conversation
                    && session.agent == agent
            })
        {
            if update.delegated_by.is_some() && session.delegated_by != update.delegated_by {
                return Err(invalid(
                    "delegated_by",
                    "cannot reparent an existing session",
                ));
            }
            if update
                .task_id
                .as_deref()
                .is_some_and(|task_id| task_id != session.task_id)
            {
                return Err(invalid(
                    "task_id",
                    "this conversation already records an open session for another Task",
                ));
            }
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
            let task_index = all
                .tasks
                .iter()
                .position(|task| task.id == found.task_id)
                .ok_or(Error::Unavailable)?;
            all.tasks[task_index].updated_ms = now;
            all.tasks[task_index].rev += 1;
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
        let known = continuable(&all.sessions, None);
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
        let task_id = match attached_task {
            Some(index) => {
                Self::ensure_new_session_capacity(&all, caps.max_sessions, false)?;
                add_task_constraints(&mut all.tasks[index], &constraints, agent.clone(), now);
                all.tasks[index].updated_ms = now;
                all.tasks[index].rev += 1;
                all.tasks[index].id.clone()
            }
            None => {
                Self::ensure_new_session_capacity(&all, caps.max_sessions, true)?;
                let mut task = Task {
                    id: unique_task_id(&all.tasks)?,
                    goal: goal.clone(),
                    status: TaskStatus::Open,
                    implicit: true,
                    parent_task_id: None,
                    constraints: vec![],
                    external_ref: None,
                    created_ms: now,
                    updated_ms: now,
                    closed_ms: None,
                    closed_reason: None,
                    rev: 1,
                };
                add_task_constraints(&mut task, &constraints, agent.clone(), now);
                let id = task.id.clone();
                all.tasks.push(task);
                id
            }
        };
        let constraints = match attached_task {
            Some(index) => all.tasks[index]
                .constraints
                .iter()
                .map(|constraint| constraint.text.clone())
                .collect(),
            None => constraints,
        };
        let mut nonce = [0_u8; 8];
        getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
        let session = Session {
            id: nonce.iter().map(|b| format!("{b:02x}")).collect(),
            task_id,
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
            delegated_by: update.delegated_by,
            client_usage: None,
        };
        all.sessions.push(session.clone());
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
            &mut Default::default(),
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
        diagnostics: &mut crate::diagnostics::Diagnostics,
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
        if update.delegated_by.is_some() {
            return Err(invalid(
                "delegated_by",
                "only allowed when starting a session",
            ));
        }
        if update.task_id.is_some() || update.include_context.is_some() {
            return Err(invalid(
                "request",
                "task_id and include_context are only allowed when starting a session",
            ));
        }
        if !update.selector.is_empty() {
            return Err(invalid("selector", "only allowed when starting a session"));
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
            && (update.summary.is_some()
                || update.claims.is_some()
                || update.outcome.is_some()
                || update.client_usage.is_some())
        {
            let field = if update.summary.is_some() {
                "summary"
            } else if update.claims.is_some() {
                "claims"
            } else if update.outcome.is_some() {
                "outcome"
            } else {
                "client_usage"
            };
            return Err(invalid(field, "only allowed when closing a session"));
        }
        let client_usage = update
            .client_usage
            .as_ref()
            .map(model::validate_client_usage)
            .transpose()?;
        let _held = self.lock.lock().unwrap();
        let mut all = Self::load(state, project)?;
        let known = continuable(&all.sessions, Some(id));
        let session_index = all
            .sessions
            .iter()
            .position(|session| session.id == id)
            .ok_or(Error::NotFound)?;
        let task_index = all
            .tasks
            .iter()
            .position(|task| task.id == all.sessions[session_index].task_id)
            .ok_or(Error::Unavailable)?;
        let session = &mut all.sessions[session_index];
        let task = &mut all.tasks[task_index];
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
                        if !task.constraints.iter().any(|c| c.text == text) {
                            if task.constraints.len() >= caps.max_constraints {
                                return Err(invalid(
                                    field,
                                    format!(
                                        "at most {} constraints; remove one with unconstrain or continue into a new session with start_session continues_session",
                                        caps.max_constraints
                                    ),
                                ));
                            }
                            add_task_constraints(
                                task,
                                std::slice::from_ref(&text),
                                agent.clone(),
                                now_ms(),
                            );
                            if !session.constraints.contains(&text) {
                                session.constraints.push(text.clone());
                            }
                            (format!("added constraint: {text}"), None)
                        } else {
                            if !session.constraints.contains(&text) {
                                session.constraints.push(text.clone());
                            }
                            acknowledge_constraint(task, &text, agent.clone(), now_ms(), &field)?
                        }
                    }
                    Operation::AckConstraint { text } => {
                        acknowledge_constraint(task, text, agent.clone(), now_ms(), &field)?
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
                        task.constraints
                            .retain(|constraint| constraint.text != removed);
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
            session.attached = diagnostics.measure(crate::diagnostics::Phase::Attach, attached);
            for item in &mut session.items {
                if item.state == ItemState::Doing {
                    item.state = ItemState::Todo;
                    item.blocked_reason = None;
                }
            }
            if let Some(summary) = &update.summary {
                session.summary = model::text(summary, MAX_SUMMARY, "summary")?;
            }
            if update.client_usage.is_some() {
                session.client_usage = client_usage;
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
        task.updated_ms = now;
        task.rev += 1;
        if close && !handover && task.implicit {
            let another_active = all.sessions.iter().any(|other| {
                other.id != out.id && other.task_id == out.task_id && other.status == "open"
            });
            if !another_active {
                task.status = TaskStatus::Done;
                task.closed_ms = Some(now);
                task.closed_reason = out.summary.clone();
            }
        }
        let active_constraints: HashSet<&str> = task
            .constraints
            .iter()
            .map(|constraint| constraint.text.as_str())
            .collect();
        for other in all
            .sessions
            .iter_mut()
            .filter(|other| other.task_id == out.task_id)
        {
            other
                .constraints
                .retain(|constraint| active_constraints.contains(constraint.as_str()));
        }
        diagnostics.measure(crate::diagnostics::Phase::Save, || {
            Self::save(state, project, all, Some(&out.id), caps.max_sessions)
        })?;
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
            .sessions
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
        let task_index = all
            .tasks
            .iter()
            .position(|task| task.id == out.task_id)
            .ok_or(Error::Unavailable)?;
        let another_open = all.sessions.iter().any(|other| {
            other.id != out.id && other.task_id == out.task_id && other.status == "open"
        });
        let task = &mut all.tasks[task_index];
        task.updated_ms = now;
        task.rev += 1;
        if task.implicit && !another_open {
            task.status = TaskStatus::Abandoned;
            task.closed_ms = Some(now);
            task.closed_reason = out.abandoned.as_ref().map(|a| a.reason.clone());
        }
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
        let mut file = Self::load(state, project)?;
        let before = file.sessions.len();
        file.sessions.retain(|session| session.id != id);
        if file.sessions.len() == before {
            return Err(Error::NotFound);
        }
        clear_parent(&mut file, id);
        Self::save(state, project, file, None, SessionCaps::MAX_SESSIONS)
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

fn add_task_constraints(
    task: &mut Task,
    constraints: &[String],
    added_by: Option<String>,
    added_at_ms: u64,
) {
    for text in constraints {
        if !task.constraints.iter().any(|c| &c.text == text) {
            task.constraints.push(TaskConstraint {
                text: text.clone(),
                state: ConstraintState::Recorded,
                added_by: added_by.clone(),
                added_at_ms,
                acknowledged_by: None,
                acknowledged_at_ms: None,
            });
        }
    }
}

fn acknowledge_constraint(
    task: &mut Task,
    text: &str,
    agent: Option<String>,
    at_ms: u64,
    field: &str,
) -> Result<(String, Option<String>), Error> {
    let text = required_text(text, MAX_ITEM, &format!("{field}.text"))?;
    let constraint = task
        .constraints
        .iter_mut()
        .find(|constraint| constraint.text == text)
        .ok_or_else(|| invalid(format!("{field}.text"), "Task constraint not found"))?;
    if constraint.state != ConstraintState::Recorded {
        return Ok((
            format!("kept Task constraint {:?}: {text}", constraint.state),
            Some(format!(
                "Task constraint is already {:?}; no acknowledgement change applied: {text}",
                constraint.state
            )),
        ));
    }
    constraint.state = ConstraintState::Acknowledged;
    constraint.acknowledged_by = agent;
    constraint.acknowledged_at_ms = Some(at_ms);
    Ok((format!("acknowledged Task constraint: {text}"), None))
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
        | Operation::Unconstrain { .. }
        | Operation::AckConstraint { .. } => {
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
