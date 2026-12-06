//! Configurable work-session caps through a real daemon and CLI:
//! defaults, Operator-only authority, validation bounds, persistence across
//! restart, raising caps, lowering caps while keeping existing sessions
//! readable, and resetting to defaults.
#[allow(dead_code)] // Shared harness; this suite uses part of it.
mod support;
use precept_core::operator::SessionCaps;
use precept_ipc::Error;
use serde_json::{Value, json};
use support::*;

fn cli(f: &Fixture, args: &[&str]) -> (bool, Value) {
    let output = std::process::Command::new(exe("precept"))
        .arg("--runtime-dir")
        .arg(&f.daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&f.daemon.location.endpoint)
        .args(args)
        .output()
        .unwrap();
    assert!(output.stderr.is_empty(), "CLI errors stay on stdout");
    (
        output.status.success(),
        serde_json::from_slice(&output.stdout).expect("CLI JSON"),
    )
}

#[test]
fn session_caps_enforce_authority_bounds_persistence_and_lowering_semantics() {
    let mut f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name": "alpha", "enabled": true}))
        .unwrap();

    // 1. Default settings.get returns SessionCaps::default().
    let settings = f.daemon.control("settings.get", json!({})).unwrap();
    let defaults: SessionCaps = serde_json::from_value(settings["session_caps"].clone()).unwrap();
    assert_eq!(defaults, SessionCaps::default());

    // 2. Agent capability cannot call settings.session_caps.
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon
            .call(&agent, "settings.session_caps", json!({"max_claims": 30})),
        Err(Error::Unauthorized)
    );

    // 3. Malformed and out-of-range requests are refused with InvalidRequest.
    for bad in [
        json!({}),
        json!({"max_claims": 30, "unknown": 1}),
        json!({"max_sessions": 0}),
        json!({"max_sessions": 201}),
        json!({"max_items": 0}),
        json!({"max_items": 201}),
        json!({"max_claims": 0}),
        json!({"max_claims": 201}),
        json!({"max_constraints": 0}),
        json!({"max_constraints": 65}),
        json!({"max_takeovers": 0}),
        json!({"max_takeovers": 65}),
        json!({"max_decisions": 0}),
        json!({"max_decisions": 201}),
        json!({"max_inactive_decisions": 201}),
    ] {
        assert_eq!(
            f.daemon.control("settings.session_caps", bad.clone()),
            Err(Error::InvalidRequest),
            "expected InvalidRequest for {bad}"
        );
    }

    // 4. Raising caps persists via settings.get and across daemon restart.
    let raised = SessionCaps {
        max_sessions: 25,
        max_items: 40,
        max_claims: 30,
        max_constraints: 12,
        max_takeovers: 20,
        max_decisions: 30,
        max_inactive_decisions: 30,
    };
    let updated = f
        .daemon
        .control(
            "settings.session_caps",
            serde_json::to_value(raised).unwrap(),
        )
        .unwrap();
    assert_eq!(
        serde_json::from_value::<SessionCaps>(updated["session_caps"].clone()).unwrap(),
        raised
    );

    f.restart("run-b");
    let after_restart = f.daemon.control("settings.get", json!({})).unwrap();
    assert_eq!(
        serde_json::from_value::<SessionCaps>(after_restart["session_caps"].clone()).unwrap(),
        raised
    );

    // Agent can now exceed the old defaults (26 claims, 26 decisions, 10 constraints).
    let agent = f.daemon.credential("agent-alpha.cap");
    let constraints: Vec<String> = (0..10).map(|i| format!("Constraint {i}")).collect();
    let mut s = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({
                "goal": "Exercise raised session caps",
                "conversation": "conv-caps",
                "constraints": constraints,
                "items": [
                    {"id": "t1", "text": "Item 1", "state": "todo"},
                    {"id": "t2", "text": "Item 2", "state": "todo"},
                    {"id": "t3", "text": "Item 3", "state": "todo"},
                ]
            }),
        )
        .unwrap();
    let sid = s["id"].as_str().unwrap().to_owned();
    assert_eq!(s["constraints"].as_array().unwrap().len(), 10);

    let claim_ops: Vec<Value> = (0..26)
        .map(|i| json!({"op": "claim", "claim": {"id": format!("c{i}"), "check": format!("check-{i}"), "status": "PASS"}}))
        .collect();
    let reply = f
        .daemon
        .call(
            &agent,
            "session.update",
            json!({
                "id": sid,
                "expected_rev": s["rev"],
                "operations": claim_ops
            }),
        )
        .unwrap();
    let decision_ops: Vec<Value> = (0..26)
        .map(|i| json!({"op": "decide", "decision": {"id": format!("d{i}"), "text": format!("Decision {i}"), "files": ["docs/product.md"]}}))
        .collect();
    let reply = f
        .daemon
        .call(
            &agent,
            "session.update",
            json!({
                "id": sid,
                "expected_rev": reply["rev"],
                "operations": decision_ops
            }),
        )
        .unwrap();
    s = f
        .daemon
        .call(&agent, "session.get", json!({"id": sid}))
        .unwrap();
    assert_eq!(s["claims"].as_array().unwrap().len(), 26);
    assert_eq!(s["decisions"].as_array().unwrap().len(), 26);
    assert_eq!(reply["rev"], 3);

    // 5. Lowering caps keeps existing sessions readable, allows updating existing
    //    items / re-recording an existing check / landing or superseding decisions,
    //    and refuses new additions beyond the lower cap.
    let lowered = json!({
        "max_sessions": 2,
        "max_items": 2,
        "max_claims": 2,
        "max_constraints": 2,
        "max_decisions": 2,
        "max_inactive_decisions": 1,
    });
    f.daemon.control("settings.session_caps", lowered).unwrap();

    let fetched = f
        .daemon
        .call(&agent, "session.get", json!({"id": sid}))
        .unwrap();
    assert_eq!(fetched["items"].as_array().unwrap().len(), 3);
    assert_eq!(fetched["claims"].as_array().unwrap().len(), 26);
    assert_eq!(fetched["decisions"].as_array().unwrap().len(), 26);
    assert_eq!(fetched["constraints"].as_array().unwrap().len(), 10);

    let listed = f
        .daemon
        .control("sessions.list", json!({"project": "alpha"}))
        .unwrap();
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 1);

    // Updating an existing item, re-recording an existing check, and superseding an
    // existing active decision succeed even though counts exceed the lowered caps.
    let mut rev = fetched["rev"].as_u64().unwrap();
    let existing_ok = f
        .daemon
        .call(
            &agent,
            "session.update",
            json!({
                "id": sid,
                "expected_rev": rev,
                "operations": [
                    {"op": "update", "id": "t1", "text": "Updated item 1"},
                    {"op": "claim", "claim": {"check": "check-0", "status": "PASS"}},
                    {"op": "decide", "decision": {"id": "d0-v2", "text": "Revised d0", "supersedes": "d0"}}
                ]
            }),
        )
        .unwrap();
    rev = existing_ok["rev"].as_u64().unwrap();

    // Landing an active decision also works above the lowered cap.
    let land_ok = f
        .daemon
        .call(
            &agent,
            "session.update",
            json!({
                "id": sid,
                "expected_rev": rev,
                "operations": [{"op": "land", "id": "d1", "files": ["docs/product.md"]}]
            }),
        )
        .unwrap();
    rev = land_ok["rev"].as_u64().unwrap();

    // New additions beyond the lowered caps are refused with InvalidWorkState naming "at most 2".
    for (op, expected_field) in [
        (
            json!({"op": "add", "item": {"id": "t4", "text": "Item 4"}}),
            "operations[0]",
        ),
        (
            json!({"op": "claim", "claim": {"id": "c-new", "check": "check-new", "status": "PASS"}}),
            "operations[0].claim",
        ),
        (
            json!({"op": "constrain", "text": "Extra constraint"}),
            "operations[0]",
        ),
        (
            json!({"op": "decide", "decision": {"id": "d-new", "text": "New decision"}}),
            "operations[0].decision",
        ),
    ] {
        let err = f
            .daemon
            .call(
                &agent,
                "session.update",
                json!({
                    "id": sid,
                    "expected_rev": rev,
                    "operations": [op]
                }),
            )
            .unwrap_err();
        match err {
            Error::InvalidWorkState { field, reason } => {
                assert_eq!(field, expected_field);
                assert!(
                    reason.contains("at most 2"),
                    "expected cap of 2 in error reason, got: {reason}"
                );
            }
            other => panic!("expected InvalidWorkState, got {other:?}"),
        }
    }

    // 6. Reset via IPC restores defaults.
    let reset = f
        .daemon
        .control("settings.session_caps", json!({"reset": true}))
        .unwrap();
    assert_eq!(
        serde_json::from_value::<SessionCaps>(reset["session_caps"].clone()).unwrap(),
        SessionCaps::default()
    );

    // 7. CLI read, partial update, and reset work against the real daemon.
    let (ok, read_cli) = cli(&f, &["settings", "session-caps"]);
    assert!(ok, "{read_cli}");
    assert_eq!(
        serde_json::from_value::<SessionCaps>(read_cli["session_caps"].clone()).unwrap(),
        SessionCaps::default()
    );

    let (ok, partial_cli) = cli(
        &f,
        &[
            "settings",
            "session-caps",
            "--claims",
            "30",
            "--decisions",
            "30",
        ],
    );
    assert!(ok, "{partial_cli}");
    let partial_caps: SessionCaps =
        serde_json::from_value(partial_cli["session_caps"].clone()).unwrap();
    assert_eq!(
        partial_caps,
        SessionCaps {
            max_claims: 30,
            max_decisions: 30,
            ..SessionCaps::default()
        }
    );

    let (ok, reset_cli) = cli(&f, &["settings", "session-caps", "--reset"]);
    assert!(ok, "{reset_cli}");
    assert_eq!(
        serde_json::from_value::<SessionCaps>(reset_cli["session_caps"].clone()).unwrap(),
        SessionCaps::default()
    );
}
