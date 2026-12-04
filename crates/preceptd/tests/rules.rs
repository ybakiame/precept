//! The rule model through a real daemon: applies_to narrows delivery only on a
//! definite mismatch, priority decides inside a key, the operator's switch
//! takes a rule out of context and back, and the Profile still verifies after
//! every write.
#[allow(dead_code)] // Shared harness; this suite uses part of it.
mod support;
use precept_core::operator::{AppliesTo, Channel, Enforcement, Origin, RuleOptions};
use precept_ipc::Error;
use precept_write::{Binding, Command, Expected, Scope};
use serde_json::{Value, json};
use support::*;

fn suggest(
    f: &Fixture,
    b: &Binding,
    op: &str,
    scope: Scope,
    key: &str,
    value: &str,
    rule: RuleOptions,
) -> Result<(i64, String), Error> {
    let receipt = f.daemon.mutate(
        b,
        op,
        Command::SuggestPreference {
            scope: scope.clone(),
            key: key.into(),
            value: value.into(),
            tags: vec!["rules".into()],
            origin: Origin::Operator,
            rule,
            expected: Expected::Absent,
        },
    )?;
    let id: i64 = receipt["affected"][0]["record_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let preview = f
        .daemon
        .control("profile.preferences.get", json!({"scope":scope,"id":id}))
        .unwrap();
    Ok((
        id,
        preview["record"]["proposal_digest"]
            .as_str()
            .unwrap()
            .to_owned(),
    ))
}

fn confirm(f: &Fixture, b: &Binding, op: &str, scope: Scope, id: i64, digest: String) {
    f.daemon
        .mutate(
            b,
            op,
            Command::ConfirmPreference {
                id,
                scope,
                proposal_digest: digest,
                channel: Channel::Desktop,
                expected: Expected::Revision(1),
                note: None,
            },
        )
        .unwrap();
}

fn context(f: &Fixture, selector: Value) -> Vec<Value> {
    let agent = f.daemon.credential("agent-alpha.cap");
    f.daemon
        .call(&agent, "context.get", json!({"selector":selector}))
        .unwrap()["preferences"]
        .as_array()
        .unwrap()
        .clone()
}

fn values(prefs: &[Value]) -> Vec<String> {
    prefs
        .iter()
        .map(|p| p["value"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn applies_to_priority_and_the_switch_shape_what_agents_receive() {
    let f = Fixture::created();
    let b = f.daemon.enable();
    f.register(&b, "alpha");
    let alpha = Scope::Project {
        name: "alpha".into(),
    };
    let rust_only = RuleOptions {
        applies_to: AppliesTo {
            languages: vec!["rust".into()],
            ..Default::default()
        },
        ..Default::default()
    };
    // Two project rules for one key: the higher priority wins.
    let (low, d) = suggest(
        &f,
        &b,
        "s1",
        alpha.clone(),
        "style",
        "low",
        RuleOptions::default(),
    )
    .unwrap();
    confirm(&f, &b, "c1", alpha.clone(), low, d);
    let (high, d) = suggest(
        &f,
        &b,
        "s2",
        alpha.clone(),
        "style",
        "high",
        RuleOptions {
            priority: 10,
            enforcement: Enforcement::Verify,
            ..Default::default()
        },
    )
    .unwrap();
    // Confirming a second rule of one key demotes the first (one confirmed per key).
    confirm(&f, &b, "c2", alpha.clone(), high, d);
    let (rust, d) = suggest(&f, &b, "s3", Scope::Global, "fmt", "rustfmt", rust_only).unwrap();
    confirm(&f, &b, "c3", Scope::Global, rust, d);

    let all = context(&f, json!({}));
    assert_eq!(values(&all), ["rustfmt", "high"]);
    let fmt = &all[0];
    assert_eq!(fmt["applies_to"]["languages"], json!(["rust"]));
    assert_eq!(all[1]["priority"], 10);
    assert_eq!(all[1]["enforcement"], "verify");
    // A definite mismatch drops the rule; a match keeps it.
    assert_eq!(values(&context(&f, json!({"language":"python"}))), ["high"]);
    assert_eq!(
        values(&context(&f, json!({"language":"rust"})))[0],
        "rustfmt"
    );

    // The switch: only confirmed rules, revision-checked, out of context and back.
    let rev = |id: i64, scope: &Scope| {
        f.daemon
            .control("profile.preferences.get", json!({"scope":scope,"id":id}))
            .unwrap()["record"]["revision"]
            .as_i64()
            .unwrap()
    };
    let switch = |op: &str, id: i64, scope: Scope, enabled: bool, expected: i64| {
        f.daemon.mutate(
            &b,
            op,
            Command::SetPreferenceEnabled {
                id,
                scope,
                enabled,
                channel: Channel::Desktop,
                expected: Expected::Revision(expected),
            },
        )
    };
    let r = rev(rust, &Scope::Global);
    assert_eq!(
        switch("off-stale", rust, Scope::Global, false, r + 1).err(),
        Some(Error::Conflict)
    );
    switch("off", rust, Scope::Global, false, r).unwrap();
    let record = f
        .daemon
        .control(
            "profile.preferences.get",
            json!({"scope":Scope::Global,"id":rust}),
        )
        .unwrap();
    assert_eq!(record["record"]["enabled"], false);
    // Explain says why: switched off, outranked or demoted, never guessed.
    let explain = |key: &str, selector: Value| {
        let agent = f.daemon.credential("agent-alpha.cap");
        f.daemon
            .call(
                &agent,
                "context.explain",
                json!({"key":key,"selector":selector}),
            )
            .unwrap()["rules"]
            .as_array()
            .unwrap()
            .clone()
    };
    let fmt = explain("fmt", json!({"language":"rust"}));
    assert_eq!(fmt.len(), 1);
    assert_eq!(fmt[0]["reason"], "switched_off");
    let style = explain("style", json!({}));
    let by_id = |id: i64| style.iter().find(|r| r["id"] == id).unwrap().clone();
    assert_eq!(by_id(high)["outcome"], "delivered");
    assert_eq!(by_id(low)["reason"], "not_confirmed");
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon.call(&agent, "context.explain", json!({"key":""})),
        Err(Error::InvalidRequest)
    );
    assert_eq!(
        f.daemon.call(&agent, "context.get", json!({"key":"style"})),
        Err(Error::InvalidRequest),
        "a key belongs to explain only"
    );
    // The operator reads every key's resolution at once, without values.
    let resolved = f
        .daemon
        .control("context.resolve", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(resolved["complete"], true);
    let keys = resolved["keys"].as_array().unwrap();
    let key = |k: &str| {
        keys.iter()
            .find(|e| e["key"] == k)
            .unwrap_or_else(|| panic!("{k} resolved"))["rules"]
            .as_array()
            .unwrap()
            .clone()
    };
    let style = key("style");
    let by_id = |id: i64| style.iter().find(|r| r["id"] == id).unwrap().clone();
    assert_eq!(by_id(high)["reason"], "delivered");
    assert_eq!(by_id(low)["reason"], "not_confirmed");
    assert!(style.iter().all(|r| r.get("value").is_none()));
    assert_eq!(key("fmt")[0]["reason"], "switched_off");
    assert_eq!(
        f.daemon
            .call(&agent, "context.resolve", json!({"project":"alpha"})),
        Err(Error::Unsupported),
        "agents explain one key of their own project"
    );
    assert_eq!(
        f.daemon
            .control("context.resolve", json!({"project":"alpha","key":"style"})),
        Err(Error::InvalidRequest)
    );
    assert_eq!(values(&context(&f, json!({"language":"rust"}))), ["high"]);
    assert_eq!(
        switch("off-again", rust, Scope::Global, false, r + 1).err(),
        Some(Error::InvalidTransition)
    );
    assert_eq!(
        switch("demoted", low, alpha.clone(), false, rev(low, &alpha)).err(),
        Some(Error::InvalidTransition)
    );
    switch("on", rust, Scope::Global, true, r + 1).unwrap();
    assert_eq!(
        values(&context(&f, json!({"language":"rust"})))[0],
        "rustfmt"
    );

    let info = f.daemon.control("profile.info", json!({})).unwrap();
    assert_eq!(info["selected"], true);
    let review = f
        .daemon
        .control(
            "profile.review.inspect",
            json!({"scope":Scope::Global,"id":rust,"revision":r + 2}),
        )
        .unwrap();
    let actions: Vec<&str> = review["decisions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, ["enable", "disable", "confirm"], "newest first");

    // A new daemon re-verifies the whole Profile when it is selected again.
    let mut f = f;
    f.daemon.kill();
    f.daemon = Daemon::relaunch(f.temp.path(), "run-a");
    f.daemon.ready();
    f.daemon
        .control("profile.select", json!({"path":f.db}))
        .expect("the switched Profile verifies");
}

#[test]
fn builtins_persist_resolve_gate_and_export_with_real_daemon() {
    let mut f = Fixture::created();
    let b = f.daemon.enable();
    f.register(&b, "alpha");

    // Disabled by default: nothing in project.list builtins or context.get builtin_rules.
    let list = f.daemon.control("project.list", json!({})).unwrap();
    let alpha_entry = list
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "alpha")
        .unwrap();
    assert_eq!(alpha_entry["builtins"], json!([]));

    let agent = f.daemon.credential("agent-alpha.cap");
    let ctx = f.daemon.call(&agent, "context.get", json!({})).unwrap();
    assert_eq!(ctx["builtin_rules"], json!([]));

    let write = f.daemon.credential("operator-write.cap");
    let apply = |method, params| f.daemon.call(&write, method, params);
    for credential in [f.daemon.credential("operator.cap"), agent.clone()] {
        for (method, params) in [
            ("builtins.defaults", json!({})),
            (
                "builtins.defaults",
                json!({"enable":["retry-memory-discipline"]}),
            ),
            (
                "project.builtins",
                json!({"name":"alpha","disable":["retry-memory-discipline"]}),
            ),
        ] {
            assert_eq!(
                f.daemon.call(&credential, method, params),
                Err(Error::Unauthorized)
            );
        }
    }
    assert_eq!(
        apply("builtins.defaults", json!({})).unwrap(),
        json!({"defaults":[]})
    );
    for (method, params) in [
        ("project.builtins", json!({"name":"alpha"})),
        (
            "project.builtins",
            json!({"name":"alpha","enable":["unknown-builtin"]}),
        ),
        (
            "project.builtins",
            json!({"name":"alpha","disable":["unknown-builtin"]}),
        ),
        (
            "project.builtins",
            json!({"name":"alpha","inherit":["unknown-builtin"]}),
        ),
        (
            "project.builtins",
            json!({"name":"alpha","disable":["retry-memory-discipline"],"inherit":["retry-memory-discipline"]}),
        ),
        ("builtins.defaults", json!({"enable":["unknown-builtin"]})),
        ("builtins.defaults", json!({"disable":["unknown-builtin"]})),
        (
            "builtins.defaults",
            json!({"enable":["retry-memory-discipline"],"disable":["retry-memory-discipline"]}),
        ),
        ("builtins.defaults", json!({"name":"alpha"})),
    ] {
        assert_eq!(apply(method, params), Err(Error::InvalidRequest));
    }
    let defaults = json!(["destructive-git-guard", "retry-memory-discipline"]);
    assert_eq!(
        apply("builtins.defaults", json!({"enable": defaults})).unwrap(),
        json!({"defaults": defaults})
    );
    f.register(&b, "beta");
    let beta = f.daemon.credential("agent-beta.cap");
    let updated = apply(
        "project.builtins",
        json!({"name":"alpha","enable":["sensitive-files-guard"]}),
    )
    .unwrap();
    assert_eq!(updated["defaults"], defaults);
    assert_eq!(
        updated["overrides"],
        json!({"on":["sensitive-files-guard"],"off":[]})
    );
    assert_eq!(
        updated["builtins"],
        json!([
            "destructive-git-guard",
            "retry-memory-discipline",
            "sensitive-files-guard"
        ])
    );

    // Context carries them and context.resolve reports them as delivered.
    let ctx = f.daemon.call(&agent, "context.get", json!({})).unwrap();
    let ids: Vec<&str> = ctx["builtin_rules"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "retry-memory-discipline",
            "destructive-git-guard",
            "sensitive-files-guard"
        ]
    );
    let resolved = f
        .daemon
        .control("context.resolve", json!({"project": "alpha"}))
        .unwrap();
    let retry_rule = resolved["keys"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["key"] == "retry-memory-discipline")
        .unwrap()["rules"][0]
        .clone();
    assert_eq!(retry_rule["source"], "built_in");
    assert_eq!(retry_rule["outcome"], "delivered");

    // Gate off -> allowed even when built-in hard guard is enabled.
    let gate_off = f
        .daemon
        .call(
            &agent,
            "gate.check",
            json!({"tool": "shell", "command": "git push --force origin main"}),
        )
        .unwrap();
    assert_eq!(gate_off["decision"], "allow");
    assert_eq!(gate_off["gate"], "off");

    // Turn gate on -> enabled built-in hard guards deny matching calls; non-matching calls allow.
    f.daemon
        .control("project.gate", json!({"name": "alpha", "enabled": true}))
        .unwrap();
    let denied_git = f
        .daemon
        .call(
            &agent,
            "gate.check",
            json!({"tool": "shell", "command": "git push --force origin main"}),
        )
        .unwrap();
    assert_eq!(denied_git["decision"], "deny");
    assert_eq!(denied_git["rule"]["id"], "destructive-git-guard");
    assert_eq!(denied_git["rule"]["file"], "built-in");

    // Beta inherits the same hard guard but has its own gate switch.
    let beta_gate = f
        .daemon
        .call(
            &beta,
            "gate.check",
            json!({"tool":"shell","command":"git push --force origin main"}),
        )
        .unwrap();
    assert_eq!(beta_gate["decision"], "allow");
    assert_eq!(beta_gate["gate"], "off");

    let alpha_off = apply(
        "project.builtins",
        json!({"name":"alpha","disable":["destructive-git-guard"]}),
    )
    .unwrap();
    assert_eq!(
        alpha_off["overrides"],
        json!({"on":["sensitive-files-guard"],"off":["destructive-git-guard"]})
    );
    assert_eq!(
        alpha_off["builtins"],
        json!(["retry-memory-discipline", "sensitive-files-guard"])
    );
    let overridden_gate = f
        .daemon
        .call(
            &agent,
            "gate.check",
            json!({"tool":"shell","command":"git push --force origin main"}),
        )
        .unwrap();
    assert_eq!(overridden_gate["decision"], "allow");
    assert_eq!(
        apply(
            "project.builtins",
            json!({"name":"alpha","inherit":["destructive-git-guard"]})
        )
        .unwrap()["builtins"],
        updated["builtins"]
    );

    let denied_env = f
        .daemon
        .call(
            &agent,
            "gate.check",
            json!({"tool": "write", "paths": [".env.local"]}),
        )
        .unwrap();
    assert_eq!(denied_env["decision"], "deny");
    assert_eq!(denied_env["rule"]["id"], "sensitive-files-guard");

    let allowed_tmp = f
        .daemon
        .call(
            &agent,
            "gate.check",
            json!({"tool": "shell", "command": "rm -rf /tmp/scratch"}),
        )
        .unwrap();
    assert_eq!(allowed_tmp["decision"], "allow");

    // Preview and apply built-in export to `.precept/rules/retry-memory-discipline.md`.
    let preview = f
        .daemon
        .control(
            "rules.builtin.export",
            json!({"project": "alpha", "id": "retry-memory-discipline"}),
        )
        .unwrap();
    assert_eq!(preview["state"], "absent");
    assert_eq!(preview["path"], ".precept/rules/retry-memory-discipline.md");
    assert_eq!(preview["valid"], true);
    let applied = f
        .daemon
        .control(
            "rules.builtin.export.apply",
            json!({
                "project": "alpha",
                "id": "retry-memory-discipline",
                "enabled": true,
                "expected_sha256": Value::Null
            }),
        )
        .unwrap();
    assert_eq!(applied["action"], "created");
    assert!(
        f.temp
            .path()
            .join("alpha/.precept/rules/retry-memory-discipline.md")
            .is_file()
    );

    f.daemon
        .control("profile.write.disable", json!({}))
        .unwrap();
    assert_eq!(
        f.daemon.call(
            &write,
            "builtins.defaults",
            json!({"disable":["retry-memory-discipline"]})
        ),
        Err(Error::Unauthorized)
    );
    // Persistence across daemon restart.
    f.daemon.kill();
    f.daemon = Daemon::relaunch(f.temp.path(), "run-a");
    f.daemon.ready();
    let list_after = f.daemon.control("project.list", json!({})).unwrap();
    let alpha_after = list_after
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "alpha")
        .unwrap();
    assert_eq!(alpha_after["defaults"], defaults);
    assert_eq!(alpha_after["overrides"], updated["overrides"]);
    assert_eq!(
        alpha_after["builtins"],
        json!([
            "destructive-git-guard",
            "retry-memory-discipline",
            "sensitive-files-guard"
        ])
    );
}

#[test]
fn custom_rule_author_previews_applies_lints_and_revokes_with_real_daemon() {
    let f = Fixture::created();
    std::fs::create_dir_all(f.temp.path().join("alpha/src")).unwrap();
    let b = f.daemon.enable();
    f.register(&b, "alpha");
    let draft = json!({
        "project": "alpha",
        "id": "no-force-main",
        "key": "branch-protection",
        "title": "Never force push main",
        "enforcement": "hard",
        "priority": 10,
        "tags": ["git", "safety"],
        "applies_to": { "paths": ["src/"] },
        "shell_deny": ["git push --force origin main"],
        "write_paths": [".github/workflows/"],
        "body": "# Never force push main\n\nProtected branches reject history rewrites."
    });

    // Agent credential cannot preview or write repository rules.
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon
            .call(&agent, "rules.author.preview", draft.clone())
            .unwrap_err(),
        Error::Unauthorized
    );

    // Invalid id or empty body is refused cleanly.
    let mut bad = draft.clone();
    bad["id"] = json!("../escape");
    assert_eq!(
        f.daemon.control("rules.author.preview", bad).unwrap_err(),
        Error::InvalidRequest
    );
    let mut empty_body = draft.clone();
    empty_body["body"] = json!("   ");
    assert_eq!(
        f.daemon
            .control("rules.author.preview", empty_body)
            .unwrap_err(),
        Error::InvalidRequest
    );

    let preview = f
        .daemon
        .control("rules.author.preview", draft.clone())
        .unwrap();
    assert_eq!(preview["state"], "absent");
    assert_eq!(preview["path"], ".precept/rules/no-force-main.md");
    assert_eq!(preview["valid"], true);

    let mut apply = draft.clone();
    apply["enabled"] = json!(true);
    apply["expected_sha256"] = Value::Null;
    let written = f.daemon.control("rules.author.apply", apply).unwrap();
    assert_eq!(written["action"], "created");
    assert!(
        f.temp
            .path()
            .join("alpha/.precept/rules/no-force-main.md")
            .is_file()
    );

    let lint = f
        .daemon
        .control("rules.lint", json!({"project": "alpha"}))
        .unwrap();
    assert_eq!(lint["status"], "ok");
    assert_eq!(lint["summary"]["errors"], 0);
    assert_eq!(lint["summary"]["warnings"], 0);

    // Refresh preview yields "same" and digest-checked revocation deletes cleanly.
    let again = f
        .daemon
        .control("rules.author.preview", draft.clone())
        .unwrap();
    assert_eq!(again["state"], "same");
    let mut revoke = draft;
    revoke["enabled"] = json!(false);
    revoke["expected_sha256"] = again["sha256"].clone();
    let deleted = f.daemon.control("rules.author.apply", revoke).unwrap();
    assert_eq!(deleted["action"], "deleted");
    assert!(
        !f.temp
            .path()
            .join("alpha/.precept/rules/no-force-main.md")
            .exists()
    );
}
