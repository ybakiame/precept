use super::{
    model::*,
    store::{Sessions, migrate_v2, persist_migration},
};
use precept_core::operator::SessionCaps;
use precept_ipc::Error;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn stamp() -> crate::stamp::Stamp {
    crate::stamp::Stamp {
        release: "0.4.10".into(),
        head: Some("0123456789abcdef0123456789abcdef01234567".into()),
        worktree: None,
    }
}

fn state() -> (precept_test_support::TempDir, crate::state::StateDir) {
    let dir = precept_test_support::tempdir().unwrap();
    let state = crate::state::StateDir::open(&dir.path().join("state")).unwrap();
    (dir, state)
}

fn update(id: &str, rev: u64) -> Update {
    Update {
        id: Some(id.into()),
        expected_rev: Some(rev),
        ..Default::default()
    }
}

/// Defers every open item so the session can close as done.
fn settle(sessions: &Sessions, state: &crate::state::StateDir, session: &Session) -> Session {
    let ops: Vec<Operation> = session
        .items
        .iter()
        .filter(|i| {
            matches!(
                i.state,
                ItemState::Todo | ItemState::Doing | ItemState::Blocked
            )
        })
        .map(|i| Operation::Defer { id: i.id.clone() })
        .collect();
    if ops.is_empty() {
        return session.clone();
    }
    let mut change = update(&session.id, session.rev);
    change.operations = Some(ops);
    sessions
        .update(state, "alpha", change, false, stamp(), None)
        .unwrap()
}

fn item(id: &str, text: &str, state: ItemState, deps: &[&str]) -> NewItem {
    NewItem {
        id: Some(id.into()),
        text: text.into(),
        kind: ItemKind::Task,
        state,
        depends_on: deps.iter().map(|d| (*d).into()).collect(),
        owner: None,
        blocked_reason: None,
        continues: None,
    }
}

#[test]
fn start_resume_update_and_close_keep_one_session() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let start = || Update {
        goal: Some("Ship structured work".into()),
        conversation: Some("conv-1".into()),
        client: Some("agent-a 1.0".into()),
        items: Some(vec![item("design", "Design", ItemState::Done, &[])]),
        ..Default::default()
    };
    let first = sessions.start(&state, "alpha", start(), stamp()).unwrap();
    let resumed = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Ship structured work".into()),
                conversation: Some("conv-1".into()),
                client: Some("agent-a 1.0".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    assert_eq!(first.id, resumed.id);
    assert_eq!(resumed.rev, 2);
    let mut change = update(&first.id, resumed.rev);
    change.operations = Some(vec![Operation::Add {
        item: item("implement", "Implement", ItemState::Todo, &["design"]),
    }]);
    let changed = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    assert_eq!(changed.rev, 3);
    assert_eq!(changed.items[1].depends_on, ["design"]);
    // Done with open work is refused, naming it.
    let mut early = update(&first.id, changed.rev);
    early.summary = Some("Design complete; implementation remains.".into());
    match sessions.update(&state, "alpha", early, true, stamp(), None) {
        Err(Error::InvalidWorkState { field, reason }) => {
            assert_eq!(field, "items");
            assert!(reason.contains("implement"), "{reason}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    let changed = settle(&sessions, &state, &changed);
    let mut close = update(&first.id, changed.rev);
    close.summary = Some("Design complete; implementation remains.".into());
    let closed = sessions
        .update(&state, "alpha", close, true, stamp(), None)
        .unwrap();
    assert_eq!(closed.status, "closed");
    assert_eq!(
        sessions.update(
            &state,
            "alpha",
            update(&first.id, closed.rev),
            false,
            stamp(),
            None
        ),
        Err(Error::InvalidTransition)
    );
    assert!(sessions.list(&state, "beta").unwrap().is_empty());
}

#[test]
fn single_item_operations_allow_cross_state_dependencies_and_claims() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Coordinate agents".into()),
                client: Some("agent-a 1.0".into()),
                items: Some(vec![
                    item("api", "API", ItemState::Done, &[]),
                    item("ui", "UI", ItemState::Todo, &["api"]),
                ]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let mut change = update(&started.id, started.rev);
    change.client = Some("agent-b 1.0".into());
    change.operations = Some(vec![
        Operation::Update {
            id: "ui".into(),
            text: None,
            kind: None,
            depends_on: None,
            owner: Some("agent-b 1.0".into()),
            blocked_reason: None,
        },
        Operation::Start { id: "ui".into() },
        Operation::Block {
            id: "ui".into(),
            reason: "Waiting for review".into(),
        },
    ]);
    let changed = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    let ui = changed.items.iter().find(|item| item.id == "ui").unwrap();
    assert_eq!(ui.state, ItemState::Blocked);
    assert_eq!(ui.owner.as_deref(), Some("agent-b 1.0"));
    assert_eq!(ui.blocked_reason.as_deref(), Some("Waiting for review"));
}

#[test]
fn harmless_repeat_operations_warn_without_mutating_items_or_constraints() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Retry safely".into()),
                constraints: Some(vec!["keep scope".into()]),
                items: Some(vec![
                    item("done", "Done", ItemState::Done, &[]),
                    item("doing", "Doing", ItemState::Doing, &[]),
                    NewItem {
                        blocked_reason: Some("same reason".into()),
                        ..item("blocked", "Blocked", ItemState::Blocked, &[])
                    },
                    item("deferred", "Deferred", ItemState::Deferred, &[]),
                    item("todo", "Todo", ItemState::Todo, &[]),
                ]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let mut repeat = update(&started.id, started.rev);
    repeat.operations = Some(vec![
        Operation::Complete { id: "done".into() },
        Operation::Start { id: "doing".into() },
        Operation::Defer {
            id: "deferred".into(),
        },
        Operation::Block {
            id: "blocked".into(),
            reason: "  same reason  ".into(),
        },
        Operation::Reopen { id: "todo".into() },
        Operation::Constrain {
            text: " keep scope ".into(),
        },
    ]);
    let (changed, changes, warnings) = sessions
        .update_detailed(&state, "alpha", repeat, false, stamp(), None)
        .unwrap();
    assert_eq!(changed.items, started.items);
    assert_eq!(changed.constraints, ["keep scope"]);
    assert_eq!(changes.len(), 6);
    assert_eq!(warnings.len(), 5);
    for expected in [
        "item `done` is already done",
        "item `doing` is already doing",
        "item `deferred` is already deferred",
        "item `blocked` is already blocked",
        "item `todo` is already todo",
    ] {
        assert!(
            warnings.iter().any(|warning| warning.contains(expected)),
            "missing {expected:?} in {warnings:?}"
        );
    }
    let task = sessions.task(&state, "alpha", &changed.task_id).unwrap();
    assert_eq!(task.constraints[0].state, ConstraintState::Acknowledged);

    let mut stale = update(&started.id, started.rev);
    stale.operations = Some(vec![Operation::Complete { id: "done".into() }]);
    assert_eq!(
        sessions.update(&state, "alpha", stale, false, stamp(), None),
        Err(Error::Conflict)
    );
    assert_eq!(
        sessions.get(&state, "alpha", &started.id).unwrap().rev,
        changed.rev
    );
}

#[test]
fn dependencies_are_session_wide_unique_and_acyclic() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Graph".into()),
                items: Some(vec![
                    item("a", "A", ItemState::Todo, &[]),
                    item("b", "B", ItemState::Todo, &["a"]),
                ]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let mut cycle = update(&started.id, started.rev);
    cycle.operations = Some(vec![Operation::Update {
        id: "a".into(),
        text: None,
        kind: None,
        depends_on: Some(vec!["b".into()]),
        owner: None,
        blocked_reason: None,
    }]);
    let error = sessions
        .update(&state, "alpha", cycle, false, stamp(), None)
        .unwrap_err();
    match error {
        Error::InvalidWorkState { field, reason } => {
            assert!(field.contains("depends_on"));
            assert_eq!(reason, "dependency cycle");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(sessions.list(&state, "alpha").unwrap()[0].rev, started.rev);
}

#[test]
fn cas_and_bounds_refuse_without_writing() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Bounds".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let mut valid = update(&started.id, started.rev);
    valid.goal = Some("Renamed".into());
    let changed = sessions
        .update(&state, "alpha", valid, false, stamp(), None)
        .unwrap();
    let mut stale = update(&started.id, started.rev);
    stale.goal = Some("Clobber".into());
    assert_eq!(
        sessions.update(&state, "alpha", stale, false, stamp(), None),
        Err(Error::Conflict)
    );
    let mut missing_rev = update(&started.id, changed.rev);
    missing_rev.expected_rev = None;
    missing_rev.goal = Some("No revision".into());
    assert!(matches!(
        sessions.update(&state, "alpha", missing_rev, false, stamp(), None),
        Err(Error::InvalidWorkState { .. })
    ));
    let mut too_long = update(&started.id, changed.rev);
    too_long.operations = Some(vec![Operation::Add {
        item: NewItem {
            text: "x".repeat(MAX_ITEM + 1),
            ..item("long", "", ItemState::Todo, &[])
        },
    }]);
    assert!(matches!(
        sessions.update(&state, "alpha", too_long, false, stamp(), None),
        Err(Error::InvalidWorkState { .. })
    ));
    assert_eq!(sessions.list(&state, "alpha").unwrap()[0].goal, "Renamed");
}

#[test]
fn capacity_evicts_closed_and_continued_sessions_before_active_work() {
    let (_dir, state) = state();
    let caps = SessionCaps {
        max_sessions: 5,
        ..Default::default()
    };
    let old = json!([
        {"id":"open","agent":null,"conversation":null,"status":"open",
            "started_ms":5,"updated_ms":5,"closed_ms":null,"goal":"Open","items":[],"summary":null,"rev":1},
        {"id":"waiting","agent":null,"conversation":null,"status":"handover",
            "started_ms":4,"updated_ms":4,"closed_ms":null,"goal":"Waiting","items":[],"summary":null,"rev":1},
        {"id":"closed-a","agent":null,"conversation":null,"status":"closed",
            "started_ms":2,"updated_ms":2,"closed_ms":2,"goal":"Closed A","items":[],"summary":null,"rev":1},
        {"id":"closed-b","agent":null,"conversation":null,"status":"closed",
            "started_ms":2,"updated_ms":2,"closed_ms":2,"goal":"Closed B","items":[],"summary":null,"rev":1},
        {"id":"continued-old","agent":null,"conversation":null,"status":"handover",
            "started_ms":1,"updated_ms":1,"closed_ms":null,"goal":"Continued","items":[],"summary":null,"rev":1,
            "continued_by":"elsewhere"}
    ]);
    state
        .write(
            "sessions-alpha.json",
            &serde_json::to_vec(&json!({"format":2,"sessions":old})).unwrap(),
        )
        .unwrap();
    let sessions = Sessions::new();
    let start = |goal: &str| {
        sessions.start_with_caps(
            &state,
            "alpha",
            Update {
                goal: Some(goal.into()),
                ..Default::default()
            },
            stamp(),
            None,
            caps,
        )
    };

    start("First").unwrap();
    let listed = sessions.list(&state, "alpha").unwrap();
    assert_eq!(listed.len(), caps.max_sessions);
    assert!(!listed.iter().any(|session| session.id == "continued-old"));
    start("Second").unwrap();
    let listed = sessions.list(&state, "alpha").unwrap();
    assert!(
        !listed.iter().any(|session| session.id == "closed-b"),
        "the higher id breaks an updated_ms tie deterministically"
    );
    start("Third").unwrap();
    let listed = sessions.list(&state, "alpha").unwrap();
    assert_eq!(listed.len(), caps.max_sessions);
    assert!(!listed.iter().any(|session| session.id == "closed-a"));
    for active in ["open", "waiting"] {
        assert!(listed.iter().any(|session| session.id == active));
    }

    let error = start("Must not evict active work").unwrap_err();
    match error {
        Error::InvalidWorkState { field, reason } => {
            assert_eq!(field, "max_sessions");
            assert!(reason.contains("close a stale session"), "{reason}");
        }
        other => panic!("expected an active-cap refusal, got {other:?}"),
    }
    assert_eq!(
        sessions.list(&state, "alpha").unwrap().len(),
        caps.max_sessions
    );
}

#[test]
fn capacity_refuses_a_new_session_when_every_slot_is_active() {
    let (_dir, state) = state();
    let old: Vec<Value> = (0..SessionCaps::DEFAULT_SESSIONS)
        .map(|index| {
            json!({"id":format!("s{index:02}"),"agent":null,"conversation":null,
                "status":"open","started_ms":index + 1,"updated_ms":index + 1,"closed_ms":null,
                "goal":"Old","items":[],"summary":null,"rev":1})
        })
        .collect();
    state
        .write(
            "sessions-alpha.json",
            &serde_json::to_vec(&json!({"format":2,"sessions":old})).unwrap(),
        )
        .unwrap();
    let sessions = Sessions::new();
    let error = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("New".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap_err();
    assert!(matches!(
        error,
        Error::InvalidWorkState { field, .. } if field == "max_sessions"
    ));
    let listed = sessions.list(&state, "alpha").unwrap();
    assert_eq!(listed.len(), SessionCaps::DEFAULT_SESSIONS);
    for index in 0..SessionCaps::DEFAULT_SESSIONS {
        assert!(
            listed
                .iter()
                .any(|session| session.id == format!("s{index:02}"))
        );
    }
}

#[test]
fn format_one_is_refused_without_rewriting_the_original() {
    let (_dir, state) = state();
    let legacy = json!({
        "format": 1,
        "sessions": [{
            "id": "old", "agent": null, "conversation": null, "status": "open",
            "started_ms": 1, "updated_ms": 2, "closed_ms": null, "goal": "Legacy",
            "doing": [{"id":"shared","text":"Doing","depends_on":[]}],
            "todo": [], "done": [], "summary": null, "rev": 4
        }]
    });
    let body = serde_json::to_vec(&legacy).unwrap();
    state.write("sessions-alpha.json", &body).unwrap();
    assert_eq!(
        Sessions::new().list(&state, "alpha"),
        Err(Error::Unavailable)
    );
    assert_eq!(
        state.read("sessions-alpha.json").unwrap().unwrap(),
        String::from_utf8(body).unwrap()
    );
    assert!(!state.path().join("sessions-alpha.v2.bak").exists());
}

#[test]
fn method_inappropriate_fields_are_refused_instead_of_discarded() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Strict methods".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let start = Update {
        goal: Some("Bad start".into()),
        operations: Some(vec![Operation::Add {
            item: item("x", "X", ItemState::Todo, &[]),
        }]),
        ..Default::default()
    };
    assert!(matches!(
        sessions.start(&state, "alpha", start, stamp()),
        Err(Error::InvalidWorkState { .. })
    ));
    let mut update_items = update(&started.id, started.rev);
    update_items.items = Some(vec![]);
    assert!(matches!(
        sessions.update(&state, "alpha", update_items, false, stamp(), None),
        Err(Error::InvalidWorkState { .. })
    ));
    let mut update_summary = update(&started.id, started.rev);
    update_summary.summary = Some("Not closing".into());
    assert!(matches!(
        sessions.update(&state, "alpha", update_summary, false, stamp(), None),
        Err(Error::InvalidWorkState { .. })
    ));
    let start_summary = Update {
        goal: Some("Bad start".into()),
        summary: Some("Not starting".into()),
        ..Default::default()
    };
    assert!(matches!(
        sessions.start(&state, "alpha", start_summary, stamp()),
        Err(Error::InvalidWorkState { .. })
    ));
}

#[test]
fn dependencies_gate_start_and_completion_and_blank_owners_are_claimed() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    assert!(matches!(
        sessions.start(
            &state,
            "alpha",
            Update {
                goal: Some("Invalid initial order".into()),
                items: Some(vec![
                    item("a", "A", ItemState::Todo, &[]),
                    item("b", "B", ItemState::Doing, &["a"]),
                ]),
                ..Default::default()
            },
            stamp()
        ),
        Err(Error::InvalidWorkState { .. })
    ));
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Ordered".into()),
                client: Some("agent-a 1.0".into()),
                items: Some(vec![
                    item("a", "A", ItemState::Todo, &[]),
                    NewItem {
                        owner: Some("  ".into()),
                        ..item("b", "B", ItemState::Todo, &["a"])
                    },
                ]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let mut early = update(&started.id, started.rev);
    early.operations = Some(vec![Operation::Start { id: "b".into() }]);
    assert!(matches!(
        sessions.update(&state, "alpha", early, false, stamp(), None),
        Err(Error::InvalidWorkState { .. })
    ));
    let mut early_complete = update(&started.id, started.rev);
    early_complete.operations = Some(vec![Operation::Complete { id: "b".into() }]);
    assert!(matches!(
        sessions.update(&state, "alpha", early_complete, false, stamp(), None),
        Err(Error::InvalidWorkState { .. })
    ));
    let mut finish_a = update(&started.id, started.rev);
    finish_a.operations = Some(vec![Operation::Complete { id: "a".into() }]);
    let next = sessions
        .update(&state, "alpha", finish_a, false, stamp(), None)
        .unwrap();
    let mut start_b = update(&started.id, next.rev);
    start_b.operations = Some(vec![Operation::Start { id: "b".into() }]);
    let changed = sessions
        .update(&state, "alpha", start_b, false, stamp(), None)
        .unwrap();
    let b = changed.items.iter().find(|item| item.id == "b").unwrap();
    assert_eq!(b.state, ItemState::Doing);
    assert_eq!(b.owner.as_deref(), Some("agent-a 1.0"));
}

#[test]
fn persisted_blank_owners_normalize_to_none() {
    let (_dir, state) = state();
    let session = Session {
        id: "blank-owner".into(),
        task_id: "01234567".into(),
        agent: None,
        conversation: None,
        status: "open".into(),
        started_ms: 1,
        updated_ms: 2,
        closed_ms: None,
        goal: "Blank owner".into(),
        items: vec![Item {
            id: "task".into(),
            text: "Task".into(),
            kind: ItemKind::Task,
            state: ItemState::Todo,
            depends_on: vec![],
            owner: Some("   ".into()),
            blocked_reason: None,
            changed_on: None,
            reconciled: false,
            continues: None,
        }],
        summary: None,
        rev: 1,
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
        delegated_by: None,
        client_usage: None,
    };
    state
        .write(
            "sessions-alpha.json",
            &serde_json::to_vec(&json!({"format":2,"sessions":[session]})).unwrap(),
        )
        .unwrap();
    let listed = Sessions::new().list(&state, "alpha").unwrap();
    assert_eq!(listed[0].items[0].owner, None);
}

#[test]
fn sessions_and_item_changes_record_the_release_and_commit() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let start = Update {
        goal: Some("Stamp the work".into()),
        items: Some(vec![
            item("one", "One", ItemState::Todo, &[]),
            item("two", "Two", ItemState::Todo, &[]),
        ]),
        ..Default::default()
    };
    let first = sessions.start(&state, "alpha", start, stamp()).unwrap();
    assert_eq!(first.started_on, Some(stamp()));
    assert!(first.items.iter().all(|i| i.changed_on == Some(stamp())));
    let later = crate::stamp::Stamp {
        release: "0.4.11".into(),
        head: None,
        worktree: None,
    };
    let id = first.items[0].id.clone();
    let mut change = update(&first.id, first.rev);
    change.operations = Some(vec![Operation::Start { id: id.clone() }]);
    let changed = sessions
        .update(&state, "alpha", change, false, later.clone(), None)
        .unwrap();
    // Only the item whose state changed is restamped.
    assert_eq!(changed.items[0].changed_on, Some(later.clone()));
    assert!(
        changed.items[1..]
            .iter()
            .all(|i| i.changed_on == Some(stamp()))
    );
    assert_eq!(changed.updated_on, Some(later.clone()));
    assert_eq!(changed.started_on, Some(stamp()));
    let changed = settle(&sessions, &state, &changed);
    let closed = sessions
        .update(
            &state,
            "alpha",
            update(&first.id, changed.rev),
            true,
            later.clone(),
            None,
        )
        .unwrap();
    assert_eq!(closed.closed_on, Some(later));
    // A session recorded before stamps existed reads with none.
    let raw = state.read("sessions-alpha.json").unwrap().unwrap();
    let mut v: Value = serde_json::from_str(&raw).unwrap();
    for key in ["started_on", "updated_on", "closed_on"] {
        v["sessions"][0].as_object_mut().unwrap().remove(key);
    }
    for item in v["sessions"][0]["items"].as_array_mut().unwrap() {
        item.as_object_mut().unwrap().remove("changed_on");
    }
    state
        .write("sessions-alpha.json", &serde_json::to_vec(&v).unwrap())
        .unwrap();
    let old = Sessions::new().get(&state, "alpha", &first.id).unwrap();
    assert_eq!(old.started_on, None);
    assert!(old.items.iter().all(|i| i.changed_on.is_none()));
}

fn claim(check: &str, status: ClaimStatus) -> NewClaim {
    NewClaim {
        id: None,
        check: check.into(),
        status,
        reason: None,
        item: None,
        scope: None,
        reverifies: None,
        ran_on: None,
    }
}

fn started(sessions: &Sessions, state: &crate::state::StateDir, conversation: &str) -> Session {
    sessions
        .start(
            state,
            "alpha",
            Update {
                goal: Some("Ship claims".into()),
                conversation: Some(conversation.into()),
                client: Some("agent-a 1.0".into()),
                items: Some(vec![item("tests", "Run tests", ItemState::Todo, &[])]),
                constraints: Some(vec![" do not push ".into(), "do not push".into()]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap()
}

#[test]
fn claims_are_reported_stamped_and_bounded() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let s = started(&sessions, &state, "c1");
    assert_eq!(s.constraints, ["do not push"], "trimmed and distinct");
    let at = crate::stamp::Stamp {
        release: "0.4.10".into(),
        head: Some("89abcdef0123456789abcdef0123456789abcdef".into()),
        worktree: Some("clean".into()),
    };
    let mut pass = claim("cargo test --workspace", ClaimStatus::Pass);
    pass.item = Some("tests".into());
    pass.id = Some("unit".into());
    let mut change = update(&s.id, s.rev);
    change.client = Some("agent-a 1.0".into());
    change.operations = Some(vec![Operation::Claim {
        claim: pass.clone(),
    }]);
    let s = sessions
        .update(&state, "alpha", change, false, at.clone(), None)
        .unwrap();
    let c = &s.claims[0];
    assert_eq!(
        (c.id.as_str(), c.status, c.on.clone()),
        ("unit", ClaimStatus::Pass, at.clone())
    );
    assert_eq!(c.by.as_deref(), Some("agent-a 1.0"));
    // Refusals: a skipped check needs its reason, an item must exist, an id
    // is used once, a re-verification names <session>/<claim>.
    let mut cases = vec![];
    cases.push(claim("windows acceptance", ClaimStatus::NotRun));
    let mut bad_item = claim("x", ClaimStatus::Pass);
    bad_item.item = Some("missing".into());
    cases.push(bad_item);
    let mut dup_id = claim("another check", ClaimStatus::Pass);
    dup_id.id = Some("unit".into());
    cases.push(dup_id);
    let mut bad_ref = claim("x", ClaimStatus::Pass);
    bad_ref.reverifies = Some("not-a-ref".into());
    cases.push(bad_ref);
    for case in cases {
        let mut change = update(&s.id, s.rev);
        change.operations = Some(vec![Operation::Claim {
            claim: case.clone(),
        }]);
        assert!(
            matches!(
                sessions.update(&state, "alpha", change, false, at.clone(), None),
                Err(Error::InvalidWorkState { .. })
            ),
            "{case:?}"
        );
    }
    let mut skipped = claim("windows acceptance", ClaimStatus::NotRun);
    skipped.reason = Some("no Windows host".into());
    skipped.reverifies = Some(format!("{}/unit", s.id));
    let mut change = update(&s.id, s.rev);
    change.operations = Some(vec![
        Operation::Claim { claim: skipped },
        Operation::Constrain {
            text: "no schema change".into(),
        },
        Operation::Unconstrain {
            text: "do not push".into(),
        },
    ]);
    let s = sessions
        .update(&state, "alpha", change, false, at, None)
        .unwrap();
    assert_eq!(s.claims.len(), 2);
    assert_eq!(s.constraints, ["no schema change"]);
    // Claims and outcome belong to close; constraints to start.
    for field in ["claims", "outcome", "constraints"] {
        let mut change = update(&s.id, s.rev);
        match field {
            "claims" => change.claims = Some(vec![claim("x", ClaimStatus::Pass)]),
            "outcome" => change.outcome = Some("handover".into()),
            _ => change.constraints = Some(vec!["x".into()]),
        }
        change.goal = Some("Ship claims".into());
        assert!(
            sessions
                .update(&state, "alpha", change, false, stamp(), None)
                .is_err(),
            "{field}"
        );
    }
}

#[test]
fn a_handover_waits_for_pickup_and_a_takeover_is_recorded() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let s = started(&sessions, &state, "c1");
    let attached = Attached {
        at_ms: 5,
        on: stamp(),
        observed: [("context".to_owned(), 3)].into(),
        enforced: [("no-force-push".to_owned(), 1)].into(),
        verified: vec![RuleCheck {
            rule: "docs".into(),
            status: "verified".into(),
            passed: 2,
            total: 2,
        }],
        unread: vec![],
    };
    let mut close = update(&s.id, s.rev);
    close.outcome = Some("handover".into());
    close.carry_open_items = Some(true);
    let mut last = claim("cargo test", ClaimStatus::Fail);
    last.reason = Some("one flaky test".into());
    close.claims = Some(vec![last]);
    let mut bad = update(&s.id, s.rev);
    bad.outcome = Some("later".into());
    assert!(
        sessions
            .update(&state, "alpha", bad, true, stamp(), None)
            .is_err()
    );
    let h = sessions
        .update(
            &state,
            "alpha",
            close,
            true,
            stamp(),
            Some(attached.clone()),
        )
        .unwrap();
    assert_eq!(h.status, "handover");
    assert_eq!((h.closed_ms, h.closed_on.as_ref()), (None, None));
    assert_eq!(h.attached, Some(attached));
    assert_eq!(h.claims[0].status, ClaimStatus::Fail);
    // Waiting for pickup: no updates until someone takes it over.
    let mut change = update(&h.id, h.rev);
    change.goal = Some("x".into());
    assert_eq!(
        sessions.update(&state, "alpha", change, false, stamp(), None),
        Err(Error::InvalidTransition)
    );
    // Another client starting fresh sees it as a candidate.
    let other = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Something else".into()),
                conversation: Some("c2".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let candidates = sessions.candidates(&state, "alpha", &other.id);
    assert_eq!(candidates[0].id, h.id, "waiting for pickup first");
    assert!(
        sessions
            .candidates(&state, "alpha", &h.id)
            .iter()
            .all(|c| c.id != h.id)
    );
    // Taking it over: open again, with who, when, on what, from where.
    let later = crate::stamp::Stamp {
        release: "0.4.11".into(),
        head: None,
        worktree: None,
    };
    let taken = sessions
        .start(
            &state,
            "alpha",
            Update {
                id: Some(h.id.clone()),
                goal: Some("Ship claims".into()),
                expected_rev: Some(h.rev),
                client: Some("agent-b 2.0".into()),
                ..Default::default()
            },
            later.clone(),
        )
        .unwrap();
    assert_eq!(taken.status, "open");
    let t = taken.takeovers.last().unwrap();
    assert_eq!(
        (t.by.as_deref(), t.from.as_str(), &t.on),
        (Some("agent-b 2.0"), "handover", &later)
    );
    // Done is final.
    let taken = settle(&sessions, &state, &taken);
    let done = sessions
        .update(
            &state,
            "alpha",
            update(&taken.id, taken.rev),
            true,
            later,
            None,
        )
        .unwrap();
    assert_eq!(done.status, "closed");
    assert!(done.closed_ms.is_some());
    assert_eq!(
        sessions
            .start(
                &state,
                "alpha",
                Update {
                    id: Some(done.id.clone()),
                    goal: Some("Ship claims".into()),
                    expected_rev: Some(done.rev),
                    ..Default::default()
                },
                stamp(),
            )
            .map(|_| ()),
        Err(Error::InvalidTransition)
    );
}

#[test]
fn a_claim_is_current_only_on_the_same_commit_and_worktree() {
    let s = |head: Option<&str>, worktree: Option<&str>| crate::stamp::Stamp {
        release: "0.4.10".into(),
        head: head.map(str::to_owned),
        worktree: worktree.map(str::to_owned),
    };
    let claim = s(Some("a"), Some("clean"));
    assert_eq!(claim.currency(&s(Some("a"), Some("clean"))), "current");
    assert_eq!(claim.currency(&s(Some("b"), Some("clean"))), "moved");
    assert_eq!(
        claim.currency(&s(Some("a"), Some("dirty:x"))),
        "worktree_changed"
    );
    assert_eq!(claim.currency(&s(None, Some("clean"))), "unknown");
    assert_eq!(
        s(Some("a"), None).currency(&s(Some("a"), Some("clean"))),
        "unknown"
    );
}

#[test]
fn a_read_that_failed_at_close_is_unknown_not_empty() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let s = settle(&sessions, &state, &started(&sessions, &state, "c1"));
    let attached = Attached {
        at_ms: 9,
        on: stamp(),
        unread: vec!["evidence".into(), "rule_checks".into()],
        ..Default::default()
    };
    let closed = sessions
        .update(
            &state,
            "alpha",
            update(&s.id, s.rev),
            true,
            stamp(),
            Some(attached),
        )
        .unwrap();
    let levels = super::api::context_summary(&closed, None)["levels"].clone();
    assert_eq!(levels["unread"], json!(["evidence", "rule_checks"]));
}

fn refused(result: Result<Session, Error>) -> (String, String) {
    match result {
        Err(Error::InvalidWorkState { field, reason }) => (field, reason),
        other => panic!("expected InvalidWorkState, got {other:?}"),
    }
}

fn handed_over(sessions: &Sessions, state: &crate::state::StateDir, s: &Session) -> Session {
    let mut close = update(&s.id, s.rev);
    close.outcome = Some("handover".into());
    close.carry_open_items = Some(true);
    sessions
        .update(state, "alpha", close, true, stamp(), None)
        .unwrap()
}

#[test]
fn a_takeover_binds_the_session_to_the_conversation_that_took_it() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let first = started(&sessions, &state, "conv-a");
    let waiting = handed_over(&sessions, &state, &first);
    let resume = |conversation: &str, rev: u64| Update {
        id: Some(first.id.clone()),
        goal: Some("Ship claims".into()),
        conversation: Some(conversation.into()),
        client: Some("agent-b 2.0".into()),
        expected_rev: Some(rev),
        ..Default::default()
    };
    // Another open session of conv-b refuses the takeover: one at a time.
    let other = started(&sessions, &state, "conv-b");
    let (field, _) =
        refused(sessions.start(&state, "alpha", resume("conv-b", waiting.rev), stamp()));
    assert_eq!(field, "conversation_id");
    let other = settle(&sessions, &state, &other);
    sessions
        .update(
            &state,
            "alpha",
            update(&other.id, other.rev),
            true,
            stamp(),
            None,
        )
        .unwrap();
    let taken = sessions
        .start(&state, "alpha", resume("conv-b", waiting.rev), stamp())
        .unwrap();
    assert_eq!(taken.conversation.as_deref(), Some("conv-b"));
    let t = taken.takeovers.last().unwrap();
    assert_eq!(t.conversation.as_deref(), Some("conv-b"));
    // The conversation that handed it over no longer finds it as its own:
    // its next start is a new session.
    let fresh = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Something else".into()),
                conversation: Some("conv-a".into()),
                client: Some("agent-a 1.0".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    assert_ne!(fresh.id, first.id);
    // A takeover without a conversation keeps the binding.
    let waiting = handed_over(&sessions, &state, &taken);
    let kept = sessions
        .start(
            &state,
            "alpha",
            Update {
                id: Some(first.id.clone()),
                goal: Some("Ship claims".into()),
                expected_rev: Some(waiting.rev),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    assert_eq!(kept.conversation.as_deref(), Some("conv-b"));
    assert_eq!(kept.takeovers.last().unwrap().conversation, None);
}

#[test]
fn done_refuses_open_items_and_handover_or_deferred_work_closes() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let s = started(&sessions, &state, "c1");
    let mut change = update(&s.id, s.rev);
    change.operations = Some(vec![
        Operation::Add {
            item: item("later", "Later", ItemState::Deferred, &[]),
        },
        Operation::Add {
            item: item("stuck", "Stuck", ItemState::Todo, &[]),
        },
        Operation::Block {
            id: "stuck".into(),
            reason: "needs a host".into(),
        },
    ]);
    let s = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    let (field, reason) =
        refused(sessions.update(&state, "alpha", update(&s.id, s.rev), true, stamp(), None));
    assert_eq!(field, "items");
    assert!(
        reason.contains("tests") && reason.contains("stuck"),
        "{reason}"
    );
    assert!(
        !reason.contains("later"),
        "deferred work may stay: {reason}"
    );
    // Nothing was written by the refusal.
    assert_eq!(sessions.get(&state, "alpha", &s.id).unwrap().rev, s.rev);
    // Handover keeps the open work waiting for pickup.
    assert_eq!(handed_over(&sessions, &state, &s).status, "handover");
}

#[test]
fn an_item_continues_another_sessions_item_and_that_item_shows_it() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let a = started(&sessions, &state, "c1");
    let a = settle(&sessions, &state, &a);
    let a = sessions
        .update(&state, "alpha", update(&a.id, a.rev), true, stamp(), None)
        .unwrap();
    let target = format!("{}/tests", a.id);
    let mut carried = item("tests", "Run tests again", ItemState::Todo, &[]);
    carried.continues = Some(target.clone());
    let start = |items: Vec<NewItem>| Update {
        goal: Some("Carry on".into()),
        conversation: Some("c2".into()),
        items: Some(items),
        ..Default::default()
    };
    for bad in [
        "nope",
        &format!("{}/missing", a.id),
        "0123456789abcdef/tests",
    ] {
        let mut wrong = carried.clone();
        wrong.continues = Some(bad.to_owned());
        let (field, _) = refused(sessions.start(&state, "alpha", start(vec![wrong]), stamp()));
        assert_eq!(field, "items[0].continues", "{bad}");
    }
    let b = sessions
        .start(&state, "alpha", start(vec![carried]), stamp())
        .unwrap();
    assert_eq!(b.items[0].continues.as_deref(), Some(target.as_str()));
    // An item cannot continue one of its own session.
    let mut own = update(&b.id, b.rev);
    let mut looped = item("again", "Again", ItemState::Todo, &[]);
    looped.continues = Some(format!("{}/tests", b.id));
    own.operations = Some(vec![Operation::Add { item: looped }]);
    let (field, _) = refused(sessions.update(&state, "alpha", own, false, stamp(), None));
    assert_eq!(field, "operations[0].item.continues");
    let all = sessions.list(&state, "alpha").unwrap();
    let view = super::api::view_at(&a, None, &all);
    assert_eq!(
        view["items"][0]["continued_in"],
        json!([{"session": b.id, "item": "tests", "state": "todo"}])
    );
}

#[test]
fn a_claim_recorded_after_head_moved_keeps_the_commit_it_ran_on() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let s = started(&sessions, &state, "c1");
    let mut bad = claim("gates", ClaimStatus::Fail);
    bad.ran_on = Some("EF449EC".into());
    let mut change = update(&s.id, s.rev);
    change.operations = Some(vec![Operation::Claim { claim: bad }]);
    let (field, _) = refused(sessions.update(&state, "alpha", change, false, stamp(), None));
    assert_eq!(field, "operations[0].claim.ran_on");
    let mut earlier = claim("gates at the release commit", ClaimStatus::Fail);
    earlier.ran_on = Some("ef449ec".into());
    let mut change = update(&s.id, s.rev);
    change.operations = Some(vec![
        Operation::Claim { claim: earlier },
        Operation::Claim {
            claim: claim("gates now", ClaimStatus::Pass),
        },
    ]);
    let s = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    assert_eq!(s.claims[0].ran_on.as_deref(), Some("ef449ec"));
    let mut now = stamp();
    now.worktree = Some("clean".into());
    let mut recorded = s.clone();
    for c in &mut recorded.claims {
        c.on.worktree = Some("clean".into());
    }
    let view = super::api::view_at(&recorded, Some(&now), &[]);
    assert_eq!(view["claims"][0]["currency"], "moved");
    assert_eq!(view["claims"][1]["currency"], "current");
    let head = stamp().head.unwrap();
    let levels = super::api::context_summary(&recorded, Some(&head));
    assert_eq!(levels["levels"]["historical"], true);
    // Back on that commit, its worktree then is unknown.
    let back = crate::stamp::Stamp {
        head: Some("ef449ecc681756e43ea672e2cc669d8c487458be".into()),
        ..now
    };
    let view = super::api::view_at(&recorded, Some(&back), &[]);
    assert_eq!(view["claims"][0]["currency"], "unknown");
    assert_eq!(view["claims"][0]["ran_on"], "ef449ec");
}

#[test]
fn compact_claim_warnings_summarize_earlier_checks_and_detail_only_touched_ones() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = started(&sessions, &state, "c1");
    let mut change = update(&started.id, started.rev);
    change.operations = Some(
        ["first check", "second check", "third check"]
            .into_iter()
            .enumerate()
            .map(|(index, check)| {
                let mut claim = claim(check, ClaimStatus::Pass);
                claim.id = Some(format!("old-{index}"));
                claim.ran_on = Some("ef449ec".into());
                Operation::Claim { claim }
            })
            .collect(),
    );
    let session = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    let now = crate::stamp::Stamp {
        head: Some("fedcba9876543210fedcba9876543210fedcba98".into()),
        ..stamp()
    };

    let warnings = super::api::claim_warnings(&session, &now, &[]);
    assert_eq!(
        warnings,
        ["3 earlier claims are for an older checkout; re-run the ones this change affects"]
    );

    let changes = vec!["updated claim `old-1` (second check): FAIL (runs: 2)".into()];
    let warnings = super::api::claim_warnings(&session, &now, &changes);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert_eq!(
        warnings[0],
        "2 earlier claims are for an older checkout; re-run the ones this change affects"
    );
    assert_eq!(
        warnings[1],
        "claim `old-1` (second check) is moved for the current checkout"
    );
    assert!(!warnings.iter().any(|line| line.contains("first check")));
    assert!(!warnings.iter().any(|line| line.contains("third check")));
}

#[test]
fn a_decision_is_reported_stamped_and_bounded() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let s = started(&sessions, &state, "c1");
    let decide = |files: Vec<&str>| Operation::Decide {
        decision: NewDecision {
            id: Some("dashboard".into()),
            text: "Remove the Dashboard daemon card".into(),
            reason: Some("it repeated the sidebar status".into()),
            files: files.into_iter().map(str::to_owned).collect(),
            item: Some("tests".into()),
            supersedes: None,
        },
    };
    for bad in ["../outside.md", "/abs.md", "docs//x.md", "a\\b.md"] {
        let mut change = update(&s.id, s.rev);
        change.operations = Some(vec![decide(vec![bad])]);
        let (field, _) = refused(sessions.update(&state, "alpha", change, false, stamp(), None));
        assert_eq!(field, "operations[0].decision.files[0]", "{bad}");
    }
    let mut change = update(&s.id, s.rev);
    change.operations = Some(vec![decide(vec![
        "docs/product-ui.md",
        "apps/ui/DESIGN.md",
        "docs/product-ui.md",
    ])]);
    let s = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    let d = &s.decisions[0];
    assert_eq!(d.files, ["docs/product-ui.md", "apps/ui/DESIGN.md"]);
    assert_eq!(d.by.as_deref(), None);
    assert_eq!(d.on, stamp());
    let mut again = update(&s.id, s.rev);
    again.operations = Some(vec![decide(vec![])]);
    let (field, _) = refused(sessions.update(&state, "alpha", again, false, stamp(), None));
    assert_eq!(field, "operations[0].decision.id");
    let view = super::api::view_at(&s, Some(&stamp()), &[]);
    assert_eq!(view["decisions"][0]["level"], "reported");
    assert_eq!(view["decisions"][0]["status"], "active");
}

#[test]
fn decisions_can_be_superseded_and_superseded_history_is_bounded() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let mut s = started(&sessions, &state, "c1");
    let make_decision = |id: &str, text: &str, supersedes: Option<&str>| Operation::Decide {
        decision: NewDecision {
            id: Some(id.into()),
            text: text.into(),
            reason: None,
            files: vec![],
            item: None,
            supersedes: supersedes.map(str::to_owned),
        },
    };
    // Fill every active decision slot.
    for i in 0..SessionCaps::DEFAULT_DECISIONS {
        let mut change = update(&s.id, s.rev);
        change.operations = Some(vec![make_decision(
            &format!("d{i}"),
            &format!("Decision {i}"),
            None,
        )]);
        s = sessions
            .update(&state, "alpha", change, false, stamp(), None)
            .unwrap();
    }
    // One more non-superseding decision hits the cap and names continues_session.
    let mut over = update(&s.id, s.rev);
    over.operations = Some(vec![make_decision("d-extra", "Too many", None)]);
    let (_, reason) = refused(sessions.update(&state, "alpha", over, false, stamp(), None));
    assert!(reason.contains("continues_session"), "{reason}");

    // Superseding an active decision succeeds even at the active cap.
    let mut sup = update(&s.id, s.rev);
    sup.operations = Some(vec![make_decision("d0-v2", "Revised 0", Some("d0"))]);
    s = sessions
        .update(&state, "alpha", sup, false, stamp(), None)
        .unwrap();
    let old = s.decisions.iter().find(|d| d.id == "d0").unwrap();
    let newer = s.decisions.iter().find(|d| d.id == "d0-v2").unwrap();
    assert_eq!(old.superseded_by.as_deref(), Some("d0-v2"));
    assert_eq!(newer.supersedes.as_deref(), Some("d0"));
    let view = super::api::view_at(&s, None, &[]);
    let old_view = view["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == "d0")
        .unwrap();
    assert_eq!(old_view["status"], "superseded");

    // Cannot supersede an already-superseded or unknown decision.
    for target in ["d0", "missing"] {
        let mut bad = update(&s.id, s.rev);
        bad.operations = Some(vec![make_decision("d-bad", "Bad", Some(target))]);
        let (field, _) = refused(sessions.update(&state, "alpha", bad, false, stamp(), None));
        assert_eq!(field, "operations[0].decision.supersedes", "{target}");
    }

    // Chain 30 more supersessions on d0-v2 -> oldest superseded beyond 24 are dropped.
    let mut prev = "d0-v2".to_owned();
    for i in 3..=32 {
        let next = format!("d0-v{i}");
        let mut change = update(&s.id, s.rev);
        change.operations = Some(vec![make_decision(&next, &format!("Rev {i}"), Some(&prev))]);
        s = sessions
            .update(&state, "alpha", change, false, stamp(), None)
            .unwrap();
        prev = next;
    }
    let active = s
        .decisions
        .iter()
        .filter(|d| d.superseded_by.is_none())
        .count();
    let superseded = s
        .decisions
        .iter()
        .filter(|d| d.superseded_by.is_some())
        .count();
    assert_eq!(active, SessionCaps::DEFAULT_DECISIONS);
    assert_eq!(superseded, SessionCaps::DEFAULT_INACTIVE_DECISIONS);
    assert!(
        !s.decisions.iter().any(|d| d.id == "d0"),
        "oldest superseded decision should have been evicted"
    );
}

#[test]
fn a_landed_decision_frees_its_place_and_stays_readable() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let mut s = started(&sessions, &state, "c1");
    let decide = |id: &str, files: Vec<&str>| Operation::Decide {
        decision: NewDecision {
            id: Some(id.into()),
            text: format!("Decision {id}"),
            reason: None,
            files: files.into_iter().map(str::to_owned).collect(),
            item: None,
            supersedes: None,
        },
    };
    let land = |id: &str, files: Vec<&str>| Operation::Land {
        id: id.into(),
        files: files.into_iter().map(str::to_owned).collect(),
    };
    for i in 0..SessionCaps::DEFAULT_DECISIONS {
        let mut change = update(&s.id, s.rev);
        let files = if i == 0 {
            vec!["docs/product.md"]
        } else {
            vec![]
        };
        change.operations = Some(vec![decide(&format!("d{i}"), files)]);
        s = sessions
            .update(&state, "alpha", change, false, stamp(), None)
            .unwrap();
    }
    // A decision that names no file cannot land without one.
    let mut bare = update(&s.id, s.rev);
    bare.operations = Some(vec![land("d1", vec![])]);
    let (field, _) = refused(sessions.update(&state, "alpha", bare, false, stamp(), None));
    assert_eq!(field, "operations[0].files");
    for bad in ["../x.md", "/abs.md"] {
        let mut change = update(&s.id, s.rev);
        change.operations = Some(vec![land("d1", vec![bad])]);
        let (field, _) = refused(sessions.update(&state, "alpha", change, false, stamp(), None));
        assert_eq!(field, "operations[0].files[0]", "{bad}");
    }
    // Landing one at the cap frees its place.
    let mut change = update(&s.id, s.rev);
    change.operations = Some(vec![land("d0", vec!["AGENTS.md", "docs/product.md"])]);
    s = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    let landed = s.decisions.iter().find(|d| d.id == "d0").unwrap();
    assert_eq!(landed.files, ["docs/product.md", "AGENTS.md"]);
    assert_eq!(landed.landed.as_ref().unwrap().on, stamp());
    let view = super::api::view_at(&s, None, &[]);
    assert_eq!(view["decisions"][0]["status"], "landed");
    let mut more = update(&s.id, s.rev);
    more.operations = Some(vec![decide("d-next", vec![])]);
    s = sessions
        .update(&state, "alpha", more, false, stamp(), None)
        .unwrap();
    // A landed decision can be neither landed again nor superseded.
    let mut again = update(&s.id, s.rev);
    again.operations = Some(vec![land("d0", vec![])]);
    let (field, _) = refused(sessions.update(&state, "alpha", again, false, stamp(), None));
    assert_eq!(field, "operations[0].id");
    let mut sup = update(&s.id, s.rev);
    sup.operations = Some(vec![Operation::Decide {
        decision: NewDecision {
            id: Some("d0-v2".into()),
            text: "Revised".into(),
            reason: None,
            files: vec![],
            item: None,
            supersedes: Some("d0".into()),
        },
    }]);
    let (field, _) = refused(sessions.update(&state, "alpha", sup, false, stamp(), None));
    assert_eq!(field, "operations[0].decision.supersedes");
    assert_eq!(
        s.decisions.iter().filter(|d| d.counts_toward_cap()).count(),
        SessionCaps::DEFAULT_DECISIONS
    );
}

#[test]
fn claims_replace_same_check_and_increment_runs() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let mut s = started(&sessions, &state, "c1");
    // Fill all 24 distinct claim slots.
    for i in 0..SessionCaps::DEFAULT_CLAIMS {
        let mut c = claim(&format!("check-{i}"), ClaimStatus::Fail);
        c.id = Some(format!("c{i}"));
        let mut change = update(&s.id, s.rev);
        change.operations = Some(vec![Operation::Claim { claim: c }]);
        s = sessions
            .update(&state, "alpha", change, false, stamp(), None)
            .unwrap();
    }
    assert_eq!(s.claims.len(), SessionCaps::DEFAULT_CLAIMS);
    // Distinct 25th check hits cap and names continues_session.
    let mut over = update(&s.id, s.rev);
    over.operations = Some(vec![Operation::Claim {
        claim: claim("check-25", ClaimStatus::Pass),
    }]);
    let (_, reason) = refused(sessions.update(&state, "alpha", over, false, stamp(), None));
    assert!(reason.contains("continues_session"), "{reason}");

    // Re-recording an existing check replaces it in place, increments runs,
    // keeps its id when omitted, and preserves `reverifies`.
    let mut rerun = claim("check-0", ClaimStatus::Pass);
    rerun.reverifies = Some(format!("{}/c0", s.id));
    let mut change = update(&s.id, s.rev);
    change.operations = Some(vec![Operation::Claim { claim: rerun }]);
    let (s, changes, _) = sessions
        .update_detailed(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    assert_eq!(s.claims.len(), SessionCaps::DEFAULT_CLAIMS);
    assert_eq!(s.claims[0].id, "c0");
    assert_eq!(s.claims[0].status, ClaimStatus::Pass);
    assert_eq!(s.claims[0].runs, 2);
    assert_eq!(
        s.claims[0].reverifies.as_deref(),
        Some(format!("{}/c0", s.id).as_str())
    );
    assert!(changes[0].contains("runs: 2"), "{changes:?}");
}

#[test]
fn continuation_hands_over_old_carries_state_and_guards_cas_and_concurrency() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let mut init = Update {
        goal: Some("Long project".into()),
        conversation: Some("conv-1".into()),
        constraints: Some(vec!["no push".into(), "keep API".into()]),
        items: Some(vec![
            NewItem {
                id: Some("done-1".into()),
                text: "Finished step".into(),
                kind: ItemKind::Task,
                state: ItemState::Done,
                depends_on: vec![],
                owner: None,
                blocked_reason: None,
                continues: None,
            },
            NewItem {
                id: Some("doing-1".into()),
                text: "Active step".into(),
                kind: ItemKind::Task,
                state: ItemState::Doing,
                depends_on: vec!["done-1".into()],
                owner: Some("claude".into()),
                blocked_reason: None,
                continues: None,
            },
            NewItem {
                id: Some("todo-1".into()),
                text: "Next step".into(),
                kind: ItemKind::Milestone,
                state: ItemState::Todo,
                depends_on: vec!["doing-1".into(), "deferred-dep".into()],
                owner: None,
                blocked_reason: None,
                continues: None,
            },
            NewItem {
                id: Some("deferred-dep".into()),
                text: "Paused prerequisite".into(),
                kind: ItemKind::Task,
                state: ItemState::Deferred,
                depends_on: vec![],
                owner: None,
                blocked_reason: None,
                continues: None,
            },
        ]),
        ..Default::default()
    };
    let old = sessions.start(&state, "alpha", init, stamp()).unwrap();
    // Record two decisions: one superseded, one active.
    let mut dec = update(&old.id, old.rev);
    dec.operations = Some(vec![
        Operation::Decide {
            decision: NewDecision {
                id: Some("d1".into()),
                text: "Old choice".into(),
                reason: None,
                files: vec![],
                item: None,
                supersedes: None,
            },
        },
        Operation::Decide {
            decision: NewDecision {
                id: Some("d2".into()),
                text: "Final choice".into(),
                reason: Some("better".into()),
                files: vec!["docs/interfaces.md".into()],
                item: Some("doing-1".into()),
                supersedes: Some("d1".into()),
            },
        },
        Operation::Decide {
            decision: NewDecision {
                id: Some("d3".into()),
                text: "Settled in the docs".into(),
                reason: None,
                files: vec!["docs/product.md".into()],
                item: None,
                supersedes: None,
            },
        },
        Operation::Land {
            id: "d3".into(),
            files: vec![],
        },
    ]);
    let old = sessions
        .update(&state, "alpha", dec, false, stamp(), None)
        .unwrap();

    // Concurrent update racing continuation: bump rev to 3 while continuator holds rev 2.
    let stale_rev = old.rev;
    let mut racer = update(&old.id, old.rev);
    racer.goal = Some("Long project updated".into());
    let old = sessions
        .update(&state, "alpha", racer, false, stamp(), None)
        .unwrap();
    assert_eq!(old.rev, 3);

    let cont_stale = Update {
        continues_session: Some(old.id.clone()),
        expected_rev: Some(stale_rev),
        conversation: Some("conv-1".into()),
        ..Default::default()
    };
    assert_eq!(
        sessions.start(&state, "alpha", cont_stale, stamp()),
        Err(Error::Conflict)
    );

    // Continue with current rev 3 (goal omitted -> inherits old goal).
    let cont_ok = Update {
        continues_session: Some(old.id.clone()),
        expected_rev: Some(old.rev),
        conversation: Some("conv-1".into()),
        ..Default::default()
    };
    let next = sessions.start(&state, "alpha", cont_ok, stamp()).unwrap();
    assert_eq!(next.status, "open");
    assert_eq!(next.goal, "Long project updated");
    assert_eq!(next.continues_session.as_deref(), Some(old.id.as_str()));
    assert_eq!(next.constraints, ["no push", "keep API"]);
    let disk: serde_json::Value =
        serde_json::from_str(&state.read("sessions-alpha.json").unwrap().unwrap()).unwrap();
    let stored = disk["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == next.id)
        .unwrap();
    assert!(
        stored["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i.get("text").is_none())
    );
    // Carry open items and their deferred dependency, linked via `continues`.
    assert_eq!(next.items.len(), 3);
    assert_eq!(next.items[0].id, "doing-1");
    assert_eq!(
        next.items[0].continues.as_deref(),
        Some(format!("{}/doing-1", old.id).as_str())
    );
    assert!(next.items[0].depends_on.is_empty());
    assert_eq!(next.items[1].id, "todo-1");
    assert_eq!(next.items[1].depends_on, ["doing-1", "deferred-dep"]);
    assert_eq!(next.items[2].state, ItemState::Deferred);
    // Only active decisions carried (d1 was superseded, d3 landed).
    assert_eq!(next.decisions.len(), 1);
    assert_eq!(next.decisions[0].id, "d2");
    assert_eq!(next.decisions[0].item.as_deref(), Some("doing-1"));

    // Old session is handed over, points to next, and doing-1 returned to todo.
    let old_after = sessions.get(&state, "alpha", &old.id).unwrap();
    assert_eq!(old_after.status, "handover");
    assert_eq!(old_after.rev, 4);
    assert_eq!(old_after.continued_by.as_deref(), Some(next.id.as_str()));
    assert_eq!(
        old_after
            .items
            .iter()
            .find(|i| i.id == "doing-1")
            .unwrap()
            .state,
        ItemState::Todo
    );

    // Replay with old expected_rev=3 fails Conflict; re-continuing with rev=4 fails InvalidTransition.
    init = Update {
        continues_session: Some(old.id.clone()),
        expected_rev: Some(3),
        ..Default::default()
    };
    assert_eq!(
        sessions.start(&state, "alpha", init, stamp()),
        Err(Error::Conflict)
    );
    let twice = Update {
        continues_session: Some(old.id.clone()),
        expected_rev: Some(4),
        ..Default::default()
    };
    assert_eq!(
        sessions.start(&state, "alpha", twice, stamp()),
        Err(Error::InvalidTransition)
    );
    let resume = Update {
        id: Some(old.id.clone()),
        goal: Some(old.goal),
        expected_rev: Some(4),
        ..Default::default()
    };
    assert_eq!(
        sessions.start(&state, "alpha", resume, stamp()),
        Err(Error::InvalidTransition)
    );
    assert!(sessions.candidates(&state, "alpha", &next.id).is_empty());
    sessions.delete(&state, "alpha", &old.id).unwrap();
    assert_eq!(
        sessions.get(&state, "alpha", &next.id).unwrap().items,
        next.items
    );
}

#[test]
fn continuation_and_update_cannot_both_commit_at_the_same_revision() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let old = started(&sessions, &state, "conversation");
    let barrier = std::sync::Barrier::new(2);
    let (continuation, changed) = std::thread::scope(|scope| {
        let start = scope.spawn(|| {
            barrier.wait();
            sessions.start(
                &state,
                "alpha",
                Update {
                    continues_session: Some(old.id.clone()),
                    expected_rev: Some(old.rev),
                    conversation: Some("conversation".into()),
                    ..Default::default()
                },
                stamp(),
            )
        });
        barrier.wait();
        let mut edit = update(&old.id, old.rev);
        edit.goal = Some("Concurrent goal".into());
        let changed = sessions.update(&state, "alpha", edit, false, stamp(), None);
        (start.join().unwrap(), changed)
    });
    let after = sessions.get(&state, "alpha", &old.id).unwrap();
    assert_eq!(after.rev, old.rev + 1);
    match continuation {
        Ok(next) => {
            assert_eq!(changed, Err(Error::InvalidTransition));
            assert_eq!(after.continued_by.as_deref(), Some(next.id.as_str()));
        }
        Err(Error::Conflict) => {
            assert_eq!(changed.unwrap().goal, "Concurrent goal");
            assert!(after.continued_by.is_none());
        }
        unexpected => panic!("unexpected continuation result: {unexpected:?}"),
    }
}

#[test]
fn a_session_without_claims_or_decisions_lists_no_null_fields() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let s = started(&sessions, &state, "c1");
    let mut now = stamp();
    now.worktree = Some("clean".into());
    // Read as sessions.list does when another session has claims.
    let view = super::api::view_at(&s, Some(&now), &[]);
    let object = view.as_object().unwrap();
    assert!(!object.contains_key("claims"), "{view}");
    assert!(!object.contains_key("decisions"), "{view}");
    assert!(view["items"].is_array());
}

#[test]
fn carried_decisions_leave_room_and_stay_bounded() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let decide = |id: String, supersedes: Option<&str>| Operation::Decide {
        decision: NewDecision {
            id: Some(id.clone()),
            text: format!("Decision {id}"),
            reason: None,
            files: vec![],
            item: None,
            supersedes: supersedes.map(str::to_owned),
        },
    };
    let fill = |mut s: Session, prefix: &str| {
        for i in 0..SessionCaps::DEFAULT_DECISIONS {
            let mut change = update(&s.id, s.rev);
            change.operations = Some(vec![decide(format!("{prefix}{i}"), None)]);
            s = sessions
                .update(&state, "alpha", change, false, stamp(), None)
                .unwrap();
        }
        s
    };
    let continue_from = |old: &Session| {
        let next = Update {
            continues_session: Some(old.id.clone()),
            expected_rev: Some(old.rev),
            ..Default::default()
        };
        sessions.start(&state, "alpha", next, stamp()).unwrap()
    };

    // A session at the decision cap continues into one with room to decide.
    let first = fill(started(&sessions, &state, "c1"), "a");
    let second = continue_from(&first);
    assert_eq!(second.decisions.len(), SessionCaps::DEFAULT_DECISIONS);
    assert!(second.decisions.iter().all(|d| d.carried));
    let mut change = update(&second.id, second.rev);
    change.operations = Some(vec![decide("b-first".into(), None)]);
    let reply = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    assert!(
        super::api::cap_warnings(&reply).is_empty(),
        "carried decisions must not count toward the cap"
    );
    let second = sessions.get(&state, "alpha", &second.id).unwrap();

    // The session's own decisions are still capped; superseding a carried
    // decision does not free a place.
    let mut s = second;
    for i in 1..SessionCaps::DEFAULT_DECISIONS {
        let mut change = update(&s.id, s.rev);
        change.operations = Some(vec![decide(format!("b{i}"), None)]);
        s = sessions
            .update(&state, "alpha", change, false, stamp(), None)
            .unwrap();
    }
    let mut over = update(&s.id, s.rev);
    over.operations = Some(vec![decide("b-over".into(), Some("a0"))]);
    let (_, reason) = refused(sessions.update(&state, "alpha", over, false, stamp(), None));
    assert!(reason.contains("continues_session"), "{reason}");
    let mut own = update(&s.id, s.rev);
    own.operations = Some(vec![decide("b1-v2".into(), Some("b1"))]);
    let s = sessions
        .update(&state, "alpha", own, false, stamp(), None)
        .unwrap();

    // A chain of continuations carries at most SessionCaps::DEFAULT_DECISIONS, the most recent.
    let third = continue_from(&s);
    assert_eq!(third.decisions.len(), SessionCaps::DEFAULT_DECISIONS);
    assert!(third.decisions.iter().all(|d| !d.id.starts_with('a')));
    assert!(third.decisions.iter().any(|d| d.id == "b1-v2"));
}

#[test]
fn handover_requires_reconciling_or_carrying_untouched_open_items_after_each_takeover() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let s = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Ship claims".into()),
                conversation: Some("c1".into()),
                items: Some(vec![
                    item("tests", "Run tests", ItemState::Todo, &[]),
                    item("docs", "Update docs", ItemState::Todo, &[]),
                ]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let close = |s: &Session, carry| {
        let mut change = update(&s.id, s.rev);
        change.outcome = Some("handover".into());
        change.carry_open_items = carry;
        sessions.update(&state, "alpha", change, true, stamp(), None)
    };
    let (field, reason) = refused(close(&s, None));
    assert_eq!(field, "items");
    assert!(reason.contains("`tests`") && reason.contains("carry_open_items"));
    assert_eq!(sessions.get(&state, "alpha", &s.id).unwrap(), s);

    let mut change = update(&s.id, s.rev);
    change.operations = Some(vec![Operation::Update {
        id: "tests".into(),
        text: Some("Run the remaining tests".into()),
        kind: None,
        depends_on: None,
        owner: None,
        blocked_reason: None,
    }]);
    let s = sessions
        .update(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    let (_, reason) = refused(close(&s, None));
    assert!(!reason.contains("`tests`"), "{reason}");
    let waiting = close(&s, Some(true)).unwrap();
    assert_eq!(waiting.status, "handover");
    assert_eq!(waiting.items, s.items);

    let taken = sessions
        .start(
            &state,
            "alpha",
            Update {
                id: Some(waiting.id.clone()),
                conversation: Some("c2".into()),
                goal: Some(waiting.goal.clone()),
                expected_rev: Some(waiting.rev),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let (_, reason) = refused(close(&taken, None));
    assert!(reason.contains("`tests`"), "{reason}");
    assert_eq!(close(&taken, Some(true)).unwrap().status, "handover");
}

#[test]
fn continuing_with_max_sessions_one_refuses_without_evicting_open_task_sessions() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let caps = SessionCaps {
        max_sessions: 1,
        ..Default::default()
    };
    let first = sessions
        .start_with_caps(
            &state,
            "alpha",
            Update {
                goal: Some("Initial work".into()),
                conversation: Some("c1".into()),
                items: Some(vec![item(
                    "carry-me",
                    "Inherited item text",
                    ItemState::Todo,
                    &[],
                )]),
                ..Default::default()
            },
            stamp(),
            None,
            caps,
        )
        .unwrap();
    let error = sessions
        .start_with_caps(
            &state,
            "alpha",
            Update {
                continues_session: Some(first.id.clone()),
                expected_rev: Some(first.rev),
                conversation: Some("c2".into()),
                ..Default::default()
            },
            stamp(),
            None,
            caps,
        )
        .unwrap_err();
    assert!(matches!(
        error,
        Error::InvalidWorkState { field, .. } if field == "max_sessions"
    ));
    let listed = sessions.list(&state, "alpha").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, first.id);
    assert_eq!(listed[0].items.len(), 1);
    assert_eq!(listed[0].items[0].text, "Inherited item text");
}

#[test]
fn operator_abandon_uses_daemon_outcome_and_preserves_the_record() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Abandoned implementation".into()),
                items: Some(vec![item("implement", "Implement", ItemState::Doing, &[])]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let with_evidence = sessions
        .update(
            &state,
            "alpha",
            Update {
                id: Some(started.id.clone()),
                expected_rev: Some(started.rev),
                operations: Some(vec![
                    Operation::Claim {
                        claim: NewClaim {
                            id: Some("unit".into()),
                            check: "cargo test".into(),
                            status: ClaimStatus::Pass,
                            reason: None,
                            item: None,
                            scope: None,
                            reverifies: None,
                            ran_on: None,
                        },
                    },
                    Operation::Decide {
                        decision: NewDecision {
                            id: Some("scope".into()),
                            text: "Keep the existing scope".into(),
                            reason: None,
                            files: vec![],
                            item: None,
                            supersedes: None,
                        },
                    },
                ]),
                ..Default::default()
            },
            false,
            stamp(),
            None,
        )
        .unwrap();
    let mut persisted = with_evidence.clone();
    persisted.updated_ms = 0;
    state
        .write(
            "sessions-alpha.json",
            &serde_json::to_vec(&json!({"format":2,"sessions":[persisted]})).unwrap(),
        )
        .unwrap();

    assert_eq!(
        sessions.abandon(
            &state,
            "alpha",
            Abandon {
                id: started.id.clone(),
                expected_rev: 1,
                reason: "stale revision".into(),
            },
            stamp(),
            None
        ),
        Err(Error::Conflict)
    );
    let abandoned = sessions
        .abandon(
            &state,
            "alpha",
            Abandon {
                id: started.id.clone(),
                expected_rev: with_evidence.rev,
                reason: "Agent left without handing over".into(),
            },
            stamp(),
            Some(Attached::default()),
        )
        .unwrap();
    assert_eq!(abandoned.status, "handover");
    assert_eq!(abandoned.items[0].state, ItemState::Todo);
    assert_eq!(abandoned.claims.len(), 1);
    assert_eq!(abandoned.decisions.len(), 1);
    let record = abandoned.abandoned.as_ref().unwrap();
    assert_eq!(record.by, "operator");
    assert_eq!(record.reason, "Agent left without handing over");
    assert!(record.at_ms > 0);
    assert!(abandoned.attached.is_some());
    let reread = sessions.get(&state, "alpha", &started.id).unwrap();
    assert_eq!(reread, abandoned);
    let abandoned_task = sessions.task(&state, "alpha", &abandoned.task_id).unwrap();
    assert_eq!(abandoned_task.status, TaskStatus::Abandoned);
    assert_eq!(
        abandoned_task.closed_reason.as_deref(),
        Some("Agent left without handing over")
    );

    let finished = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Abandoned deferred work".into()),
                items: Some(vec![item("later", "Later", ItemState::Deferred, &[])]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let mut old = finished.clone();
    old.updated_ms = 0;
    let all = vec![reread, old];
    state
        .write(
            "sessions-alpha.json",
            &serde_json::to_vec(&json!({"format":2,"sessions":all})).unwrap(),
        )
        .unwrap();
    let closed = sessions
        .abandon(
            &state,
            "alpha",
            Abandon {
                id: finished.id.clone(),
                expected_rev: finished.rev,
                reason: "No active work remains".into(),
            },
            stamp(),
            None,
        )
        .unwrap();
    assert_eq!(closed.status, "closed");
    assert!(closed.closed_ms.is_some());
    assert!(closed.closed_on.is_some());

    assert!(!started.is_stale_at(started.updated_ms + STALE_MS));
    assert!(started.is_stale_at(started.updated_ms + STALE_MS + 1));
    assert_eq!(
        sessions.abandon(
            &state,
            "alpha",
            Abandon {
                id: started.id.clone(),
                expected_rev: abandoned.rev,
                reason: "not stale now".into(),
            },
            stamp(),
            None
        ),
        Err(Error::InvalidTransition)
    );
}

#[test]
fn activity_stats_link_session_evidence_and_use_nearest_rank_percentiles() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let first = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("First measured Task".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let second = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Second measured Task".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let by_task = BTreeMap::from([
        (
            first.task_id.clone(),
            crate::evidence::TaskActivity {
                calls: 1,
                response_bytes: 100,
            },
        ),
        (
            second.task_id.clone(),
            crate::evidence::TaskActivity {
                calls: 5,
                response_bytes: 500,
            },
        ),
    ]);
    let by_session = BTreeMap::from([(
        first.id.clone(),
        crate::evidence::TaskActivity {
            calls: 2,
            response_bytes: 200,
        },
    )]);
    let stats = sessions
        .activity_stats(&state, "alpha", 0, &by_task, &by_session)
        .unwrap();
    let short = stats.workloads.short_single_session;
    assert_eq!(short.tasks, 2);
    assert_eq!(short.sessions, 2);
    assert_eq!(short.delivered_bytes, 800);
    assert_eq!((short.calls_p50, short.calls_p90), (3, 5));
    assert_eq!(
        (short.delivered_bytes_p50, short.delivered_bytes_p90),
        (300, 500)
    );
    assert_eq!(short.sessions_with_client_usage, 0);
    assert_eq!(stats.coverage.total_sessions, 2);
    assert_eq!(stats.coverage.sessions_with_client_usage, 0);
    assert_eq!(stats.coverage.sessions_linked_to_task, 2);

    let empty = sessions
        .activity_stats(&state, "alpha", u64::MAX, &by_task, &by_session)
        .unwrap();
    assert_eq!(empty.workloads.short_single_session.calls_p50, 0);
    assert_eq!(empty.workloads.short_single_session.delivered_bytes_p90, 0);
    assert_eq!(empty.coverage.total_sessions, 0);
}

fn v2_session(id: &str, goal: &str, status: &str, started_ms: u64, updated_ms: u64) -> Session {
    Session {
        id: id.into(),
        task_id: String::new(),
        agent: Some("agent-a".into()),
        conversation: None,
        status: status.into(),
        started_ms,
        updated_ms,
        closed_ms: (status == "closed").then_some(updated_ms),
        goal: goal.into(),
        items: vec![],
        summary: None,
        rev: 1,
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
        delegated_by: None,
        client_usage: None,
    }
}

#[test]
fn v2_migration_groups_chains_and_preserves_a_private_exact_backup() {
    let (_dir, state) = state();
    let mut root = v2_session("root", "Root goal", "handover", 1, 2);
    root.constraints = vec!["root constraint".into(), "shared".into()];
    root.continued_by = Some("next".into());
    let mut next = v2_session("next", "Next goal", "open", 3, 4);
    next.constraints = vec!["next constraint".into(), "shared".into()];
    next.continues_session = Some("root".into());
    let unlinked = v2_session("single", "Single goal", "closed", 5, 6);
    let original = serde_json::to_vec(&json!({
        "format": 2,
        "sessions": [root, next, unlinked]
    }))
    .unwrap();
    state.write("sessions-alpha.json", &original).unwrap();

    let listed = Sessions::new().list(&state, "alpha").unwrap();
    let tasks = Sessions::new().tasks(&state, "alpha").unwrap();
    assert_eq!(listed.len(), 3);
    assert_eq!(tasks.len(), 2);
    let chain = tasks.iter().find(|task| task.goal == "Root goal").unwrap();
    assert_eq!(chain.status, TaskStatus::Open);
    assert!(chain.implicit);
    assert_eq!(
        chain
            .constraints
            .iter()
            .map(|constraint| constraint.text.as_str())
            .collect::<std::collections::HashSet<_>>(),
        std::collections::HashSet::from(["root constraint", "next constraint", "shared"])
    );
    let chain_task = listed
        .iter()
        .find(|session| session.id == "root")
        .unwrap()
        .task_id
        .clone();
    assert_eq!(chain_task, chain.id);
    assert!(
        listed
            .iter()
            .find(|session| session.id == "next")
            .is_some_and(|session| session.task_id == chain_task)
    );
    assert!(
        listed
            .iter()
            .find(|session| session.id == "single")
            .is_some_and(|session| session.task_id != chain_task)
    );
    let migrated: Value =
        serde_json::from_str(&state.read("sessions-alpha.json").unwrap().unwrap()).unwrap();
    assert_eq!(migrated["format"], 3);
    assert!(migrated["tasks"].is_array());
    assert!(migrated["archived_tasks"].is_array());
    assert_eq!(
        std::fs::read(state.path().join("sessions-alpha.v2.bak")).unwrap(),
        original
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(state.path().join("sessions-alpha.v2.bak"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}

#[test]
fn v2_migration_never_overwrites_an_existing_backup() {
    let (_dir, state) = state();
    state.write("sessions-alpha.v2.bak", b"keep me").unwrap();
    let original = serde_json::to_vec(&json!({
        "format": 2,
        "sessions": [v2_session("only", "Only", "open", 1, 1)]
    }))
    .unwrap();
    state.write("sessions-alpha.json", &original).unwrap();
    Sessions::new().list(&state, "alpha").unwrap();
    assert_eq!(
        std::fs::read(state.path().join("sessions-alpha.v2.bak")).unwrap(),
        b"keep me"
    );
    let stamped = std::fs::read_dir(state.path())
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("sessions-alpha.v2.bak-"))
        })
        .expect("a timestamped backup");
    assert_eq!(std::fs::read(stamped).unwrap(), original);
}

#[test]
fn migration_fault_before_rename_leaves_original_v2_untouched() {
    let (_dir, state) = state();
    let source = v2_session("only", "Only", "open", 1, 1);
    let original = serde_json::to_vec(&json!({"format":2,"sessions":[source.clone()]})).unwrap();
    state.write("sessions-alpha.json", &original).unwrap();
    let migrated = migrate_v2(vec![source]).unwrap();
    assert_eq!(
        persist_migration(
            &state,
            "alpha",
            std::str::from_utf8(&original).unwrap(),
            &migrated,
            || Err(Error::Unavailable),
        ),
        Err(Error::Unavailable)
    );
    assert_eq!(
        std::fs::read(state.path().join("sessions-alpha.json")).unwrap(),
        original
    );
    assert!(
        !std::fs::read_dir(state.path())
            .unwrap()
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
    );
}

#[test]
fn invalid_v2_is_not_migrated_or_backed_up() {
    let (_dir, state) = state();
    let mut invalid = v2_session("bad", "", "open", 1, 1);
    invalid.goal.clear();
    let original = serde_json::to_vec(&json!({"format":2,"sessions":[invalid]})).unwrap();
    state.write("sessions-alpha.json", &original).unwrap();
    assert_eq!(
        Sessions::new().list(&state, "alpha"),
        Err(Error::Unavailable)
    );
    assert_eq!(
        std::fs::read(state.path().join("sessions-alpha.json")).unwrap(),
        original
    );
    assert!(!state.path().join("sessions-alpha.v2.bak").exists());
}

#[test]
fn implicit_task_finishes_in_start_and_one_close_with_acknowledgement() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Two call task".into()),
                constraints: Some(vec!["do not push".into()]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let task = sessions.task(&state, "alpha", &started.task_id).unwrap();
    assert!(task.implicit);
    assert_eq!(task.status, TaskStatus::Open);
    assert_eq!(task.constraints[0].state, ConstraintState::Recorded);

    let mut close = update(&started.id, started.rev);
    close.operations = Some(vec![Operation::AckConstraint {
        text: "do not push".into(),
    }]);
    let closed = sessions
        .update(&state, "alpha", close, true, stamp(), None)
        .unwrap();
    assert_eq!(closed.status, "closed");
    let task = sessions.task(&state, "alpha", &started.task_id).unwrap();
    assert_eq!(task.status, TaskStatus::Done);
    assert!(task.closed_ms.is_some());
    assert_eq!(task.constraints[0].state, ConstraintState::Acknowledged);
    assert_eq!(
        super::api::task_view(&task)["constraints"][0]["level"],
        "reported"
    );
}

#[test]
fn task_id_relays_constraints_and_handover_keeps_the_task_open() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let first = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Relay work".into()),
                constraints: Some(vec!["keep scope".into()]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let handed = handed_over(&sessions, &state, &first);
    assert_eq!(
        sessions
            .task(&state, "alpha", &first.task_id)
            .unwrap()
            .status,
        TaskStatus::Open
    );
    let relay = sessions
        .start(
            &state,
            "alpha",
            Update {
                task_id: Some(first.task_id.clone()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    assert_eq!(relay.task_id, first.task_id);
    assert_eq!(relay.goal, "Relay work");
    assert_eq!(relay.constraints, ["keep scope"]);
    sessions
        .update(
            &state,
            "alpha",
            update(&relay.id, relay.rev),
            true,
            stamp(),
            None,
        )
        .unwrap();
    assert_eq!(
        sessions
            .task(&state, "alpha", &first.task_id)
            .unwrap()
            .status,
        TaskStatus::Done
    );
    assert_eq!(handed.status, "handover");
}

#[test]
fn acknowledgement_is_idempotent_and_never_becomes_supported_evidence() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let started = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Acknowledge".into()),
                constraints: Some(vec!["keep CAS".into()]),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let mut change = update(&started.id, started.rev);
    change.client = Some("agent-a 1.0".into());
    change.operations = Some(vec![
        Operation::AckConstraint {
            text: "keep CAS".into(),
        },
        Operation::AckConstraint {
            text: "keep CAS".into(),
        },
    ]);
    let (_, changes, warnings) = sessions
        .update_detailed(&state, "alpha", change, false, stamp(), None)
        .unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(warnings.len(), 1);
    let task = sessions.task(&state, "alpha", &started.task_id).unwrap();
    assert_eq!(task.constraints[0].state, ConstraintState::Acknowledged);
    assert_eq!(
        task.constraints[0].acknowledged_by.as_deref(),
        Some("agent-a 1.0")
    );
    assert!(task.constraints[0].acknowledged_at_ms.is_some());

    let mut close = update(&started.id, started.rev + 1);
    close.operations = Some(vec![Operation::AckConstraint {
        text: "keep CAS".into(),
    }]);
    sessions
        .update(&state, "alpha", close, true, stamp(), None)
        .unwrap();
    let task = sessions.task(&state, "alpha", &started.task_id).unwrap();
    assert_eq!(task.constraints[0].state, ConstraintState::Acknowledged);
    assert_ne!(
        task.constraints[0].state,
        ConstraintState::SupportedByEvidence
    );
    assert_eq!(
        super::api::task_view(&task)["constraints"][0]["level"],
        "reported"
    );
}

#[test]
fn multiple_open_sessions_delay_implicit_task_completion() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let first = sessions
        .start(
            &state,
            "alpha",
            Update {
                goal: Some("Parallel relay".into()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    let second = sessions
        .start(
            &state,
            "alpha",
            Update {
                task_id: Some(first.task_id.clone()),
                ..Default::default()
            },
            stamp(),
        )
        .unwrap();
    sessions
        .update(
            &state,
            "alpha",
            update(&first.id, first.rev),
            true,
            stamp(),
            None,
        )
        .unwrap();
    assert_eq!(
        sessions
            .task(&state, "alpha", &first.task_id)
            .unwrap()
            .status,
        TaskStatus::Open
    );
    sessions
        .update(
            &state,
            "alpha",
            update(&second.id, second.rev),
            true,
            stamp(),
            None,
        )
        .unwrap();
    assert_eq!(
        sessions
            .task(&state, "alpha", &first.task_id)
            .unwrap()
            .status,
        TaskStatus::Done
    );
}

#[test]
fn completed_tasks_compact_into_a_bounded_archive() {
    let (_dir, state) = state();
    let sessions = Sessions::new();
    let caps = SessionCaps {
        max_sessions: 1,
        ..Default::default()
    };
    for index in 0..105 {
        let started = sessions
            .start_with_caps(
                &state,
                "alpha",
                Update {
                    goal: Some(format!("Task {index}")),
                    ..Default::default()
                },
                stamp(),
                None,
                caps,
            )
            .unwrap();
        sessions
            .update_detailed_with_caps(
                &state,
                "alpha",
                update(&started.id, started.rev),
                true,
                stamp(),
                || None,
                caps,
                &mut Default::default(),
            )
            .unwrap();
    }
    let current = sessions
        .start_with_caps(
            &state,
            "alpha",
            Update {
                goal: Some("Active".into()),
                ..Default::default()
            },
            stamp(),
            None,
            caps,
        )
        .unwrap();
    let raw: Value =
        serde_json::from_str(&state.read("sessions-alpha.json").unwrap().unwrap()).unwrap();
    assert_eq!(raw["format"], 3);
    assert_eq!(raw["archived_tasks"].as_array().unwrap().len(), 100);
    assert_eq!(raw["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(raw["sessions"][0]["id"], current.id);
    assert!(
        raw["archived_tasks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|task| { task["session_count"] == 1 && task["status"] == "done" })
    );

    let history = |since| {
        sessions
            .activity_stats(
                &state,
                "alpha",
                since,
                &Default::default(),
                &Default::default(),
            )
            .unwrap()
            .history
    };
    assert_eq!(history(0).retained_tasks, 1);
    assert_eq!(history(0).archived_tasks, 100);
    assert_eq!(history(u64::MAX).archived_tasks, 0);

    let mut file: FileV3 = serde_json::from_value(raw).unwrap();
    let view = super::api::history_view(&file);
    let tasks = view["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 101);
    assert_eq!(tasks[0]["detail"], "retained");
    assert_eq!(tasks[0]["sessions"][0]["rule_checks"], Value::Null);
    assert!(tasks[1..].iter().all(|t| t["detail"] == "summary_only"
        && t["sessions"].is_null()
        && t["constraint_states"].is_null()));
    assert!(!view.to_string().contains("Active"));
    let mut expected = file.clone();
    expected.archived_tasks.truncate(98);
    let bytes = serde_json::to_vec(&expected).unwrap();
    use super::store::encode_within_limit;
    assert!(encode_within_limit(&mut file, 1).unwrap().is_none());
    assert_eq!(file.archived_tasks.len(), 100);
    assert_eq!(
        encode_within_limit(&mut file, bytes.len())
            .unwrap()
            .unwrap(),
        bytes
    );
    assert_eq!(file, expected);
    expected.archived_tasks.clear();
    let limit = serde_json::to_vec(&expected).unwrap().len();
    assert_eq!(
        encode_within_limit(&mut file, limit)
            .unwrap()
            .unwrap()
            .len(),
        limit
    );
    assert_eq!(file, expected);
}
