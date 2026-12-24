//! Work sessions as the daemon reports them (`sessions.list`): agents' own
//! structured coordination notes. Parsed and bounded here; the Sessions page
//! shows the items and the operator can delete a session.
use crate::presentation::sanitize;
pub mod history;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WorkItemKind {
    Milestone,
    Task,
}

impl WorkItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Milestone => "milestone",
            Self::Task => "task",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WorkItemState {
    Todo,
    Doing,
    Blocked,
    Deferred,
    Done,
}

impl WorkItemState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Doing => "doing",
            Self::Blocked => "blocked",
            Self::Deferred => "deferred",
            Self::Done => "done",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct WorkItem {
    pub id: String,
    pub text: String,
    pub kind: WorkItemKind,
    pub state: WorkItemState,
    #[serde(default)]
    pub depends_on: Vec<String>,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub blocked_reason: Option<String>,
    /// The release and commit of its last state change.
    #[serde(default)]
    pub changed_on: Option<crate::presentation::Stamp>,
    /// `<session id>/<item id>` of another session's item this carries on.
    #[serde(default)]
    pub continues: Option<String>,
    /// Items of other sessions that carry this one on.
    #[serde(default)]
    pub continued_in: Vec<Continued>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Continued {
    pub session: String,
    pub item: String,
    pub state: WorkItemState,
}

/// A decision the developer made, as the agent reported it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Decision {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub by: Option<String>,
    pub at_ms: u64,
    pub on: crate::presentation::Stamp,
}

/// A list a reply may also send as `null` (daemons up to 0.4.11 did for
/// claims): read as empty.
fn list<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Option::<Vec<T>>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct WorkSession {
    pub id: String,
    #[serde(default)]
    pub rev: u64,
    pub agent: Option<String>,
    pub conversation: Option<String>,
    pub status: String,
    pub started_ms: u64,
    pub updated_ms: u64,
    pub closed_ms: Option<u64>,
    pub goal: String,
    pub items: Vec<WorkItem>,
    pub summary: Option<String>,
    #[serde(default)]
    pub started_on: Option<crate::presentation::Stamp>,
    #[serde(default)]
    pub closed_on: Option<crate::presentation::Stamp>,
    /// What the work must not do or must keep (descriptive).
    #[serde(default)]
    pub constraints: Vec<String>,
    /// Agents' own accounts of checks: always level `reported`.
    #[serde(default, deserialize_with = "list")]
    pub claims: Vec<Claim>,
    /// Developer decisions as agents reported them.
    #[serde(default, deserialize_with = "list")]
    pub decisions: Vec<Decision>,
    #[serde(default)]
    pub takeovers: Vec<Takeover>,
    /// What the daemon recorded itself at close or handover.
    #[serde(default)]
    pub attached: Option<Attached>,
    /// The newer session that continued this one, if any.
    #[serde(default)]
    pub continued_by: Option<String>,
    /// The operator's abandonment record, after they closed a stale session.
    #[serde(default)]
    pub abandoned: Option<Abandoned>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Abandoned {
    pub by: String,
    pub at_ms: u64,
    pub on: crate::presentation::Stamp,
    pub reason: String,
}

impl WorkSession {
    /// Closed, or handed over into a newer session that carries its work:
    /// nothing waits for pickup here.
    pub fn finished(&self) -> bool {
        self.status == "closed" || self.status == CONTINUED
    }

    pub fn is_stale_at(&self, now_ms: u64) -> bool {
        self.status == "open"
            && self.continued_by.is_none()
            && now_ms.saturating_sub(self.updated_ms) > STALE_MS
    }
}

/// The status a handed-over session shows once a newer session continued it.
pub const CONTINUED: &str = "continued";

/// Keep reports distinct from independent rule checks. Order only the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Review {
    Failed,
    NotRun,
    Skipped,
    Historical,
    Unknown,
    Current,
}

impl Claim {
    pub fn review(&self) -> Review {
        match self.status.as_str() {
            "FAIL" => Review::Failed,
            "NOT_RUN" => Review::NotRun,
            "SKIPPED" => Review::Skipped,
            "PASS" => match self.currency.as_deref() {
                Some("current") => Review::Current,
                Some("moved" | "worktree_changed") => Review::Historical,
                _ => Review::Unknown,
            },
            _ => Review::Unknown,
        }
    }
}

/// One reported check, with its currency against the checkout now.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Claim {
    pub id: String,
    pub check: String,
    /// PASS, FAIL, SKIPPED or NOT_RUN.
    pub status: String,
    #[serde(default)]
    pub reason: Option<String>,
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub reverifies: Option<String>,
    /// The commit the agent says the check ran on.
    #[serde(default)]
    pub ran_on: Option<String>,
    #[serde(default)]
    pub by: Option<String>,
    pub at_ms: u64,
    pub on: crate::presentation::Stamp,
    /// `current`, `moved`, `worktree_changed` or `unknown`.
    #[serde(default)]
    pub currency: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Takeover {
    #[serde(default)]
    pub by: Option<String>,
    pub at_ms: u64,
    pub on: crate::presentation::Stamp,
    pub from: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Attached {
    pub at_ms: u64,
    pub on: crate::presentation::Stamp,
    #[serde(default)]
    pub observed: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    pub enforced: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    pub verified: Vec<RuleCheck>,
    /// Reads that failed at close: those levels are unknown.
    #[serde(default)]
    pub unread: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct RuleCheck {
    pub rule: String,
    pub status: String,
    pub passed: u64,
    pub total: u64,
}

#[derive(Deserialize)]
struct Reply {
    sessions: Vec<WorkSession>,
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 24
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Parses and bounds a daemon reply; every text is sanitized for display.
/// Limits are owned by the daemon's configurable `SessionCaps`, so Desktop reads
/// whatever list and per-session counts the daemon serves without mirrored caps.
pub fn parse(v: serde_json::Value) -> Result<Vec<WorkSession>, &'static str> {
    let raw = serde_json::from_value::<Reply>(v).map_err(|_| "Unavailable")?;
    let mut list = raw.sessions;
    for session in &mut list {
        session.id = sanitize(&session.id, 32);
        session.agent = session.agent.as_deref().map(|a| sanitize(a, 64));
        session.conversation = session
            .conversation
            .as_deref()
            .map(|c| sanitize(c, 128))
            .map(|c| c.trim().to_owned())
            .filter(|c| !c.is_empty());
        session.goal = sanitize(&session.goal, 500);
        session.continued_by = session.continued_by.as_deref().map(|id| sanitize(id, 32));
        // Continued work lives in the newer session; this one waits for no one.
        if session.status == "handover" && session.continued_by.is_some() {
            session.status = CONTINUED.to_owned();
        }
        for item in &mut session.items {
            if !valid_id(&item.id) {
                return Err("Unavailable");
            }
            item.text = sanitize(&item.text, 200);
            if item.depends_on.iter().any(|id| !valid_id(id)) {
                return Err("Unavailable");
            }
            item.owner = item.owner.as_deref().map(|owner| sanitize(owner, 64));
            item.blocked_reason = item
                .blocked_reason
                .as_deref()
                .map(|reason| sanitize(reason, 200));
            item.continues = item.continues.as_deref().map(|t| sanitize(t, 64));
            for c in &mut item.continued_in {
                c.session = sanitize(&c.session, 32);
                c.item = sanitize(&c.item, 24);
            }
        }
        session.summary = session.summary.as_deref().map(|t| sanitize(t, 1000));
        for c in &mut session.constraints {
            *c = sanitize(c, 200);
        }
        for claim in &mut session.claims {
            if !matches!(
                claim.status.as_str(),
                "PASS" | "FAIL" | "SKIPPED" | "NOT_RUN"
            ) {
                return Err("Unavailable");
            }
            claim.id = sanitize(&claim.id, 24);
            claim.check = sanitize(&claim.check, 120);
            claim.reason = claim.reason.as_deref().map(|r| sanitize(r, 200));
            claim.scope = claim.scope.as_deref().map(|r| sanitize(r, 120));
            claim.item = claim.item.as_deref().map(|r| sanitize(r, 24));
            claim.by = claim.by.as_deref().map(|r| sanitize(r, 64));
            claim.reverifies = claim.reverifies.as_deref().map(|r| sanitize(r, 64));
            claim.ran_on = claim.ran_on.as_deref().map(|r| sanitize(r, 64));
        }
        for d in &mut session.decisions {
            d.id = sanitize(&d.id, 24);
            d.text = sanitize(&d.text, 200);
            d.reason = d.reason.as_deref().map(|r| sanitize(r, 200));
            d.item = d.item.as_deref().map(|r| sanitize(r, 24));
            d.by = d.by.as_deref().map(|r| sanitize(r, 64));
            for f in &mut d.files {
                *f = sanitize(f, 200);
            }
        }
        for t in &mut session.takeovers {
            t.by = t.by.as_deref().map(|b| sanitize(b, 64));
        }
        if let Some(abandoned) = &mut session.abandoned {
            abandoned.by = sanitize(&abandoned.by, 64);
            abandoned.reason = sanitize(&abandoned.reason, 500);
        }
        if let Some(a) = &mut session.attached {
            if a.verified.len() > 256 || a.observed.len() > 16 || a.enforced.len() > 256 {
                return Err("Unavailable");
            }
            for r in &mut a.verified {
                r.rule = sanitize(&r.rule, 120);
            }
            if a.unread.len() > 4 {
                return Err("Unavailable");
            }
            for r in &mut a.unread {
                *r = sanitize(r, 32);
            }
        }
    }
    Ok(list)
}

/// The Sessions page's state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionsPage {
    pub history: history::History,
    /// The project the loaded list belongs to.
    pub project: Option<String>,
    pub list: Option<Vec<WorkSession>>,
    pub busy: bool,
    pub error: Option<String>,
    /// The session whose detail is open.
    pub open: Option<String>,
    /// The session armed for deletion (confirmation shown).
    pub delete: Option<String>,
    /// The stale session and revision being closed as abandoned, with its reason.
    pub abandon: Option<AbandonDraft>,
    /// Whether closed sessions are shown in the Sessions list (hidden by default).
    pub show_closed: bool,
    /// Cache key `(epoch, project)` for `list`.
    pub loaded_key: Option<(u64, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbandonDraft {
    pub id: String,
    pub expected_rev: u64,
    pub reason: String,
}

/// How long an open session may go without an update before it reads as
/// stale: an agent that still works on it updates it far more often.
pub const STALE_MS: u64 = 24 * 60 * 60 * 1000;

/// A process problem a session shows, from its list alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Concern {
    /// Open, and not updated for this many whole days.
    Stale(u64),
    /// Another unfinished session has the same goal.
    SameGoal,
}

/// Each session's concerns, by id: open sessions nobody updated for a day,
/// and unfinished sessions (open or waiting for pickup) sharing a goal.
pub fn concerns(
    list: &[WorkSession],
    now_ms: u64,
) -> std::collections::BTreeMap<String, Vec<Concern>> {
    let unfinished = |s: &WorkSession| matches!(s.status.as_str(), "open" | "handover");
    let goal = |s: &WorkSession| s.goal.trim().to_lowercase();
    let mut out = std::collections::BTreeMap::new();
    for s in list {
        let mut found = Vec::new();
        let idle = now_ms.saturating_sub(s.updated_ms);
        if s.is_stale_at(now_ms) {
            found.push(Concern::Stale(idle / STALE_MS));
        }
        if unfinished(s)
            && list
                .iter()
                .any(|o| o.id != s.id && unfinished(o) && goal(o) == goal(s))
        {
            found.push(Concern::SameGoal);
        }
        if !found.is_empty() {
            out.insert(s.id.clone(), found);
        }
    }
    out
}

/// Non-empty trimmed conversation id of `session`, if any.
fn conversation_id(session: &WorkSession) -> Option<&str> {
    session
        .conversation
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
}

/// Other sessions in `list` that share `session`'s non-empty `conversation`,
/// ordered newest first (`started_ms` descending).
pub fn same_conversation<'a>(
    list: &'a [WorkSession],
    session: &WorkSession,
) -> Vec<&'a WorkSession> {
    let Some(conv) = conversation_id(session) else {
        return Vec::new();
    };
    let mut others: Vec<&WorkSession> = list
        .iter()
        .filter(|other| other.id != session.id && conversation_id(other) == Some(conv))
        .collect();
    others.sort_by(|a, b| {
        b.started_ms
            .cmp(&a.started_ms)
            .then_with(|| b.updated_ms.cmp(&a.updated_ms))
            .then_with(|| b.id.cmp(&a.id))
    });
    others
}

/// `Some((position, total))` (1-based chronological order by `started_ms`) when
/// `session` has a non-empty `conversation` shared with at least one other
/// session in `list`; `None` otherwise.
pub fn conversation_position(
    list: &[WorkSession],
    session: &WorkSession,
) -> Option<(usize, usize)> {
    let conv = conversation_id(session)?;
    let mut group: Vec<&WorkSession> = list
        .iter()
        .filter(|other| conversation_id(other) == Some(conv))
        .collect();
    if group.len() <= 1 {
        return None;
    }
    group.sort_by(|a, b| {
        a.started_ms
            .cmp(&b.started_ms)
            .then_with(|| a.updated_ms.cmp(&b.updated_ms))
            .then_with(|| a.id.cmp(&b.id))
    });
    let index = group.iter().position(|other| other.id == session.id)?;
    Some((index + 1, group.len()))
}

impl SessionsPage {
    pub fn opened(&self) -> Option<&WorkSession> {
        let id = self.open.as_deref()?;
        self.list.as_ref()?.iter().find(|s| s.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_bounds_and_sanitizes_structured_items() {
        let reply = json!({"sessions":[{"id":"ab","agent":"claude\u{7}","conversation":null,"status":"open",
            "started_ms":1,"updated_ms":2,"closed_ms":null,"goal":"Add import","items":[
                {"id":"t1","text":"tests\u{7}","kind":"task","state":"doing","owner":"agent\u{7}"},
                {"id":"d1","text":"docs","kind":"milestone","state":"todo","depends_on":["t1"]}
            ],"summary":null}]});
        let list = parse(reply).unwrap();
        assert_eq!(list[0].agent.as_deref(), Some("claude"));
        assert_eq!(list[0].items[0].text, "tests");
        assert_eq!(list[0].items[0].owner.as_deref(), Some("agent"));
        assert_eq!(list[0].items[1].kind, WorkItemKind::Milestone);
        assert!(parse(json!({"sessions":"x"})).is_err());
    }

    #[test]
    fn null_claims_from_an_older_daemon_read_as_none_and_decisions_parse() {
        let reply = json!({"sessions":[{"id":"ab","agent":null,"conversation":null,"status":"open",
            "started_ms":1,"updated_ms":2,"closed_ms":null,"goal":"Ship","summary":null,
            "items":[{"id":"t1","text":"tests","kind":"task","state":"todo",
                "continues":"0123456789abcdef/t1",
                "continued_in":[{"session":"fedcba9876543210","item":"t1","state":"done"}]}],
            "claims":null,
            "decisions":[{"id":"d1","text":"Drop the card\u{7}","files":["docs/product-ui.md"],
                "at_ms":3,"on":{"release":"0.4.12"},"level":"reported"}]}]});
        let list = parse(reply).unwrap();
        assert!(list[0].claims.is_empty());
        assert_eq!(list[0].decisions[0].text, "Drop the card");
        assert_eq!(list[0].items[0].continued_in[0].state, WorkItemState::Done);
    }

    #[test]
    fn parses_sessions_with_configured_higher_caps_without_drift() {
        let items: Vec<_> = (0..50)
            .map(
                |i| json!({"id": format!("t{i}"), "text": "Task", "kind": "task", "state": "todo"}),
            )
            .collect();
        let claims: Vec<_> = (0..40)
            .map(|i| json!({"id": format!("c{i}"), "check": format!("check-{i}"), "status": "PASS", "at_ms": 1, "on": {"release": "0.7.0"}, "level": "reported"}))
            .collect();
        let constraints: Vec<_> = (0..16).map(|i| format!("Constraint {i}")).collect();
        let decisions: Vec<_> = (0..60)
            .map(|i| {
                json!({"id":format!("d{i}"),"text":"Keep it","at_ms":1,
                "on":{"release":"0.7.0"},"level":"reported",
                "status":if i < 30 { "active" } else { "superseded" }})
            })
            .collect();
        let sessions: Vec<_> = (0..55)
            .map(|i| {
                json!({
                    "id": format!("s{i:02x}"),
                    "agent": null,
                    "conversation": null,
                    "status": "open",
                    "started_ms": 0,
                    "updated_ms": 0,
                    "closed_ms": null,
                    "goal": "Ship",
                    "items": if i == 0 { items.clone() } else { vec![] },
                    "summary": null,
                    "constraints": if i == 0 { constraints.clone() } else { vec![] },
                    "claims": if i == 0 { claims.clone() } else { vec![] },
                    "decisions": if i == 0 { decisions.clone() } else { vec![] },
                })
            })
            .collect();
        let parsed = parse(json!({ "sessions": sessions })).unwrap();
        assert_eq!(parsed.len(), 55);
        assert_eq!(parsed[0].items.len(), 50);
        assert_eq!(parsed[0].constraints.len(), 16);
        assert_eq!(parsed[0].claims.len(), 40);
        assert_eq!(parsed[0].decisions.len(), 60);
    }

    #[test]
    fn claims_and_attached_levels_parse_and_unknown_statuses_refuse() {
        let reply = json!({"sessions":[{"id":"ab","agent":null,"conversation":null,"status":"handover",
            "started_ms":1,"updated_ms":2,"closed_ms":null,"goal":"Ship","items":[],"summary":null,
            "constraints":["do not push\u{7}"],
            "claims":[{"id":"unit","check":"cargo test","status":"PASS","at_ms":3,
                "on":{"release":"0.4.10","head":"abc","worktree":"clean"},"level":"reported","currency":"moved"}],
            "takeovers":[{"by":"agent-b","at_ms":4,"on":{"release":"0.4.10"},"from":"handover"}],
            "attached":{"at_ms":5,"on":{"release":"0.4.10"},"observed":{"context":2},
                "enforced":{"no-force-push":1},"verified":[{"rule":"docs","status":"verified","passed":1,"total":1}]}}]});
        let list = parse(reply.clone()).unwrap();
        let s = &list[0];
        assert_eq!(s.constraints, ["do not push"]);
        assert_eq!(s.claims[0].currency.as_deref(), Some("moved"));
        assert_eq!(s.attached.as_ref().unwrap().verified[0].rule, "docs");
        let mut bad = reply;
        bad["sessions"][0]["claims"][0]["status"] = json!("OK");
        assert!(parse(bad).is_err());
    }

    #[test]
    fn stale_and_same_goal_sessions_are_named() {
        let day = STALE_MS;
        let session = |id: &str, status: &str, goal: &str, updated_ms: u64| {
            parse(
                serde_json::json!({"sessions":[{"id":id,"status":status,"goal":goal,
                "started_ms":0,"updated_ms":updated_ms,"items":[]}]}),
            )
            .unwrap()
            .remove(0)
        };
        let list = vec![
            session("a", "open", "Ship it", 0),
            session("b", "handover", " ship it ", 3 * day),
            session("c", "closed", "Ship it", 0),
            session("d", "open", "Other", 3 * day),
        ];
        let found = concerns(&list, 3 * day + 1);
        assert_eq!(found["a"], vec![Concern::Stale(3), Concern::SameGoal]);
        assert_eq!(found["b"], vec![Concern::SameGoal], "waiting is not stale");
        assert!(!found.contains_key("c"), "a closed session raises nothing");
        assert!(!found.contains_key("d"));
    }

    #[test]
    fn a_continued_handover_is_finished_and_waits_for_no_one() {
        let parsed = |status: &str, continued_by: Option<&str>| {
            parse(
                json!({"sessions":[{"id":"old","status":status,"goal":"Ship it",
                "started_ms":0,"updated_ms":0,"items":[],"continued_by":continued_by}]}),
            )
            .unwrap()
            .remove(0)
        };
        let continued = parsed("handover", Some("new"));
        assert_eq!(continued.status, CONTINUED);
        assert!(continued.finished());
        let waiting = parsed("handover", None);
        assert_eq!(waiting.status, "handover");
        assert!(!waiting.finished());
        // The newer session shares the goal; only one of them is unfinished.
        let newer = parse(
            json!({"sessions":[{"id":"new","status":"open","goal":"Ship it",
            "started_ms":0,"updated_ms":3 * STALE_MS,"items":[]}]}),
        )
        .unwrap()
        .remove(0);
        assert!(concerns(&[continued, newer], 3 * STALE_MS + 1).is_empty());
    }

    #[test]
    fn conversation_grouping_orders_siblings_and_leaves_unlinked_alone() {
        let session = |id: &str, conv: Option<&str>, started_ms: u64, status: &str| {
            parse(serde_json::json!({"sessions":[{
                "id": id,
                "conversation": conv,
                "status": status,
                "goal": format!("Goal {id}"),
                "started_ms": started_ms,
                "updated_ms": started_ms + 1,
                "items": []
            }]}))
            .unwrap()
            .remove(0)
        };
        let list = vec![
            session("s3", Some("conv-a\u{7}"), 300, "open"),
            session("s1", Some("conv-a"), 100, "closed"),
            session("s2", Some("conv-a"), 200, "closed"),
            session("solo", Some("conv-b"), 400, "open"),
            session("none1", None, 500, "open"),
            session("none2", Some("   "), 600, "open"),
        ];
        assert_eq!(list[0].conversation.as_deref(), Some("conv-a"));
        assert_eq!(list[5].conversation, None);

        // Position is 1-based chronological within the conversation.
        assert_eq!(conversation_position(&list, &list[1]), Some((1, 3)));
        assert_eq!(conversation_position(&list, &list[2]), Some((2, 3)));
        assert_eq!(conversation_position(&list, &list[0]), Some((3, 3)));
        // Single-session or no-conversation rows get no caption.
        assert_eq!(conversation_position(&list, &list[3]), None);
        assert_eq!(conversation_position(&list, &list[4]), None);
        assert_eq!(conversation_position(&list, &list[5]), None);

        // Other sessions in the same conversation are listed newest first.
        let siblings: Vec<&str> = same_conversation(&list, &list[1])
            .into_iter()
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(siblings, vec!["s3", "s2"]);
        let from_newest: Vec<&str> = same_conversation(&list, &list[0])
            .into_iter()
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(from_newest, vec!["s2", "s1"]);

        // Different conversations (e.g. after takeover) and empty conversations never merge.
        assert!(same_conversation(&list, &list[3]).is_empty());
        assert!(same_conversation(&list, &list[4]).is_empty());
        assert!(same_conversation(&list, &list[5]).is_empty());
    }
}
