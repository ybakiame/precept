//! Evidence: each project's agent activity, persisted as a hash chain so it
//! survives restarts and any change in the middle shows. One line per agent
//! request (what kind, which client and session, the outcome and counts, and
//! for a gate denial the key of the rule that denied, and the release and
//! project commit it happened on, exact method and delivery counts, and an
//! optional Task correlation id; never values, selectors, paths, commands,
//! session bodies or file contents), each carrying the
//! SHA-256 of the line before. Integrity only, not a signature: whoever can
//! write the daemon's private state can rewrite it whole, but not edit or
//! drop an entry unnoticed. Bounded; the oldest entries are dropped with the
//! hash of the last one kept as the chain's base.
use crate::activity::{Counts, Kind, Via};
use crate::state::StateDir;
use precept_core::agents::BindingSource;
use precept_core::pointer::digest;
use precept_ipc::Error;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Mutex;

/// The most entries kept per project; past it the file is compacted to
/// [`KEEP`].
pub const MAX_ENTRIES: usize = 1500;
pub const KEEP: usize = 1000;
/// The largest evidence file read.
const MAX_FILE: u64 = 2 * 1024 * 1024;
/// The chain's base before anything was dropped.
const FORMAT: u32 = 2;
const GENESIS: &str = "genesis";

/// What one entry records (hashed together with the previous hash).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Body {
    pub seq: u64,
    pub at_ms: u64,
    pub kind: Kind,
    pub via: Via,
    pub client: Option<String>,
    pub session: Option<String>,
    pub outcome: String,
    pub duration_ms: u64,
    pub counts: Option<Counts>,
    /// The key of the committed rule a gate denial came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// The release and project commit it happened on. Absent on entries
    /// written before stamps existed (their hashes cover no stamp).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stamp: Option<crate::stamp::Stamp>,
    /// How this MCP session bound, never its folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding_source: Option<BindingSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_full: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_omitted: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<crate::diagnostics::Diagnostics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<precept_core::build_identity::Build>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    #[serde(flatten)]
    body: Body,
    prev: String,
    hash: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    format: u32,
    base: String,
    dropped: u64,
}

fn hash(prev: &str, body: &Body) -> String {
    let json = serde_json::to_string(body).unwrap_or_default();
    digest(format!("{prev}\n{json}").as_bytes())
}

/// A project's chain as loaded: its entries, base and verification.
#[derive(Default)]
struct Chain {
    raw: Option<String>,
    format: u32,
    base: String,
    dropped: u64,
    lines: Vec<Line>,
    /// The first entry whose hash or link does not hold, if any.
    broken_at: Option<u64>,
}

impl Chain {
    fn verify(&mut self) {
        let mut prev = self.base.clone();
        self.broken_at = None;
        let mut seq = self.dropped;
        for l in &self.lines {
            if seq.checked_add(1) != Some(l.body.seq)
                || l.prev != prev
                || l.hash != hash(&l.prev, &l.body)
            {
                self.broken_at = Some(l.body.seq);
                return;
            }
            seq = l.body.seq;
            prev = l.hash.clone();
        }
    }
    fn last(&self) -> (String, u64) {
        self.lines.last().map_or_else(
            || (self.base.clone(), self.dropped),
            |l| (l.hash.clone(), l.body.seq),
        )
    }
}

/// The chain's state for display.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Status {
    pub ok: bool,
    pub entries: usize,
    pub dropped: u64,
    pub broken_at: Option<u64>,
}

pub(crate) fn nearest_rank(sorted: &[u64], percentile: usize) -> u64 {
    if sorted.is_empty() {
        0
    } else {
        sorted[(sorted.len() * percentile - 1) / 100]
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CallStats {
    pub duration_ms_p50: u64,
    pub duration_ms_p90: u64,
    #[serde(skip)]
    durations: Vec<u64>,
    pub calls: u64,
    pub errors: u64,
    pub response_bytes: u64,
    pub request_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct TaskActivity {
    pub calls: u64,
    pub response_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AvoidableCalls {
    pub duplicate_context_reads: u64,
    pub update_before_close: u64,
    pub successful_update_close_pairs: usize,
    pub update_close_gap_ms_p50: Option<u64>,
    pub retry_after_error: u64,
}

#[derive(Clone)]
struct PreviousCall {
    method: Option<String>,
    kind: Kind,
    outcome: String,
}

#[derive(Default)]
struct ActorState {
    last_context_head: Option<Option<String>>,
    previous: Option<PreviousCall>,
}

#[derive(Default, Serialize)]
pub struct MemoryReads {
    pub by_id: u64,
    pub search_bodies: u64,
    pub index_entries: u64,
    pub upkeep_entries: u64,
    pub unclassified_calls: u64,
}

impl MemoryReads {
    fn add(&mut self, method: &str, body: &Body) {
        use crate::diagnostics::RecallResults;
        match method {
            "memory.get" => self.by_id += 1,
            "memory.recall" => match body.diagnostics.as_ref().and_then(|d| d.recall) {
                Some(RecallResults::Bodies(n)) => {
                    self.search_bodies = self.search_bodies.saturating_add(n as u64)
                }
                Some(RecallResults::Index(n)) => {
                    self.index_entries = self.index_entries.saturating_add(n as u64)
                }
                Some(RecallResults::Upkeep(n)) => {
                    self.upkeep_entries = self.upkeep_entries.saturating_add(n as u64)
                }
                None => self.unclassified_calls += 1,
            },
            _ => {}
        }
    }
}

#[derive(Default)]
pub struct Stats {
    pub memory_reads: MemoryReads,
    pub diagnostics: crate::diagnostics::Totals,
    pub calls: u64,
    pub ok: u64,
    pub errors: u64,
    pub response_bytes: u64,
    pub request_bytes: u64,
    pub context_bytes: u64,
    pub session_bytes: u64,
    pub memory_bytes: u64,
    pub rules_full: u64,
    pub rules_omitted: u64,
    pub events_with_response_bytes: u64,
    pub events_with_request_bytes: u64,
    pub starts_with_context: TaskActivity,
    pub by_build: BTreeMap<String, CallStats>,
    pub by_method: BTreeMap<String, CallStats>,
    pub by_client: BTreeMap<String, CallStats>,
    pub activity_by_task: BTreeMap<String, TaskActivity>,
    pub activity_by_session: BTreeMap<String, TaskActivity>,
    pub avoidable_calls: AvoidableCalls,
}

/// Every project's chain, loaded on first use and kept in memory.
pub struct Evidence {
    chains: Mutex<BTreeMap<String, Chain>>,
}

fn file_name(project: &str) -> String {
    format!("evidence-{project}.jsonl")
}

fn load(state: &StateDir, project: &str) -> Result<Chain, Error> {
    let Some(text) = state.read_bounded(&file_name(project), MAX_FILE)? else {
        return Ok(Chain {
            base: GENESIS.into(),
            ..Default::default()
        });
    };
    let mut lines = text.lines();
    let header: Header = lines
        .next()
        .and_then(|h| serde_json::from_str(h).ok())
        .filter(|h: &Header| {
            matches!(h.format, 1 | FORMAT)
                && if h.dropped == 0 {
                    h.base == GENESIS
                } else {
                    h.base.len() == 64 && h.base.bytes().all(|b| b.is_ascii_hexdigit())
                }
        })
        .ok_or(Error::InvalidRequest)?;
    let mut chain = Chain {
        format: header.format,
        base: header.base,
        dropped: header.dropped,
        ..Default::default()
    };
    for (i, raw) in lines.enumerate() {
        match serde_json::from_str::<Line>(raw) {
            Ok(l) => chain.lines.push(l),
            // An unreadable line breaks the chain where it stands.
            Err(_) => {
                chain.broken_at = Some(chain.dropped.saturating_add(i as u64 + 1));
                return Ok(chain);
            }
        }
    }
    chain.verify();
    if !text.ends_with('\n') {
        chain.broken_at.get_or_insert(chain.last().1.max(1));
    }
    chain.raw = Some(text);
    Ok(chain)
}

// Format 2 prevents an older strict reader from treating a new entry as
// a corrupt tail. Keep the exact retained hashes and advance only after sync.
fn rewrite(
    state: &StateDir,
    project: &str,
    chain: &mut Chain,
    line: Line,
    raw: &str,
    compact: bool,
) -> Result<(), Error> {
    let mut start = chain.lines.len();
    let mut bytes = raw.len();
    let budget = if compact {
        MAX_FILE as usize * 3 / 4
    } else {
        MAX_FILE as usize
    };
    // Reserve space for a format, a SHA-256 anchor and a u64 sequence.
    const HEADER_RESERVE: usize = 160;
    let mut suffix = Vec::new();
    for old in chain.lines.iter().rev() {
        if compact && suffix.len() + 1 >= KEEP {
            break;
        }
        let encoded = serde_json::to_string(old).map_err(|_| Error::Unavailable)?;
        if bytes + encoded.len() + 1 + HEADER_RESERVE > budget {
            break;
        }
        bytes += encoded.len() + 1;
        suffix.push(encoded);
        start -= 1;
    }
    let (base, dropped) = if start == 0 {
        (chain.base.clone(), chain.dropped)
    } else {
        let last = &chain.lines[start - 1];
        (last.hash.clone(), last.body.seq)
    };
    let mut text = serde_json::to_string(&Header {
        format: FORMAT,
        base: base.clone(),
        dropped,
    })
    .map_err(|_| Error::Unavailable)?;
    text.push('\n');
    for row in suffix.iter().rev() {
        text.push_str(row);
        text.push('\n');
    }
    text.push_str(raw);
    state.write_bounded(&file_name(project), text.as_bytes(), MAX_FILE)?;
    chain.lines.drain(..start);
    chain.lines.push(line);
    chain.base = base;
    chain.dropped = dropped;
    chain.format = FORMAT;
    chain.raw = Some(text);
    Ok(())
}

/// Counts by a key (a request kind, a rule key).
pub type KeyCounts = BTreeMap<String, u64>;

/// One entry to append (the chain fills in its number and hashes).
pub struct Entry {
    pub kind: Kind,
    pub via: Via,
    pub client: Option<String>,
    pub session: Option<String>,
    pub outcome: String,
    pub duration_ms: u64,
    pub counts: Option<Counts>,
    pub at_ms: u64,
    pub rule: Option<String>,
    pub stamp: crate::stamp::Stamp,
    pub binding_source: Option<BindingSource>,
    pub method: Option<String>,
    pub response_bytes: Option<u64>,
    pub task_id: Option<String>,
    pub rules_full: Option<u32>,
    pub rules_omitted: Option<u32>,
    pub request_bytes: Option<u64>,
    pub diagnostics: Option<crate::diagnostics::Diagnostics>,
}

/// How often one rule denied a tool call: its key, the count and the last
/// time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Denials {
    pub rule: String,
    pub count: u64,
    pub last_ms: u64,
}

impl Evidence {
    pub fn new() -> Self {
        Self {
            chains: Mutex::new(BTreeMap::new()),
        }
    }
    fn with<T>(
        &self,
        state: &StateDir,
        project: &str,
        f: impl FnOnce(&mut Chain) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let mut chains = self.chains.lock().unwrap_or_else(|e| e.into_inner());
        if !chains.contains_key(project) {
            chains.insert(project.to_owned(), load(state, project)?);
        }
        f(chains.get_mut(project).expect("loaded above"))
    }
    /// Append only to an intact chain matching the last durable snapshot.
    pub fn append(&self, state: &StateDir, project: &str, e: Entry) -> Result<(), Error> {
        self.with(state, project, |chain| {
            if chain.broken_at.is_some() {
                return Err(Error::InvalidRequest);
            }
            let name = file_name(project);
            if state.read_bounded(&name, MAX_FILE)? != chain.raw {
                return Err(Error::Conflict);
            }
            let (prev, seq) = chain.last();
            let body = Body {
                seq: seq.checked_add(1).ok_or(Error::TooLarge)?,
                at_ms: e.at_ms,
                kind: e.kind,
                via: e.via,
                client: e.client,
                session: e.session,
                outcome: e.outcome,
                duration_ms: e.duration_ms,
                counts: e.counts,
                rule: e.rule,
                stamp: Some(e.stamp),
                binding_source: e.binding_source,
                method: e.method,
                response_bytes: e.response_bytes,
                task_id: e.task_id,
                rules_full: e.rules_full,
                rules_omitted: e.rules_omitted,
                request_bytes: e.request_bytes,
                diagnostics: e.diagnostics,
                build: Some(precept_core::build_identity::Build::current()),
            };
            let line = Line {
                hash: hash(&prev, &body),
                prev,
                body,
            };
            let mut raw = serde_json::to_string(&line).map_err(|_| Error::Unavailable)?;
            raw.push('\n');
            let used = chain.raw.as_ref().map_or(0, String::len);
            let compact = chain.lines.len() >= MAX_ENTRIES || used + raw.len() > MAX_FILE as usize;
            if compact || chain.format != FORMAT {
                return rewrite(state, project, chain, line, &raw, compact);
            }
            let mut file = precept_ipc::transport::open_private(&state.path().join(name), true)?;
            if std::io::Seek::seek(&mut file, std::io::SeekFrom::End(0))
                .map_err(|_| Error::Unavailable)?
                != used as u64
            {
                return Err(Error::Conflict);
            }
            file.write_all(raw.as_bytes())
                .and_then(|_| file.sync_data())
                .map_err(|_| Error::Unavailable)?;
            chain.raw.get_or_insert_default().push_str(&raw);
            chain.lines.push(line);
            Ok(())
        })
    }
    /// Newest first, at most `limit`, older than `before` (a number) when
    /// given; and whether there are more.
    pub fn list(
        &self,
        state: &StateDir,
        project: &str,
        before: Option<u64>,
        limit: usize,
    ) -> Result<(Vec<Body>, bool), Error> {
        self.with(state, project, |chain| {
            let mut out: Vec<Body> = chain
                .lines
                .iter()
                .rev()
                .filter(|l| before.is_none_or(|b| l.body.seq < b))
                .take(limit + 1)
                .map(|l| l.body.clone())
                .collect();
            let more = out.len() > limit;
            out.truncate(limit);
            Ok((out, more))
        })
    }
    /// Numeric delivery totals and avoidable-call counts for retained entries
    /// at or after `since_ms`.
    pub fn stats(&self, state: &StateDir, project: &str, since_ms: u64) -> Result<Stats, Error> {
        self.with(state, project, |chain| {
            let mut out = Stats::default();
            let mut actors: BTreeMap<(Option<String>, Option<String>), ActorState> =
                BTreeMap::new();
            let mut previous_by_client: BTreeMap<Option<String>, PreviousCall> = BTreeMap::new();
            let mut previous_by_session = BTreeMap::new();
            let mut gaps = Vec::new();
            for line in &chain.lines {
                let body = &line.body;
                if body.at_ms < since_ms {
                    continue;
                }
                if let Some(d) = &body.diagnostics {
                    out.diagnostics.add(d);
                }
                let failed = !matches!(body.outcome.as_str(), "ok" | "allow" | "deny");
                let bytes = body.response_bytes.unwrap_or(0);
                let request_bytes = body.request_bytes.unwrap_or(0);
                out.calls = out.calls.saturating_add(1);
                out.ok = out.ok.saturating_add(u64::from(!failed));
                out.errors = out.errors.saturating_add(u64::from(failed));
                out.response_bytes = out.response_bytes.saturating_add(bytes);
                out.request_bytes = out.request_bytes.saturating_add(request_bytes);
                out.events_with_response_bytes = out
                    .events_with_response_bytes
                    .saturating_add(u64::from(body.response_bytes.is_some()));
                out.events_with_request_bytes = out
                    .events_with_request_bytes
                    .saturating_add(u64::from(body.request_bytes.is_some()));
                out.rules_full = out
                    .rules_full
                    .saturating_add(u64::from(body.rules_full.unwrap_or(0)));
                out.rules_omitted = out
                    .rules_omitted
                    .saturating_add(u64::from(body.rules_omitted.unwrap_or(0)));
                let method = body.method.as_deref().unwrap_or("unknown");
                if body.outcome == "ok" {
                    out.memory_reads.add(method, body);
                }
                if method == "session.start" && body.outcome == "ok" && body.rules_full.is_some() {
                    out.starts_with_context.calls += 1;
                    out.starts_with_context.response_bytes =
                        out.starts_with_context.response_bytes.saturating_add(bytes);
                }
                if method.starts_with("context.") {
                    out.context_bytes = out.context_bytes.saturating_add(bytes);
                } else if method.starts_with("session.") {
                    out.session_bytes = out.session_bytes.saturating_add(bytes);
                } else if method.starts_with("memory.") {
                    out.memory_bytes = out.memory_bytes.saturating_add(bytes);
                }
                let build = body
                    .build
                    .as_ref()
                    .map_or_else(|| "unknown".to_owned(), |b| b.label());
                for entry in [
                    out.by_build.entry(build).or_default(),
                    out.by_method.entry(method.to_owned()).or_default(),
                    out.by_client
                        .entry(body.client.clone().unwrap_or_else(|| "unknown".to_owned()))
                        .or_default(),
                ] {
                    entry.durations.push(body.duration_ms);
                    entry.calls = entry.calls.saturating_add(1);
                    entry.errors = entry.errors.saturating_add(u64::from(failed));
                    entry.response_bytes = entry.response_bytes.saturating_add(bytes);
                    entry.request_bytes = entry.request_bytes.saturating_add(request_bytes);
                }

                let actor = actors
                    .entry((body.client.clone(), body.session.clone()))
                    .or_default();
                if method == "context.get" {
                    let head = body.stamp.as_ref().and_then(|stamp| stamp.head.clone());
                    if actor.last_context_head.as_ref() == Some(&head) {
                        out.avoidable_calls.duplicate_context_reads = out
                            .avoidable_calls
                            .duplicate_context_reads
                            .saturating_add(1);
                    }
                    actor.last_context_head = Some(head);
                }
                if let Some(previous) = &actor.previous
                    && previous.outcome != "ok"
                {
                    let same_call = match (&previous.method, &body.method) {
                        (Some(before), Some(now)) => before == now,
                        _ => previous.kind == body.kind,
                    };
                    if same_call {
                        out.avoidable_calls.retry_after_error =
                            out.avoidable_calls.retry_after_error.saturating_add(1);
                    }
                }
                actor.previous = Some(PreviousCall {
                    method: body.method.clone(),
                    kind: body.kind,
                    outcome: body.outcome.clone(),
                });
                if method.starts_with("session.")
                    || method.starts_with("memory.")
                    || method.starts_with("preference.")
                {
                    actor.last_context_head = None;
                }

                let previous = previous_by_client.insert(
                    body.client.clone(),
                    PreviousCall {
                        method: body.method.clone(),
                        kind: body.kind,
                        outcome: body.outcome.clone(),
                    },
                );
                if method == "session.start"
                    && previous
                        .as_ref()
                        .is_some_and(|previous| previous.method.as_deref() == Some("context.get"))
                    && (body.rules_full.unwrap_or(0) > 0 || body.rules_omitted.unwrap_or(0) > 0)
                {
                    out.avoidable_calls.duplicate_context_reads = out
                        .avoidable_calls
                        .duplicate_context_reads
                        .saturating_add(1);
                }
                if let Some(session) = &body.session {
                    let previous = previous_by_session.insert(session, body);
                    if method == "session.close"
                        && let Some(update) = previous
                        && update.method.as_deref() == Some("session.update")
                    {
                        out.avoidable_calls.update_before_close =
                            out.avoidable_calls.update_before_close.saturating_add(1);
                        if update.outcome == "ok"
                            && body.outcome == "ok"
                            && let Some(gap) = body.at_ms.checked_sub(update.at_ms)
                        {
                            gaps.push(gap);
                        }
                    }
                }

                let activity = if let Some(task) = &body.task_id {
                    Some((&mut out.activity_by_task, task))
                } else {
                    body.session
                        .as_ref()
                        .map(|session| (&mut out.activity_by_session, session))
                };
                if let Some((activities, id)) = activity {
                    let activity = activities.entry(id.clone()).or_default();
                    activity.calls = activity.calls.saturating_add(1);
                    activity.response_bytes = activity.response_bytes.saturating_add(bytes);
                }
            }
            if !gaps.is_empty() {
                gaps.sort_unstable();
                out.avoidable_calls.successful_update_close_pairs = gaps.len();
                out.avoidable_calls.update_close_gap_ms_p50 = Some(nearest_rank(&gaps, 50));
            }
            for group in out
                .by_method
                .values_mut()
                .chain(out.by_client.values_mut())
                .chain(out.by_build.values_mut())
            {
                let mut durations = std::mem::take(&mut group.durations);
                durations.sort_unstable();
                group.duration_ms_p50 = nearest_rank(&durations, 50);
                group.duration_ms_p90 = nearest_rank(&durations, 90);
            }
            Ok(out)
        })
    }
    /// What the chain holds for one work session: its own requests by kind
    /// (observed; entries `precept-mcp` tagged with the session), and the
    /// project's gate denials by rule since `since_ms` (enforced; the hook
    /// knows no session, so these are the project's during the session).
    pub fn session_summary(
        &self,
        state: &StateDir,
        project: &str,
        session: &str,
        since_ms: u64,
    ) -> Result<(KeyCounts, KeyCounts), Error> {
        self.with(state, project, |chain| {
            let mut observed = BTreeMap::new();
            let mut enforced = BTreeMap::new();
            for l in &chain.lines {
                if l.body.session.as_deref() == Some(session) {
                    let kind = serde_json::to_value(l.body.kind)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_default();
                    *observed.entry(kind).or_insert(0) += 1;
                }
                if l.body.kind == Kind::Gate
                    && l.body.outcome == "deny"
                    && l.body.at_ms >= since_ms
                    && let Some(rule) = &l.body.rule
                {
                    *enforced.entry(rule.clone()).or_insert(0) += 1;
                }
            }
            Ok((observed, enforced))
        })
    }
    /// Gate denials since `since_ms`, by rule, most frequent first.
    pub fn denials(
        &self,
        state: &StateDir,
        project: &str,
        since_ms: u64,
    ) -> Result<Vec<Denials>, Error> {
        self.with(state, project, |chain| {
            let mut by: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
            for l in &chain.lines {
                if l.body.kind == Kind::Gate
                    && l.body.outcome == "deny"
                    && l.body.at_ms >= since_ms
                    && let Some(rule) = l.body.rule.as_deref()
                {
                    let e = by.entry(rule).or_default();
                    e.0 += 1;
                    e.1 = e.1.max(l.body.at_ms);
                }
            }
            let mut out: Vec<Denials> = by
                .into_iter()
                .map(|(rule, (count, last_ms))| Denials {
                    rule: rule.to_owned(),
                    count,
                    last_ms,
                })
                .collect();
            out.sort_by_key(|d| (std::cmp::Reverse(d.count), std::cmp::Reverse(d.last_ms)));
            Ok(out)
        })
    }
    /// Retained gate-denial evidence for one exact rule key in one project.
    pub fn rule_evidence(
        &self,
        state: &StateDir,
        project: &str,
        key: &str,
    ) -> Result<precept_core::operator::ReviewEvidence, Error> {
        self.with(state, project, |chain| {
            if chain.broken_at.is_some() {
                return Err(Error::UnsafeRuntime);
            }
            let mut count = 0_u64;
            let mut last = None;
            for line in &chain.lines {
                if line.body.kind == Kind::Gate
                    && line.body.outcome == "deny"
                    && line.body.rule.as_deref() == Some(key)
                {
                    count += 1;
                    last = Some(last.map_or(line.body.at_ms, |ms: u64| ms.max(line.body.at_ms)));
                }
            }
            Ok(precept_core::operator::ReviewEvidence {
                gate_denials: count,
                last_gate_denial_ms: last,
            })
        })
    }
    /// Reads the file again and verifies the whole chain.
    pub fn status(&self, state: &StateDir, project: &str) -> Result<Status, Error> {
        let mut chains = self.chains.lock().unwrap_or_else(|e| e.into_inner());
        let chain = load(state, project)?;
        let status = Status {
            ok: chain.broken_at.is_none(),
            entries: chain.lines.len(),
            dropped: chain.dropped,
            broken_at: chain.broken_at,
        };
        chains.insert(project.to_owned(), chain);
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: Kind, session: Option<&str>) -> Entry {
        Entry {
            kind,
            via: Via::Mcp,
            client: Some("claude-code 2.1".into()),
            session: session.map(str::to_owned),
            outcome: "ok".into(),
            duration_ms: 3,
            counts: None,
            at_ms: 1_000,
            rule: None,
            stamp: crate::stamp::Stamp {
                release: "0.4.10".into(),
                head: Some("0123456789abcdef0123456789abcdef01234567".into()),
                worktree: None,
            },
            binding_source: None,
            method: None,
            response_bytes: None,
            task_id: None,
            rules_full: None,
            rules_omitted: None,
            request_bytes: None,
            diagnostics: None,
        }
    }

    #[test]
    fn pre_080_line_keeps_its_hash_when_new_telemetry_is_appended() {
        let temp = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&temp.path().join("state")).unwrap();
        let old = r#"{"seq":1,"at_ms":1,"kind":"context","via":"mcp","client":null,"session":null,"outcome":"ok","duration_ms":1,"counts":null,"prev":"genesis","hash":"04e5da0a9d573bfaa8f742b4d0d7e8a091da3f8ec38ed7b129e9dbe10d8977d5"}"#;
        let text = format!(
            "{}\n{old}\n",
            r#"{"format":1,"base":"genesis","dropped":0}"#
        );
        state
            .write_bounded("evidence-alpha.jsonl", text.as_bytes(), MAX_FILE)
            .unwrap();
        assert!(Evidence::new().status(&state, "alpha").unwrap().ok);

        let mut current = entry(Kind::Session, Some("0123456789abcdef"));
        current.method = Some("session.start".into());
        current.response_bytes = Some(456);
        current.task_id = Some("01234567".into());
        current.rules_full = Some(2);
        current.rules_omitted = Some(1);
        current.request_bytes = Some(123);
        let mut diagnostics = crate::diagnostics::Diagnostics::default();
        diagnostics.context(&serde_json::json!({"preferences":["synthetic"]}), false);
        current.diagnostics = Some(diagnostics);
        Evidence::new().append(&state, "alpha", current).unwrap();

        let fresh = Evidence::new();
        assert!(fresh.status(&state, "alpha").unwrap().ok);
        let (bodies, _) = fresh.list(&state, "alpha", None, 2).unwrap();
        assert_eq!(bodies[1].build, None);
        let build = precept_core::build_identity::Build::current();
        assert_eq!(bodies[0].build.as_ref(), Some(&build));
        let stats = fresh.stats(&state, "alpha", 0).unwrap();
        assert_eq!(stats.by_build["unknown"].calls, 1);
        assert_eq!(stats.by_build[&build.label()].calls, 1);
        assert_eq!(bodies[1].diagnostics, None);
        let totals =
            serde_json::to_value(fresh.stats(&state, "alpha", 0).unwrap().diagnostics).unwrap();
        assert_eq!(totals["contexts"], 1);
        assert_eq!(totals["scoped"], 0);
        assert_eq!(totals["preferences_bytes"], 13);
        assert_eq!(bodies[1].method, None);
        assert_eq!(bodies[1].response_bytes, None);
        assert_eq!(bodies[1].task_id, None);
        assert_eq!(bodies[1].rules_full, None);
        assert_eq!(bodies[1].rules_omitted, None);
        assert_eq!(bodies[1].request_bytes, None);
        assert_eq!(bodies[0].method.as_deref(), Some("session.start"));
        assert_eq!(bodies[0].response_bytes, Some(456));
        assert_eq!(bodies[0].task_id.as_deref(), Some("01234567"));
        assert_eq!(bodies[0].rules_full, Some(2));
        assert_eq!(bodies[0].rules_omitted, Some(1));
        assert_eq!(bodies[0].request_bytes, Some(123));
    }

    #[test]
    fn update_close_gaps_follow_sessions_and_ignore_errors_and_clock_reversal() {
        let temp = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&temp.path().join("state")).unwrap();
        let ev = Evidence::new();
        for (id, method, time, outcome) in [
            ("a", "session.update", 100, "ok"),
            ("b", "session.update", 110, "ok"),
            ("c", "session.update", 120, "ok"),
            ("b", "session.close", 125, "InvalidWorkState"),
            ("c", "session.close", 115, "ok"),
            ("a", "session.close", 400, "ok"),
        ] {
            let mut e = entry(Kind::Session, Some(id));
            e.method = Some(method.into());
            e.outcome = outcome.into();
            e.at_ms = time;
            ev.append(&state, "alpha", e).unwrap();
        }
        let counts = ev.stats(&state, "alpha", 0).unwrap().avoidable_calls;
        assert_eq!(counts.update_before_close, 3);
        assert_eq!(counts.successful_update_close_pairs, 1);
        assert_eq!(counts.update_close_gap_ms_p50, Some(300));
        assert_eq!(
            ev.stats(&state, "alpha", 101)
                .unwrap()
                .avoidable_calls
                .update_close_gap_ms_p50,
            None
        );
    }

    #[test]
    fn stats_count_avoidable_calls_bidirectional_bytes_and_task_links() {
        let temp = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&temp.path().join("state")).unwrap();
        let ev = Evidence::new();
        let call = |method: &str, session: &str, outcome: &str| {
            let kind = if method.starts_with("context.") {
                Kind::Context
            } else if method.starts_with("session.") {
                Kind::Session
            } else if method.starts_with("memory.") {
                Kind::Memory
            } else {
                Kind::Started
            };
            let mut entry = entry(kind, Some(session));
            entry.method = Some(method.into());
            entry.duration_ms = if outcome == "ok" { 5 } else { 42 };
            entry.outcome = outcome.into();
            entry.response_bytes = Some(20);
            entry.request_bytes = Some(10);
            if method == "session.start" {
                entry.rules_full = Some(1);
            }
            ev.append(&state, "alpha", entry).unwrap();
        };
        call("context.get", "a", "ok");
        call("daemon.health", "a", "ok");
        call("context.get", "a", "ok");
        call("memory.remember", "a", "ok");
        call("context.get", "a", "ok");
        call("session.start", "a", "ok");
        call("session.update", "b", "ok");
        call("session.close", "b", "ok");
        call("memory.recall", "c", "NotFound");
        call("memory.recall", "c", "ok");

        let stats = ev.stats(&state, "alpha", 0).unwrap();
        assert_eq!(stats.avoidable_calls.duplicate_context_reads, 2);
        assert_eq!(stats.avoidable_calls.update_before_close, 1);
        assert_eq!(stats.avoidable_calls.retry_after_error, 1);
        assert_eq!(stats.by_method["memory.recall"].duration_ms_p50, 5);
        assert_eq!(stats.memory_reads.unclassified_calls, 1);
        assert_eq!(stats.memory_reads.search_bodies, 0);
        assert_eq!(stats.by_method["memory.recall"].duration_ms_p90, 42);
        assert_eq!(stats.by_client["claude-code 2.1"].duration_ms_p90, 5);
        assert_eq!(stats.response_bytes, 200);
        assert_eq!(stats.request_bytes, 100);
        assert_eq!(stats.events_with_response_bytes, 10);
        assert_eq!(stats.events_with_request_bytes, 10);
        assert_eq!(stats.by_method["context.get"].request_bytes, 30);
        assert_eq!(stats.by_client["claude-code 2.1"].request_bytes, 100);
        assert_eq!(stats.activity_by_session["a"].calls, 6);
        assert!(stats.activity_by_task.is_empty());
    }

    #[test]
    fn unstamped_entries_keep_their_hashes_and_a_stamp_is_covered() {
        let temp = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&temp.path().join("state")).unwrap();
        // A chain written before stamps existed: its hash covers no stamp.
        let old = Body {
            build: None,
            seq: 1,
            at_ms: 1,
            kind: Kind::Context,
            via: Via::Mcp,
            client: None,
            session: None,
            outcome: "ok".into(),
            duration_ms: 1,
            counts: None,
            rule: None,
            stamp: None,
            binding_source: None,
            method: None,
            response_bytes: None,
            task_id: None,
            rules_full: None,
            rules_omitted: None,
            request_bytes: None,
            diagnostics: None,
        };
        let json = serde_json::to_string(&old).unwrap();
        assert!(!json.contains("stamp"), "{json}");
        let line = Line {
            hash: hash(GENESIS, &old),
            prev: GENESIS.into(),
            body: old,
        };
        let text = format!(
            "{}\n{}\n",
            r#"{"format":1,"base":"genesis","dropped":0}"#,
            serde_json::to_string(&line).unwrap()
        );
        state
            .write_bounded("evidence-a.jsonl", text.as_bytes(), MAX_FILE)
            .unwrap();
        let ev = Evidence::new();
        ev.append(&state, "a", entry(Kind::Context, None)).unwrap();
        assert!(Evidence::new().status(&state, "a").unwrap().ok);
        let (bodies, _) = Evidence::new().list(&state, "a", None, 10).unwrap();
        assert_eq!(bodies[0].stamp.as_ref().unwrap().release, "0.4.10");
        assert!(bodies[1].stamp.is_none());
        // Rewriting a stamp after the fact breaks the chain where it stands.
        let path = state.path().join("evidence-a.jsonl");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, text.replacen("0.4.10", "0.4.9", 1)).unwrap();
        assert_eq!(
            Evidence::new().status(&state, "a").unwrap().broken_at,
            Some(2)
        );
    }

    #[test]
    fn rule_evidence_counts_only_matching_retained_denials() {
        let temp = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&temp.path().join("state")).unwrap();
        let ev = Evidence::new();
        for (key, at) in [("fmt", 10), ("other", 20), ("fmt", 30)] {
            let mut e = entry(Kind::Gate, None);
            e.outcome = "deny".into();
            e.rule = Some(key.into());
            e.at_ms = at;
            ev.append(&state, "a", e).unwrap();
        }
        let evidence = ev.rule_evidence(&state, "a", "fmt").unwrap();
        assert_eq!(evidence.gate_denials, 2);
        assert_eq!(evidence.last_gate_denial_ms, Some(30));
        let none = ev.rule_evidence(&state, "a", "missing").unwrap();
        assert_eq!(none.gate_denials, 0);
        assert_eq!(none.last_gate_denial_ms, None);
    }

    #[test]
    fn rule_evidence_refuses_a_broken_chain() {
        let temp = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&temp.path().join("state")).unwrap();
        let mut denial = entry(Kind::Gate, None);
        denial.outcome = "deny".into();
        denial.rule = Some("fmt".into());
        Evidence::new().append(&state, "a", denial).unwrap();
        let path = state.path().join("evidence-a.jsonl");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            &path,
            text.replacen("\"outcome\":\"deny\"", "\"outcome\":\"ok\"", 1),
        )
        .unwrap();
        assert_eq!(
            Evidence::new().rule_evidence(&state, "a", "fmt"),
            Err(Error::UnsafeRuntime)
        );
    }

    #[test]
    fn denials_count_by_rule_and_an_old_line_keeps_its_hash() {
        let temp = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&temp.path().join("state")).unwrap();
        let ev = Evidence::new();
        for (rule, at) in [
            ("no-force-push", 10),
            ("no-force-push", 20),
            ("env-file", 30),
        ] {
            let mut e = entry(Kind::Gate, None);
            e.outcome = "deny".into();
            e.rule = Some(rule.into());
            e.at_ms = at;
            ev.append(&state, "a", e).unwrap();
        }
        ev.append(&state, "a", entry(Kind::Gate, None)).unwrap();
        let d = ev.denials(&state, "a", 15).unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(
            (d[0].rule.as_str(), d[0].count, d[0].last_ms),
            ("env-file", 1, 30)
        );
        assert_eq!(ev.denials(&state, "a", 0).unwrap()[0].count, 2);
        // A line without a rule serialises as before the field existed.
        let body = serde_json::to_value(&ev.list(&state, "a", None, 1).unwrap().0[0]).unwrap();
        assert!(body.get("rule").is_none());
        assert!(ev.status(&state, "a").unwrap().ok);
    }

    #[test]
    fn appends_survive_a_reload_and_any_edit_shows() {
        let dir = precept_test_support::tempdir().unwrap();
        let st = StateDir::open(&dir.path().join("state")).unwrap();
        let ev = Evidence::new();
        for _ in 0..3 {
            ev.append(&st, "alpha", entry(Kind::Context, Some("ab12")))
                .unwrap();
        }
        ev.append(&st, "alpha", entry(Kind::Session, None)).unwrap();
        let fresh = Evidence::new();
        let s = fresh.status(&st, "alpha").unwrap();
        assert_eq!(
            s,
            Status {
                ok: true,
                entries: 4,
                dropped: 0,
                broken_at: None
            }
        );
        let (list, more) = fresh.list(&st, "alpha", None, 2).unwrap();
        assert_eq!(list.iter().map(|b| b.seq).collect::<Vec<_>>(), [4, 3]);
        assert!(more);
        assert_eq!(list[1].session.as_deref(), Some("ab12"));
        // Editing an entry in the middle breaks the chain there.
        let path = st.path().join("evidence-alpha.jsonl");
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(
            &path,
            text.replacen("\"outcome\":\"ok\"", "\"outcome\":\"NotFound\"", 2),
        )
        .unwrap();
        assert_eq!(fresh.status(&st, "alpha").unwrap().broken_at, Some(1));
        // Dropping a line breaks it too.
        let lines: Vec<&str> = text.lines().collect();
        let dropped = [lines[0], lines[1], lines[3], lines[4]].join("\n") + "\n";
        std::fs::write(&path, dropped).unwrap();
        assert_eq!(fresh.status(&st, "alpha").unwrap().broken_at, Some(3));
    }

    #[test]
    fn byte_compaction_and_failed_writes_keep_exact_durable_history() {
        let dir = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&dir.path().join("state")).unwrap();
        let ev = Evidence::new();
        let path = state.path().join(file_name("a"));
        for _ in 0..10 {
            let mut e = entry(Kind::Context, None);
            e.client = Some("x".repeat(240_000));
            ev.append(&state, "a", e).unwrap();
            assert!(path.metadata().unwrap().len() <= MAX_FILE);
        }
        let before = std::fs::read(&path).unwrap();
        let status = Evidence::new().status(&state, "a").unwrap();
        assert!(status.ok && status.dropped > 0);
        assert_eq!(status.entries as u64 + status.dropped, 10);
        let mut huge = entry(Kind::Context, None);
        huge.client = Some("x".repeat(MAX_FILE as usize));
        assert_eq!(ev.append(&state, "a", huge), Err(Error::TooLarge));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        ev.append(&state, "a", entry(Kind::Context, None)).unwrap();
        let fresh = Evidence::new();
        assert!(fresh.status(&state, "a").unwrap().ok);
        assert_eq!(fresh.list(&state, "a", None, 1).unwrap().0[0].seq, 11);
    }

    #[test]
    fn damaged_changed_and_unknown_files_are_never_overwritten() {
        let dir = precept_test_support::tempdir().unwrap();
        let state = StateDir::open(&dir.path().join("state")).unwrap();
        let path = state.path().join(file_name("a"));
        let ev = Evidence::new();
        let append = |ev: &Evidence| ev.append(&state, "a", entry(Kind::Context, None));
        append(&ev).unwrap();
        let valid = std::fs::read_to_string(&path).unwrap();
        assert!(valid.starts_with(r#"{"format":2,"#));
        for bad in [
            valid.replace("\"format\":2", "\"format\":99"),
            valid.replace("\"ok\"", "\"no\""),
            valid.trim_end().to_owned(),
            format!("{valid}{{"),
            valid.replace("\"seq\":1", "\"unknown\":1,\"seq\":1"),
        ] {
            std::fs::write(&path, &bad).unwrap();
            assert!(append(&ev).is_err());
            assert!(append(&Evidence::new()).is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), bad);
        }
        std::fs::write(&path, valid).unwrap();
        append(&ev).unwrap();
        assert_eq!(Evidence::new().status(&state, "a").unwrap().entries, 2);
    }

    #[test]
    fn compaction_keeps_the_chain_verifiable_from_its_base() {
        let dir = precept_test_support::tempdir().unwrap();
        let st = StateDir::open(&dir.path().join("state")).unwrap();
        let ev = Evidence::new();
        for _ in 0..=MAX_ENTRIES {
            ev.append(&st, "alpha", entry(Kind::Context, None)).unwrap();
        }
        let s = Evidence::new().status(&st, "alpha").unwrap();
        assert!(s.ok);
        assert_eq!(s.entries, KEEP);
        assert_eq!(s.dropped, (MAX_ENTRIES + 1 - KEEP) as u64);
    }
}
