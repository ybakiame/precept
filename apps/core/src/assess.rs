//! Assess (`assess.get`): one project's achieved levels by commit, the
//! evidence chain's integrity and what remains unknown. Parsed and bounded
//! here; every text is sanitized for display. Levels stay separate: nothing
//! here adds them up into one verdict.
use crate::presentation::sanitize;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Coverage {
    /// MCP connections started in the retained evidence.
    pub connections: u64,
    /// Work sessions kept for the project.
    pub sessions: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct RuleCheck {
    pub rule: String,
    pub status: String,
    pub passed: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Verified {
    pub at_ms: u64,
    pub rules: u64,
    pub passing: u64,
    #[serde(default)]
    pub checks: Vec<RuleCheck>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct SessionRef {
    pub id: String,
    pub goal: String,
    pub status: String,
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub claims: u64,
    #[serde(default)]
    pub takeovers: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Revision {
    /// A full commit id, or `unknown` for records without one.
    pub head: String,
    #[serde(default)]
    pub current: bool,
    #[serde(default)]
    pub releases: Vec<String>,
    pub first_ms: u64,
    pub last_ms: u64,
    #[serde(default)]
    pub reported: BTreeMap<String, u64>,
    #[serde(default)]
    pub observed: BTreeMap<String, u64>,
    #[serde(default)]
    pub gate_allowed: u64,
    #[serde(default)]
    pub enforced: BTreeMap<String, u64>,
    #[serde(default)]
    pub verified: Option<Verified>,
    #[serde(default)]
    pub sessions: Vec<SessionRef>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct NotRun {
    pub session: String,
    pub claim: String,
    pub check: String,
    pub status: String,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Unknown {
    #[serde(default)]
    pub done_without_claims: u64,
    #[serde(default)]
    pub not_run: Vec<NotRun>,
    #[serde(default)]
    pub historical_claims: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Assess {
    #[serde(default)]
    pub head: Option<String>,
    pub chain: crate::activity::Chain,
    #[serde(default)]
    pub coverage: Coverage,
    #[serde(default)]
    pub revisions: Vec<Revision>,
    #[serde(default)]
    pub unknown: Unknown,
}

/// The most revisions shown; older ones are counted, not listed.
pub const MAX_REVISIONS: usize = 30;

fn hex_or_unknown(head: &str) -> bool {
    head == "unknown"
        || (matches!(head.len(), 40 | 64)
            && head
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
}

impl Assess {
    /// Parses and bounds a daemon reply.
    pub fn parse(v: serde_json::Value) -> Result<Self, &'static str> {
        let mut a: Self = serde_json::from_value(v).map_err(|_| "Unavailable")?;
        if a.revisions.len() > 2000 || a.unknown.not_run.len() > 1000 {
            return Err("Unavailable");
        }
        if a.head.as_deref().is_some_and(|h| !hex_or_unknown(h)) {
            return Err("Unavailable");
        }
        a.revisions.truncate(MAX_REVISIONS);
        for r in &mut a.revisions {
            if !hex_or_unknown(&r.head) || r.sessions.len() > 64 || r.releases.len() > 32 {
                return Err("Unavailable");
            }
            r.releases = r.releases.iter().map(|x| sanitize(x, 24)).collect();
            r.reported = bounded(&r.reported, 16)?;
            r.observed = bounded(&r.observed, 16)?;
            r.enforced = bounded(&r.enforced, 256)?;
            if let Some(v) = &mut r.verified {
                if v.checks.len() > 256 {
                    return Err("Unavailable");
                }
                for c in &mut v.checks {
                    c.rule = sanitize(&c.rule, 120);
                    c.status = sanitize(&c.status, 16);
                }
            }
            for s in &mut r.sessions {
                s.id = sanitize(&s.id, 32);
                s.goal = sanitize(&s.goal, 500);
                s.status = sanitize(&s.status, 16);
                s.agent = s.agent.as_deref().map(|x| sanitize(x, 64));
            }
        }
        for n in &mut a.unknown.not_run {
            n.session = sanitize(&n.session, 32);
            n.claim = sanitize(&n.claim, 24);
            n.check = sanitize(&n.check, 120);
            n.status = sanitize(&n.status, 16);
            n.reason = n.reason.as_deref().map(|x| sanitize(x, 200));
        }
        Ok(a)
    }
}

fn bounded(map: &BTreeMap<String, u64>, max: usize) -> Result<BTreeMap<String, u64>, &'static str> {
    if map.len() > max {
        return Err("Unavailable");
    }
    Ok(map.iter().map(|(k, v)| (sanitize(k, 120), *v)).collect())
}

/// A commit id for display: its first seven characters, or `unknown`.
pub fn short(head: &str) -> String {
    head.chars().take(7).collect()
}

/// The Assess page's state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssessPage {
    pub project: Option<String>,
    pub data: Option<Assess>,
    pub busy: bool,
    pub error: Option<String>,
    /// Cache key `(epoch, project)` for `data`.
    pub loaded_key: Option<(u64, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_reply_parses_bounded_and_sanitized() {
        let head = "0123456789abcdef0123456789abcdef01234567";
        let reply = json!({"project":"alpha","head":head,
            "chain":{"ok":true,"entries":3,"dropped":0,"broken_at":null},
            "coverage":{"connections":4,"sessions":2},
            "revisions":[{"head":head,"current":true,"releases":["0.4.10"],"first_ms":1,"last_ms":2,
                "reported":{"PASS":2},"observed":{"context":3},"gate_allowed":1,
                "enforced":{"no-force-push":1},
                "verified":{"at_ms":2,"rules":2,"passing":1,"checks":[{"rule":"docs\u{7}","status":"failing","passed":0,"total":1}]},
                "sessions":[{"id":"ab","goal":"Ship\u{202e}","status":"handover","agent":null,"claims":2,"takeovers":0}]},
                {"head":"unknown","first_ms":0,"last_ms":0}],
            "unknown":{"done_without_claims":1,"historical_claims":0,
                "not_run":[{"session":"ab","claim":"w","check":"windows","status":"NOT_RUN","reason":"no host"}]}});
        let a = Assess::parse(reply.clone()).unwrap();
        assert_eq!(a.coverage.connections, 4);
        assert_eq!(
            a.revisions[0].verified.as_ref().unwrap().checks[0].rule,
            "docs"
        );
        assert_eq!(a.revisions[0].sessions[0].goal, "Ship");
        assert_eq!(a.unknown.not_run[0].reason.as_deref(), Some("no host"));
        assert_eq!(short(&a.revisions[0].head), "0123456");
        let mut bad = reply;
        bad["revisions"][0]["head"] = json!("../../etc");
        assert!(Assess::parse(bad).is_err());
    }
}
