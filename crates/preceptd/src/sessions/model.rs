use precept_ipc::Error;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

pub const MAX_GOAL: usize = 500;
pub const MAX_ITEM: usize = 200;
pub const MAX_ITEM_ID: usize = 24;
pub const MAX_OWNER: usize = 64;
pub const MAX_SUMMARY: usize = 1000;
pub const MAX_ABANDON_REASON: usize = 500;
pub const STALE_MS: u64 = 24 * 60 * 60 * 1000;
pub const IN_CONTEXT: usize = 5;
pub const MAX_CHECK: usize = 120;
pub const MAX_CANDIDATES: usize = 5;
pub const MAX_DECISION_FILES: usize = 8;
pub const MAX_PATH: usize = 200;

/// What a claim says happened: PASS, FAIL, SKIPPED or NOT_RUN.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaimStatus {
    #[serde(rename = "PASS")]
    Pass,
    #[serde(rename = "FAIL")]
    Fail,
    #[serde(rename = "SKIPPED")]
    Skipped,
    #[serde(rename = "NOT_RUN")]
    NotRun,
}

fn one_run() -> u32 {
    1
}

/// An agent's own account of a check it ran (or did not): always level
/// `reported`. Its stamp is read by the daemon when it is recorded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub id: String,
    pub check: String,
    pub status: ClaimStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    /// `<session id>/<claim id>` of an earlier claim this one checks again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverifies: Option<String>,
    /// The commit the check ran on, as the agent states it (an abbreviated
    /// or full lowercase hash) when it is recorded after HEAD moved on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran_on: Option<String>,
    /// How many times this check has been recorded in this session.
    #[serde(default = "one_run")]
    pub runs: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub at_ms: u64,
    pub on: crate::stamp::Stamp,
}

/// A claim as an agent files it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewClaim {
    #[serde(default, deserialize_with = "present")]
    pub id: Option<String>,
    pub check: String,
    pub status: ClaimStatus,
    #[serde(default, deserialize_with = "present")]
    pub reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub item: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub scope: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub reverifies: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub ran_on: Option<String>,
}

/// Someone continued the session by explicit resume.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Takeover {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub at_ms: u64,
    pub on: crate::stamp::Stamp,
    /// The state it was taken over from: `open` or `handover`.
    pub from: String,
    /// The conversation that took it over, when it said so; the session is
    /// then bound to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<String>,
}

/// A decision the developer made during the work, as the agent reports it:
/// what was decided, why, and the contract files it changed. Level
/// `reported`; it records a choice, it never authorizes one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<String>,
    /// Earlier decision id in this session that this decision supersedes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supersedes: Option<String>,
    /// Later decision id in this session that superseded this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub at_ms: u64,
    pub on: crate::stamp::Stamp,
    /// Carried from the continued session: it stays active (and can be
    /// superseded or landed) but does not count toward the active-decision cap,
    /// so a continuation always has room for the decisions made in it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub carried: bool,
    /// When the agent reported that the decision now lives in its contract
    /// files: from then on those files carry it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed: Option<Landed>,
}

/// The agent's report that a decision landed in its files, stamped then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Landed {
    pub at_ms: u64,
    pub on: crate::stamp::Stamp,
}

impl Decision {
    /// Neither superseded nor landed.
    pub fn is_active(&self) -> bool {
        self.superseded_by.is_none() && self.landed.is_none()
    }

    /// Active and made in this session: what the active-decision cap counts.
    pub fn counts_toward_cap(&self) -> bool {
        self.is_active() && !self.carried
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewDecision {
    #[serde(default, deserialize_with = "present")]
    pub id: Option<String>,
    pub text: String,
    #[serde(default, deserialize_with = "present")]
    pub reason: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default, deserialize_with = "present")]
    pub item: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub supersedes: Option<String>,
}

/// What the daemon itself recorded about the session when it was closed or
/// handed over: never supplied by an agent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attached {
    pub at_ms: u64,
    pub on: crate::stamp::Stamp,
    /// Observed: the session's requests in the evidence chain, by kind.
    pub observed: std::collections::BTreeMap<String, u64>,
    /// Enforced: gate denials on mediated calls, by rule key.
    pub enforced: std::collections::BTreeMap<String, u64>,
    /// Verified: the committed rule checks evaluated at that commit.
    pub verified: Vec<RuleCheck>,
    /// Reads that failed at close (`evidence`, `rule_checks`): their levels
    /// are unknown, not empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<String>,
}

/// An operator's decision to close a stale session as abandoned. The daemon
/// chooses handover when unfinished items remain, done otherwise.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Abandoned {
    pub by: String,
    pub at_ms: u64,
    pub on: crate::stamp::Stamp,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleCheck {
    pub rule: String,
    /// `verified`, `failing` or `unavailable`.
    pub status: String,
    pub passed: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemKind {
    Milestone,
    #[default]
    Task,
}

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Milestone => "milestone",
            Self::Task => "task",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ItemState {
    #[default]
    Todo,
    Doing,
    Blocked,
    Deferred,
    Done,
}

impl ItemState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Doing => "doing",
            Self::Blocked => "blocked",
            Self::Deferred => "deferred",
            Self::Done => "done",
        }
    }

    pub(super) fn next(self) -> &'static [Self] {
        use ItemState::{Blocked, Deferred, Doing, Done, Todo};
        match self {
            Todo => &[Doing, Done, Blocked, Deferred],
            Doing => &[Done, Blocked, Deferred],
            Blocked | Deferred => &[Todo, Doing, Done, Blocked, Deferred],
            Done => &[Todo],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    pub kind: ItemKind,
    pub state: ItemState,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub depends_on: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    /// The release and project commit of its last state change (or of its
    /// creation). Absent on items recorded before stamps existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_on: Option<crate::stamp::Stamp>,
    /// Whether this item was added or updated during the current ownership period.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reconciled: bool,
    /// `<session id>/<item id>` of another session's item this one carries on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewItem {
    #[serde(default, deserialize_with = "present")]
    pub id: Option<String>,
    pub text: String,
    #[serde(default)]
    pub kind: ItemKind,
    #[serde(default)]
    pub state: ItemState,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default, deserialize_with = "present")]
    pub owner: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub blocked_reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub continues: Option<String>,
}

impl NewItem {
    pub fn into_item(self, id: String, default_owner: Option<String>) -> Item {
        Item {
            id,
            text: self.text.trim().to_owned(),
            kind: self.kind,
            state: self.state,
            depends_on: self.depends_on,
            owner: self
                .owner
                .map(|owner| owner.trim().to_owned())
                .filter(|owner| !owner.is_empty())
                .or(default_owner),
            blocked_reason: self.blocked_reason.map(|reason| reason.trim().to_owned()),
            changed_on: None,
            reconciled: false,
            continues: self.continues,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Operation {
    Add {
        item: NewItem,
    },
    Update {
        id: String,
        #[serde(default, deserialize_with = "present")]
        text: Option<String>,
        #[serde(default, deserialize_with = "present")]
        kind: Option<ItemKind>,
        #[serde(default, deserialize_with = "present")]
        depends_on: Option<Vec<String>>,
        #[serde(default, deserialize_with = "present")]
        owner: Option<String>,
        #[serde(default, deserialize_with = "present")]
        blocked_reason: Option<String>,
    },
    Start {
        id: String,
    },
    Complete {
        id: String,
    },
    Defer {
        id: String,
    },
    Block {
        id: String,
        reason: String,
    },
    Reopen {
        id: String,
    },
    Remove {
        id: String,
    },
    /// Record a check as it happens (stamped now).
    Claim {
        claim: NewClaim,
    },
    /// Record a decision the developer made (stamped now).
    Decide {
        decision: NewDecision,
    },
    /// Report that an active decision now lives in its contract files
    /// (stamped now); `files` adds to the ones it named.
    Land {
        id: String,
        #[serde(default)]
        files: Vec<String>,
    },
    Constrain {
        text: String,
    },
    Unconstrain {
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Session {
    pub id: String,
    pub agent: Option<String>,
    pub conversation: Option<String>,
    pub status: String,
    pub started_ms: u64,
    pub updated_ms: u64,
    pub closed_ms: Option<u64>,
    pub goal: String,
    pub items: Vec<Item>,
    pub summary: Option<String>,
    pub rev: u64,
    /// What the work must not do or must keep; descriptive, never enforced.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<Claim>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub takeovers: Vec<Takeover>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attached: Option<Attached>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decisions: Vec<Decision>,
    /// The release and project commit when it started, last changed and
    /// closed. Absent on sessions recorded before stamps existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_on: Option<crate::stamp::Stamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_on: Option<crate::stamp::Stamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed_on: Option<crate::stamp::Stamp>,
    /// Present after an operator closed this stale session as abandoned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub abandoned: Option<Abandoned>,
    /// Earlier session this session continued from (`start_session continues_session`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continues_session: Option<String>,
    /// Newer session that continued this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continued_by: Option<String>,
}

impl Session {
    pub fn is_stale_at(&self, now_ms: u64) -> bool {
        self.status == "open"
            && self.continued_by.is_none()
            && now_ms.saturating_sub(self.updated_ms) > STALE_MS
    }
}

pub(super) fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

pub struct Abandon {
    pub id: String,
    pub expected_rev: u64,
    pub reason: String,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    #[serde(default, deserialize_with = "present")]
    pub id: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub conversation: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub goal: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub items: Option<Vec<NewItem>>,
    #[serde(default, deserialize_with = "present")]
    pub operations: Option<Vec<Operation>>,
    #[serde(default, deserialize_with = "present")]
    pub summary: Option<String>,
    #[serde(default, deserialize_with = "present")]
    pub expected_rev: Option<u64>,
    #[serde(default, deserialize_with = "present")]
    pub client: Option<String>,
    /// Start only.
    #[serde(default, deserialize_with = "present")]
    pub constraints: Option<Vec<String>>,
    /// Close only: final claims, stamped at close.
    #[serde(default, deserialize_with = "present")]
    pub claims: Option<Vec<NewClaim>>,
    /// Close only: `done` (default) or `handover`.
    #[serde(default, deserialize_with = "present")]
    pub outcome: Option<String>,
    /// Handover only: explicitly carry any untouched open items at expected_rev.
    #[serde(default, deserialize_with = "present")]
    pub carry_open_items: Option<bool>,
    /// Start only: continue an open or handed-over session (requires `expected_rev`).
    #[serde(default, deserialize_with = "present")]
    pub continues_session: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacyItem {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub depends_on: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LegacySession {
    pub id: String,
    pub agent: Option<String>,
    pub conversation: Option<String>,
    pub status: String,
    pub started_ms: u64,
    pub updated_ms: u64,
    pub closed_ms: Option<u64>,
    pub goal: String,
    pub done: Vec<LegacyItem>,
    pub doing: Vec<LegacyItem>,
    pub todo: Vec<LegacyItem>,
    pub summary: Option<String>,
    #[serde(default)]
    pub rev: u64,
}

impl LegacySession {
    pub fn into_session(self) -> Session {
        let mut items = Vec::new();
        let mut used = std::collections::HashSet::new();
        convert_legacy(self.doing, ItemState::Doing, "doing", &mut items, &mut used);
        convert_legacy(self.todo, ItemState::Todo, "todo", &mut items, &mut used);
        convert_legacy(self.done, ItemState::Done, "done", &mut items, &mut used);
        let mut session = Session {
            id: self.id,
            agent: self.agent,
            conversation: self.conversation,
            status: self.status,
            started_ms: self.started_ms,
            updated_ms: self.updated_ms,
            closed_ms: self.closed_ms,
            goal: self.goal,
            items,
            summary: self.summary,
            rev: self.rev,
            constraints: vec![],
            claims: vec![],
            takeovers: vec![],
            attached: None,
            decisions: vec![],
            started_on: None,
            updated_on: None,
            closed_on: None,
            abandoned: None,
            continues_session: None,
            continued_by: None,
        };
        normalize_legacy_dependencies(&mut session.items);
        session
    }
}

fn convert_legacy(
    list: Vec<LegacyItem>,
    state: ItemState,
    suffix: &str,
    out: &mut Vec<Item>,
    used: &mut std::collections::HashSet<String>,
) {
    let mut ids = HashMap::new();
    for item in &list {
        let id = unique_legacy_id(&item.id, suffix, used);
        used.insert(id.clone());
        ids.insert(item.id.clone(), id);
    }
    for item in list {
        // Format 1 allowed starting before same-list dependencies completed;
        // defer those items instead of making the whole file unreadable.
        let state = if state == ItemState::Doing && !item.depends_on.is_empty() {
            ItemState::Todo
        } else {
            state
        };
        out.push(Item {
            id: ids[&item.id].clone(),
            text: item.text,
            kind: ItemKind::Task,
            state,
            depends_on: item
                .depends_on
                .iter()
                .map(|dep| ids.get(dep).cloned().unwrap_or_else(|| dep.clone()))
                .collect(),
            owner: None,
            blocked_reason: None,
            changed_on: None,
            reconciled: false,
            continues: None,
        });
    }
}

fn normalize_legacy_dependencies(items: &mut [Item]) {
    let known: std::collections::HashSet<String> =
        items.iter().map(|item| item.id.clone()).collect();
    for item in items.iter_mut() {
        let mut seen = std::collections::HashSet::new();
        item.depends_on
            .retain(|dep| dep != &item.id && known.contains(dep) && seen.insert(dep.clone()));
    }
    while let Some((from, dependency)) = legacy_cycle_edge(items) {
        items[from].depends_on.remove(dependency);
    }
}

fn legacy_cycle_edge(items: &[Item]) -> Option<(usize, usize)> {
    let by_id: HashMap<String, usize> = items
        .iter()
        .enumerate()
        .map(|(index, item)| (item.id.clone(), index))
        .collect();
    fn visit(
        index: usize,
        items: &[Item],
        by_id: &HashMap<String, usize>,
        colors: &mut [u8],
    ) -> Option<(usize, usize)> {
        colors[index] = 1;
        for (position, dep) in items[index].depends_on.iter().enumerate() {
            let next = by_id[dep];
            match colors[next] {
                1 => return Some((index, position)),
                0 => {
                    if let Some(edge) = visit(next, items, by_id, colors) {
                        return Some(edge);
                    }
                }
                _ => {}
            }
        }
        colors[index] = 2;
        None
    }
    let mut colors = vec![0_u8; items.len()];
    for index in 0..items.len() {
        if colors[index] == 0
            && let Some(edge) = visit(index, items, &by_id, &mut colors)
        {
            return Some(edge);
        }
    }
    None
}

fn unique_legacy_id(base: &str, suffix: &str, used: &std::collections::HashSet<String>) -> String {
    if !used.contains(base) {
        return base.to_owned();
    }
    let stem = base.trim_end_matches('-');
    let room = MAX_ITEM_ID.saturating_sub(suffix.len() + 1);
    let stem: String = stem.chars().take(room).collect();
    let candidate = format!("{stem}-{suffix}");
    if !used.contains(&candidate) {
        return candidate;
    }
    for n in 2..=99 {
        let tail = format!("-{suffix}-{n}");
        let room = MAX_ITEM_ID.saturating_sub(tail.len());
        let stem: String = stem.chars().take(room).collect();
        let candidate = format!("{stem}{tail}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    base.to_owned()
}

pub fn invalid(field: impl Into<String>, reason: impl Into<String>) -> Error {
    Error::InvalidWorkState {
        field: field.into(),
        reason: reason.into(),
    }
}

pub fn text(raw: &str, max: usize, field: &str) -> Result<Option<String>, Error> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > max {
        return Err(invalid(field, format!("at most {max} characters")));
    }
    if trimmed.chars().any(|c| c.is_control() && c != '\n') {
        return Err(invalid(field, "control characters are not allowed"));
    }
    Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
}

pub fn required_text(raw: &str, max: usize, field: &str) -> Result<String, Error> {
    text(raw, max, field)?.ok_or_else(|| invalid(field, "required"))
}

pub fn owner(raw: &str, field: &str) -> Result<Option<String>, Error> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > MAX_OWNER {
        return Err(invalid(field, format!("at most {MAX_OWNER} characters")));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(invalid(field, "control characters are not allowed"));
    }
    Ok((!trimmed.is_empty()).then(|| trimmed.to_owned()))
}

/// `<session id>/<id>`: a 16-hex session id and an item or claim id.
pub fn valid_reference(value: &str) -> bool {
    value.split_once('/').is_some_and(|(sid, id)| {
        sid.len() == 16
            && sid
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && valid_item_id(id)
    })
}

/// An abbreviated or full lowercase commit hash.
pub fn valid_commit(value: &str) -> bool {
    (7..=64).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A repository-relative path: no root, no `..`, no backslashes or controls.
pub fn valid_repo_path(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_PATH
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value.chars().any(char::is_control)
        && value
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

pub fn valid_item_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ITEM_ID
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn validate_items_bounded(items: &[Item], max_items: usize) -> Result<(), Error> {
    if items.len() > max_items {
        return Err(invalid(
            "items",
            format!(
                "at most {max_items} items; continue into a new session with start_session continues_session"
            ),
        ));
    }
    let mut by_id = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        let field = format!("items[{index}]");
        if !valid_item_id(&item.id) {
            return Err(invalid(
                format!("{field}.id"),
                "use at most 24 lowercase letters, digits or hyphens",
            ));
        }
        if by_id.insert(item.id.as_str(), index).is_some() {
            return Err(invalid(format!("{field}.id"), "duplicate id"));
        }
        required_text(&item.text, MAX_ITEM, &format!("{field}.text"))?;
        if item.depends_on.len() > max_items {
            return Err(invalid(
                format!("{field}.depends_on"),
                format!("at most {max_items} dependencies"),
            ));
        }
        let mut seen = std::collections::HashSet::new();
        for dep in &item.depends_on {
            if !valid_item_id(dep) || dep == &item.id {
                return Err(invalid(
                    format!("{field}.depends_on"),
                    "dependency ids must be valid and cannot name the item itself",
                ));
            }
            if !seen.insert(dep.as_str()) {
                return Err(invalid(
                    format!("{field}.depends_on"),
                    "duplicate dependency",
                ));
            }
        }
        if let Some(value) = &item.owner {
            owner(value, &format!("{field}.owner"))?;
        }
        match (&item.state, &item.blocked_reason) {
            (ItemState::Blocked, None) => {
                return Err(invalid(
                    format!("{field}.blocked_reason"),
                    format!("item `{}` is blocked; provide a blocked reason", item.id),
                ));
            }
            (ItemState::Blocked, Some(reason)) => {
                required_text(reason, MAX_ITEM, &format!("{field}.blocked_reason"))?;
            }
            (_, Some(_)) => {
                return Err(invalid(
                    format!("{field}.blocked_reason"),
                    format!(
                        "item `{}` is {}; remove the blocked reason or use block",
                        item.id,
                        item.state.as_str()
                    ),
                ));
            }
            _ => {}
        }
    }
    for (index, item) in items.iter().enumerate() {
        for dep in &item.depends_on {
            if !by_id.contains_key(dep.as_str()) {
                return Err(invalid(
                    format!("items[{index}].depends_on"),
                    "dependency must name an item in this session",
                ));
            }
        }
        if matches!(item.state, ItemState::Doing | ItemState::Done) {
            let unfinished: Vec<_> = item
                .depends_on
                .iter()
                .filter_map(|dep| {
                    (items[by_id[dep.as_str()]].state != ItemState::Done).then_some(dep.as_str())
                })
                .collect();
            if !unfinished.is_empty() {
                return Err(invalid(
                    format!("items[{index}].depends_on"),
                    format!(
                        "item `{}` is {}; mark its dependencies {} done or change the item's state",
                        item.id,
                        item.state.as_str(),
                        unfinished.join(", ")
                    ),
                ));
            }
        }
    }
    let mut colors = vec![0_u8; items.len()];
    for index in 0..items.len() {
        if cycle(index, items, &by_id, &mut colors) {
            return Err(invalid(
                format!("items[{index}].depends_on"),
                "dependency cycle",
            ));
        }
    }
    Ok(())
}

fn cycle(index: usize, items: &[Item], by_id: &HashMap<&str, usize>, colors: &mut [u8]) -> bool {
    if colors[index] == 1 {
        return true;
    }
    if colors[index] == 2 {
        return false;
    }
    colors[index] = 1;
    for dep in &items[index].depends_on {
        let next = by_id[dep.as_str()];
        if cycle(next, items, by_id, colors) {
            return true;
        }
    }
    colors[index] = 2;
    false
}
