//! Explicit Operator lookup over retained decisions. No index or cursor is stored.
use super::model::{Decision, Session, present};
use crate::{Error, Service, Value, decode, json, stamp::Stamp};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cmp::Reverse;

const PAGE: usize = 5;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lookup {
    project: String,
    #[serde(default, deserialize_with = "present")]
    query: Option<String>,
    #[serde(default)]
    all_revisions: bool,
    #[serde(default, deserialize_with = "present")]
    cursor: Option<String>,
}

fn relation(decision: &Decision, head: Option<&str>) -> &'static str {
    match (decision.on.head.as_deref(), head) {
        (Some(a), Some(b)) if a == b => "same",
        (Some(_), Some(_)) => "different",
        _ => "unknown",
    }
}

pub(super) fn lookup(service: &Service, params: Value) -> precept_ipc::Result<Value> {
    let lookup: Lookup = decode(params)?;
    if lookup.query.as_ref().is_some_and(|q| {
        q.trim().is_empty() || q.chars().count() > 120 || q.chars().any(char::is_control)
    }) {
        return Err(Error::InvalidRequest);
    }
    if !precept_ipc::valid_project(&lookup.project) || !service.profiles.listed(&lookup.project) {
        return Err(Error::NotFound);
    }
    let head = Stamp::now(&service.profiles, &lookup.project).head;
    let sessions = service
        .sessions
        .list(service.profiles.state_dir(), &lookup.project)?;
    page(&lookup, head.as_deref(), &sessions)
}

fn page(lookup: &Lookup, head: Option<&str>, sessions: &[Session]) -> precept_ipc::Result<Value> {
    let query = lookup
        .query
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let mut hits = Vec::new();
    let mut excluded = 0usize;
    for session in sessions {
        if session.status != "closed" || session.abandoned.is_some() {
            continue;
        }
        let by_goal = query.is_empty() || session.goal.to_lowercase().contains(&query);
        for decision in &session.decisions {
            if decision.carried || !decision.is_active() {
                continue;
            }
            if !by_goal
                && !decision.text.to_lowercase().contains(&query)
                && !decision
                    .reason
                    .as_ref()
                    .is_some_and(|r| r.to_lowercase().contains(&query))
            {
                continue;
            }
            if !lookup.all_revisions && relation(decision, head) != "same" {
                excluded += 1;
                continue;
            }
            hits.push((session, decision));
        }
    }
    hits.sort_unstable_by_key(|(s, d)| (Reverse(d.at_ms), &s.id, &d.id));

    // A continuation describes one ordered result set. Never resume a shifted page.
    let mut hash = Sha256::new();
    hash.update(json!([lookup.project, head, query, lookup.all_revisions, excluded]).to_string());
    for (s, d) in &hits {
        hash.update(json!([s.id, s.rev, d.id, d.at_ms]).to_string());
    }
    let digest = format!("{:x}", hash.finalize());
    let start = match &lookup.cursor {
        None => 0,
        Some(token) => {
            let (index, snapshot) = token.split_once('-').ok_or(Error::InvalidRequest)?;
            let offset = index.parse::<usize>().map_err(|_| Error::InvalidRequest)?;
            if offset == 0
                || !offset.is_multiple_of(PAGE)
                || index != offset.to_string()
                || snapshot.len() != 64
                || !snapshot.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(Error::InvalidRequest);
            }
            if digest != snapshot || offset >= hits.len() {
                return Err(Error::Conflict);
            }
            offset
        }
    };
    let end = (start + PAGE).min(hits.len());
    let entries: Vec<_> = hits[start..end]
        .iter()
        .map(|(s, d)| {
            json!({
                "task_id":s.task_id, "session_id":s.id, "rev":s.rev, "goal":s.goal,
                "decision_id":d.id, "text":d.text, "reason":d.reason, "at_ms":d.at_ms,
                "head":d.on.head, "revision_relation":relation(d,head)
            })
        })
        .collect();
    Ok(json!({
        "version":1, "project":lookup.project, "level":"reported", "current_head":head,
        "total":hits.len(), "excluded_revisions":excluded, "decisions":entries,
        "next_cursor":(end<hits.len()).then(||format!("{end}-{digest}"))
    }))
}
