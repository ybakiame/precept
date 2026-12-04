//! Achieved levels across a handover, through a real daemon and IPC: an
//! agent's claims stay `reported` and stamped with the commit they ran on;
//! the daemon attaches what it observed, enforced and verified at close; a
//! handed-over session waits for pickup until another agent takes it over;
//! the briefing context says how to record work; Assess and the Handoff
//! carry each level separately.
#[allow(dead_code)]
mod support;
use serde_json::{Value, json};
use std::fs;
use support::*;

fn git(root: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "-c",
            "user.name=Synthetic",
            "-c",
            "user.email=synthetic@example.invalid",
        ])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(args)
        .output()
        .expect("git is installed");
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn claims_handover_takeover_assess_and_handoff_keep_levels_apart() {
    let f = Fixture::created();
    let root = f.temp.path().join("alpha");
    git(&root, &["init", "-q"]);
    // A committed rule with a check Precept can run at close.
    fs::create_dir_all(root.join(".precept/rules")).unwrap();
    fs::write(
        root.join(".precept/rules/docs.md"),
        "+++\nkey = \"docs\"\nenforcement = \"verify\"\n[[check]]\nfile = \"AGENTS.md\"\ncontains = \"Synthetic\"\n+++\nKeep AGENTS.md.\n",
    )
    .unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "synthetic"]);
    let first = git(&root, &["rev-parse", "HEAD"]);
    let b = f.daemon.enable();
    f.register(&b, "alpha");
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params);
    // Before agents may record work, the context says nothing about it.
    let context = call("context.get", json!({"conversation":"conv-a"})).unwrap();
    assert_eq!(context["work_hint"]["may_record"], false);
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let context = call("context.get", json!({"conversation":"conv-a"})).unwrap();
    assert_eq!(context["work_hint"]["may_record"], true);
    assert!(context["work_hint"]["conversation_session"].is_null());

    let s = call(
        "session.start",
        json!({"goal":"Ship claims","conversation":"conv-a","client":"agent-a 1.0",
            "items":[{"id":"tests","text":"Run tests"}],"constraints":["do not push"]}),
    )
    .unwrap();
    let id = s["id"].as_str().unwrap().to_owned();
    let context = call("context.get", json!({"conversation":"conv-a"})).unwrap();
    assert_eq!(
        context["work_hint"]["conversation_session"]["id"],
        id.as_str()
    );
    // A claim, as it happens: reported, stamped with this commit and a clean worktree.
    call(
        "session.update",
        json!({"id":id,"expected_rev":1,"client":"agent-a 1.0","operations":[
            {"op":"claim","claim":{"id":"unit","check":"cargo test","status":"PASS","item":"tests"}}
        ]}),
    )
    .unwrap();
    // Updates answer only what changed; the claim is read from the session.
    let s = call("session.get", json!({"id":id})).unwrap();
    let c = &s["claims"][0];
    assert_eq!(
        (c["level"].as_str(), c["currency"].as_str()),
        (Some("reported"), Some("current"))
    );
    assert_eq!(c["on"]["head"], first.as_str());
    assert_eq!(c["on"]["worktree"], "clean");
    // An agent cannot hand in a level.
    assert!(
        call(
            "session.update",
            json!({"id":id,"expected_rev":2,"operations":[
                {"op":"claim","claim":{"check":"x","status":"PASS","level":"verified"}}
            ]}),
        )
        .is_err()
    );
    // Hand over: the daemon attaches the rule check it ran itself.
    let h = call(
        "session.close",
        json!({"id":id,"expected_rev":2,"outcome":"handover","claims":[
            {"check":"windows acceptance","status":"NOT_RUN","reason":"no Windows host"}
        ]}),
    )
    .unwrap();
    assert_eq!(h["status"], "handover");
    assert_eq!(h["attached"]["verified"][0]["rule"], "docs");
    assert_eq!(h["attached"]["verified"][0]["status"], "verified");
    assert!(
        h["attached"]["observed"]["session"].as_u64().unwrap_or(0) >= 1,
        "{h}"
    );
    // A new commit: the claim is historical now.
    fs::write(root.join("AGENTS.md"), "Synthetic contract, revised.\n").unwrap();
    git(&root, &["commit", "-q", "-am", "revise"]);
    // Another conversation is pointed at the session waiting for pickup.
    let context = call("context.get", json!({"conversation":"conv-b"})).unwrap();
    assert_eq!(context["work_hint"]["waiting"][0]["id"], id.as_str());
    let levels = &context["work_sessions"][0]["levels"];
    assert_eq!(levels["reported"]["PASS"], 1);
    assert_eq!(levels["historical"], true);
    let fresh = call(
        "session.start",
        json!({"goal":"Something","conversation":"conv-b"}),
    )
    .unwrap();
    assert_eq!(fresh["candidates"][0]["id"], id.as_str());
    let taken = call(
        "session.start",
        json!({"goal":"Ship claims","id":id,"expected_rev":h["rev"],"client":"agent-b 2.0"}),
    )
    .unwrap();
    assert_eq!(taken["status"], "open");
    assert_eq!(taken["takeovers"][0]["from"], "handover");
    assert_eq!(taken["takeovers"][0]["by"], "agent-b 2.0");
    assert_eq!(taken["claims"][0]["currency"], "moved");

    // Assess: by commit, each level on its own.
    let assess = f
        .daemon
        .control("assess.get", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(assess["chain"]["ok"], true);
    let at_first = assess["revisions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["head"] == first.as_str())
        .unwrap()
        .clone();
    assert_eq!(at_first["reported"]["PASS"], 1);
    assert_eq!(at_first["reported"]["NOT_RUN"], 1);
    assert_eq!(at_first["verified"]["passing"], 1);
    assert_eq!(at_first["current"], false);
    assert_eq!(assess["unknown"]["not_run"][0]["reason"], "no Windows host");
    assert_eq!(assess["unknown"]["historical_claims"], 2);
    assert_eq!(
        f.daemon
            .call(&agent, "assess.get", json!({"project":"alpha"})),
        Err(precept_ipc::Error::Unauthorized)
    );

    // The Handoff keeps each level and the constraints.
    f.daemon
        .call(
            &f.daemon.credential("operator-write.cap"),
            "sessions.handoff",
            json!({"project":"alpha","id":id,"task_id":"claims"}),
        )
        .unwrap();
    let handoff = call("handoff.get", json!({"task_id":"claims"})).unwrap();
    assert!(
        handoff["next_action"]
            .as_str()
            .unwrap()
            .contains("Constraints:\n- do not push")
    );
    let levels: Vec<&str> = handoff["validation"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["level"].as_str().unwrap())
        .collect();
    assert_eq!(levels, ["reported", "reported", "verified", "observed"]);
    assert_eq!(handoff["validation"][0]["head"], first.as_str());
}
