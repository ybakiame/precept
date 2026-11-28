//! Assess: who reported, observed, verified and enforced what, on which
//! commit, and what remains unknown, for one project. Aggregated here from
//! the evidence chain and the work sessions so the operator's view needs no
//! full evidence transfer. Read-only; levels are never merged or raised.
use crate::evidence::MAX_ENTRIES;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// The bucket of records made before stamps existed, or whose commit could
/// not be read.
const UNKNOWN_HEAD: &str = "unknown";

#[derive(Default)]
struct Revision {
    releases: std::collections::BTreeSet<String>,
    first_ms: u64,
    last_ms: u64,
    observed: BTreeMap<String, u64>,
    gate_allowed: u64,
    enforced: BTreeMap<String, u64>,
    reported: BTreeMap<String, u64>,
    sessions: Vec<Value>,
    verified: Option<Value>,
}

impl Revision {
    fn seen(&mut self, at_ms: u64, release: Option<&str>) {
        if self.first_ms == 0 || at_ms < self.first_ms {
            self.first_ms = at_ms;
        }
        self.last_ms = self.last_ms.max(at_ms);
        if let Some(release) = release.filter(|r| !r.is_empty()) {
            self.releases.insert(release.to_owned());
        }
    }
}

pub fn build(service: &crate::Service, project: &str) -> precept_ipc::Result<Value> {
    let state = service.profiles.state_dir();
    let chain = service.evidence.status(state, project)?;
    let (entries, _) = service.evidence.list(state, project, None, MAX_ENTRIES)?;
    let sessions = service.sessions.list(state, project)?;
    let head_now = crate::stamp::Stamp::now(&service.profiles, project).head;
    let mut by_head: BTreeMap<String, Revision> = BTreeMap::new();
    let head_of = |s: Option<&crate::stamp::Stamp>| {
        s.and_then(|s| s.head.clone())
            .unwrap_or_else(|| UNKNOWN_HEAD.to_owned())
    };
    let mut started = 0u64;
    for e in &entries {
        let rev = by_head.entry(head_of(e.stamp.as_ref())).or_default();
        rev.seen(e.at_ms, e.stamp.as_ref().map(|s| s.release.as_str()));
        let kind = serde_json::to_value(e.kind)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        if kind == "started" {
            started += 1;
        }
        match (kind.as_str(), e.outcome.as_str()) {
            ("gate", "deny") => {
                let rule = e.rule.clone().unwrap_or_else(|| "?".into());
                *rev.enforced.entry(rule).or_insert(0) += 1;
            }
            ("gate", "allow") => rev.gate_allowed += 1,
            _ => *rev.observed.entry(kind).or_insert(0) += 1,
        }
    }
    // Claims and what was attached at close, each on its own commit.
    let mut not_run = Vec::new();
    let mut done_without_claims = 0u64;
    let reverified: std::collections::BTreeSet<String> = sessions
        .iter()
        .flat_map(|s| s.claims.iter().filter_map(|c| c.reverifies.clone()))
        .collect();
    let mut historical = 0u64;
    for s in &sessions {
        let summary = json!({"id": s.id, "goal": s.goal, "status": s.status, "agent": s.agent,
            "claims": s.claims.len(), "takeovers": s.takeovers.len()});
        let mut heads_of_session = std::collections::BTreeSet::new();
        for c in &s.claims {
            let head = head_of(Some(&c.on));
            let rev = by_head.entry(head.clone()).or_default();
            rev.seen(c.at_ms, Some(&c.on.release));
            let status = serde_json::to_value(c.status)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            *rev.reported.entry(status.clone()).or_insert(0) += 1;
            heads_of_session.insert(head);
            if status == "NOT_RUN" || status == "SKIPPED" {
                not_run.push(json!({"session": s.id, "claim": c.id, "check": c.check,
                    "status": status, "reason": c.reason}));
            }
            if c.on.head.is_some()
                && c.on.head != head_now
                && !reverified.contains(&format!("{}/{}", s.id, c.id))
            {
                historical += 1;
            }
        }
        if let Some(a) = &s.attached {
            let head = head_of(Some(&a.on));
            let rev = by_head.entry(head.clone()).or_default();
            rev.seen(a.at_ms, Some(&a.on.release));
            let passing = a.verified.iter().filter(|r| r.status == "verified").count();
            let newer = rev
                .verified
                .as_ref()
                .is_none_or(|v| v["at_ms"].as_u64().unwrap_or(0) < a.at_ms);
            if newer {
                rev.verified = Some(json!({"at_ms": a.at_ms, "rules": a.verified.len(),
                    "passing": passing, "checks": a.verified}));
            }
            heads_of_session.insert(head);
        }
        let claimed: std::collections::BTreeSet<&str> =
            s.claims.iter().filter_map(|c| c.item.as_deref()).collect();
        done_without_claims += s
            .items
            .iter()
            .filter(|i| i.state.as_str() == "done" && !claimed.contains(i.id.as_str()))
            .count() as u64;
        if heads_of_session.is_empty() {
            heads_of_session.insert(head_of(s.started_on.as_ref()));
        }
        for head in heads_of_session {
            by_head
                .entry(head)
                .or_default()
                .sessions
                .push(summary.clone());
        }
    }
    let mut revisions: Vec<(String, Revision)> = by_head.into_iter().collect();
    revisions.sort_by_key(|(_, r)| std::cmp::Reverse(r.last_ms));
    let revisions: Vec<Value> = revisions
        .into_iter()
        .map(|(head, r)| {
            let mut v = Map::new();
            v.insert("head".into(), json!(head));
            v.insert(
                "current".into(),
                json!(head_now.as_deref() == Some(head.as_str())),
            );
            v.insert("releases".into(), json!(r.releases));
            v.insert("first_ms".into(), json!(r.first_ms));
            v.insert("last_ms".into(), json!(r.last_ms));
            v.insert("reported".into(), json!(r.reported));
            v.insert("observed".into(), json!(r.observed));
            v.insert("gate_allowed".into(), json!(r.gate_allowed));
            v.insert("enforced".into(), json!(r.enforced));
            v.insert("verified".into(), r.verified.unwrap_or(Value::Null));
            v.insert("sessions".into(), json!(r.sessions));
            Value::Object(v)
        })
        .collect();
    Ok(json!({
        "project": project,
        "head": head_now,
        "chain": chain,
        "coverage": {"connections": started, "sessions": sessions.len()},
        "revisions": revisions,
        "unknown": {
            "done_without_claims": done_without_claims,
            "not_run": not_run,
            "historical_claims": historical,
        },
    }))
}
