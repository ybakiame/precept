//! Opt-in agent-maintained advisory rules through a real daemon:
//! both switches off by default, add-only advisory bounds, provenance + switch
//! recording, scope isolation, one-action revoke, and Operator-only control.
#[allow(dead_code)] // Shared harness; this suite uses part of it.
mod support;
use precept_core::operator::{AgentMaintainSwitch, Channel, Origin, Scope};
use precept_ipc::Error;
use precept_write::{Command, Expected};
use serde_json::{Value, json};
use support::*;

fn suggest(f: &Fixture, project: &str, body: Value) -> precept_ipc::Result<Value> {
    let agent = f.daemon.credential(&format!("agent-{project}.cap"));
    f.daemon.call(&agent, "preference.suggest", body)
}

fn inspect(f: &Fixture, scope: Value, id: i64, revision: i64) -> Value {
    f.daemon
        .control(
            "profile.review.inspect",
            json!({ "scope": scope, "id": id, "revision": revision }),
        )
        .unwrap()
}

#[test]
fn agent_maintained_rules_enforce_bounds_provenance_isolation_and_revoke() {
    let mut f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.register(&b, "beta");

    // 1. Both switches off by default; agent cannot toggle or read settings.
    let listed = f.daemon.control("project.list", json!({})).unwrap();
    assert_eq!(listed[0]["agent_maintain"], false);
    assert_eq!(listed[1]["agent_maintain"], false);
    let settings = f.daemon.control("settings.get", json!({})).unwrap();
    assert_eq!(settings["agent_maintain_personal"], false);
    assert_eq!(settings["agent_maintained_personal_count"], 0);

    let agent_alpha = f.daemon.credential("agent-alpha.cap");
    for (method, params) in [
        (
            "project.agent_maintain",
            json!({"name": "alpha", "enabled": true}),
        ),
        ("settings.agent_maintain_personal", json!({"enabled": true})),
        ("settings.get", json!({})),
    ] {
        assert_eq!(
            f.daemon.call(&agent_alpha, method, params),
            Err(Error::Unauthorized),
            "{method} must refuse agent capability"
        );
    }

    // Enable propose for both alpha and beta so agents can call suggest_rule.
    f.daemon
        .control("project.propose", json!({"name": "alpha", "enabled": true}))
        .unwrap();
    f.daemon
        .control("project.propose", json!({"name": "beta", "enabled": true}))
        .unwrap();

    // Switch off -> suggestion lands as `suggested`, not confirmed.
    let off_res = suggest(
        &f,
        "alpha",
        json!({
            "scope": "project",
            "key": "off-rule",
            "value": "Suggested while switch is off.",
            "client": "claude",
            "session": "sess-1"
        }),
    )
    .unwrap();
    assert_eq!(off_res["status"], "suggested");

    // Agent capability cannot execute profile.mutate (confirm/revise/deprecate/disable/delete).
    let off_id: i64 = off_res["id"].as_str().unwrap().parse().unwrap();
    let alpha_scope = json!({"kind": "project", "name": "alpha"});
    let inspected_off = inspect(&f, alpha_scope.clone(), off_id, 1);
    let digest_off = inspected_off["record"]["proposal_digest"]
        .as_str()
        .unwrap()
        .to_owned();
    let agent_confirm_req = serde_json::to_value(precept_write::Request {
        version: 2,
        binding: b.clone(),
        operation_id: "op-agent-forged".into(),
        command: Command::ConfirmPreference {
            id: off_id,
            scope: Scope::Project {
                name: "alpha".into(),
            },
            proposal_digest: digest_off,
            channel: Channel::Cli,
            expected: Expected::Revision(1),
            note: None,
        },
    })
    .unwrap();
    assert_eq!(
        f.daemon
            .call(&agent_alpha, "profile.mutate", agent_confirm_req),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        f.daemon.call(
            &agent_alpha,
            "profile.review.agent_confirmed",
            json!({"scope": alpha_scope, "after_id": 0})
        ),
        Err(Error::Unauthorized)
    );

    // 2. Enable project maintain for alpha only -> scope isolation verified.
    let toggled = f
        .daemon
        .control(
            "project.agent_maintain",
            json!({"name": "alpha", "enabled": true}),
        )
        .unwrap();
    assert_eq!(toggled["agent_maintain"], true);

    // Personal scope & project beta stay suggested while only alpha's switch is on.
    let personal_while_alpha_on = suggest(
        &f,
        "alpha",
        json!({"scope": "personal", "key": "personal-stay-suggested", "value": "Wait for review."}),
    )
    .unwrap();
    assert_eq!(personal_while_alpha_on["status"], "suggested");

    let beta_while_alpha_on = suggest(
        &f,
        "beta",
        json!({"scope": "project", "key": "beta-stay-suggested", "value": "Beta waits too."}),
    )
    .unwrap();
    assert_eq!(beta_while_alpha_on["status"], "suggested");

    // 3. Project alpha advisory rule is confirmed directly with provenance and Channel::Agent decision.
    let alpha_ok = suggest(
        &f,
        "alpha",
        json!({
            "scope": "project",
            "key": "alpha-advisory",
            "value": "Run cargo fmt before pushing.",
            "tags": ["style"],
            "client": "claude",
            "session": "0123456789abcdef"
        }),
    )
    .unwrap();
    assert_eq!(alpha_ok["status"], "confirmed");
    assert_eq!(
        alpha_ok["switch"],
        AgentMaintainSwitch::ProjectConventions.as_str()
    );
    let alpha_id: i64 = alpha_ok["id"].as_str().unwrap().parse().unwrap();

    let alpha_inspected = inspect(&f, alpha_scope.clone(), alpha_id, 2);
    assert_eq!(alpha_inspected["record"]["status"], "confirmed");
    assert_eq!(alpha_inspected["record"]["origin"], "agent");
    assert_eq!(
        alpha_inspected["record"]["agent_confirmation"]["agent"],
        "claude"
    );
    assert_eq!(
        alpha_inspected["record"]["agent_confirmation"]["session"],
        "0123456789abcdef"
    );
    assert_eq!(
        alpha_inspected["record"]["agent_confirmation"]["switch"],
        "project_conventions"
    );
    assert!(
        alpha_inspected["record"]["agent_confirmation"]["confirmed_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    assert_eq!(alpha_inspected["decisions"][0]["channel"], "agent");
    assert_eq!(alpha_inspected["decisions"][0]["action"], "confirm");

    // Effective context delivers it immediately.
    let ctx = f
        .daemon
        .call(&agent_alpha, "context.get", json!({}))
        .unwrap();
    assert!(ctx.to_string().contains("Run cargo fmt before pushing."));

    // Listed in profile.review.agent_confirmed and counted in settings.get.
    let ac_alpha = f
        .daemon
        .control(
            "profile.review.agent_confirmed",
            json!({"scope": alpha_scope, "after_id": 0}),
        )
        .unwrap();
    assert_eq!(ac_alpha["records"].as_array().unwrap().len(), 1);
    assert_eq!(ac_alpha["records"][0]["id"], alpha_id);

    let settings = f.daemon.control("settings.get", json!({})).unwrap();
    assert_eq!(settings["agent_maintained_personal_count"], 0);
    assert_eq!(settings["agent_maintained_project_counts"]["alpha"], 1);
    let count = f
        .daemon
        .control("profile.review.count", json!({"scope": alpha_scope}))
        .unwrap();
    assert_eq!(count["agent_confirmed"], 1);

    // Review is available even when new advisory rules can take effect immediately.
    for enforcement in ["hard", "verify"] {
        let proposal = suggest(
            &f,
            "alpha",
            json!({
                "scope":"project", "key":format!("review-{enforcement}"),
                "value":"Never bypass checks.", "enforcement":enforcement
            }),
        )
        .unwrap();
        assert_eq!(proposal["status"], "suggested");
        let id = proposal["id"].as_str().unwrap().parse().unwrap();
        let pending = inspect(&f, alpha_scope.clone(), id, 1);
        assert_eq!(pending["record"]["status"], "suggested");
        assert_eq!(pending["record"]["rule"]["enforcement"], enforcement);
    }
    let update = json!({"scope":"project","value":"Pending project change.","replaces":alpha_id});
    assert_eq!(suggest(&f, "beta", update.clone()), Err(Error::NotFound));
    let pending = suggest(&f, "alpha", update.clone()).unwrap();
    assert_eq!(pending["status"], "suggested");
    assert_eq!(suggest(&f, "alpha", update), Err(Error::Conflict));
    let id = pending["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(
        inspect(&f, alpha_scope.clone(), id, 1)["peer_demotions"][0]["id"],
        alpha_id
    );
    assert_eq!(
        suggest(
            &f,
            "alpha",
            json!({
                "scope": "project",
                "key": "alpha-advisory",
                "value": "Overwrite same key differently."
            }),
        ),
        Err(Error::Conflict)
    );
    // Operator's own confirmed rule in alpha also blocks agent overwriting via same key.
    f.daemon
        .mutate(
            &b,
            "op-author-fixed",
            Command::AuthorPreference {
                scope: Scope::Project {
                    name: "alpha".into(),
                },
                key: "operator-owned".into(),
                value: "Operator set this.".into(),
                tags: vec!["core".into()],
                rule: Default::default(),
                channel: Channel::Cli,
                note: None,
            },
        )
        .unwrap();
    assert_eq!(
        suggest(
            &f,
            "alpha",
            json!({
                "scope": "project",
                "key": "operator-owned",
                "value": "Agent tries to overwrite operator rule."
            }),
        ),
        Err(Error::Conflict)
    );

    // 5. Enable personal switch (agent_maintain_personal) and turn alpha project switch off.
    f.daemon
        .control("settings.agent_maintain_personal", json!({"enabled": true}))
        .unwrap();
    f.daemon
        .control(
            "project.agent_maintain",
            json!({"name": "alpha", "enabled": false}),
        )
        .unwrap();

    // Now alpha project rules wait as `suggested`, while personal advisory rules auto-confirm.
    let alpha_after_off = suggest(
        &f,
        "alpha",
        json!({"scope": "project", "key": "alpha-after-off", "value": "Should wait now."}),
    )
    .unwrap();
    assert_eq!(alpha_after_off["status"], "suggested");

    // Existing alpha_id remains confirmed until revoked!
    let alpha_still = inspect(&f, alpha_scope.clone(), alpha_id, 2);
    assert_eq!(alpha_still["record"]["status"], "confirmed");

    // Personal switch confirms personal rule with PersonalPreferences switch; beta project stays suggested.
    let personal_ok = suggest(
        &f,
        "beta",
        json!({
            "scope": "personal",
            "key": "personal-tone",
            "value": "Prefer direct code diffs.",
            "client": "codex"
        }),
    )
    .unwrap();
    assert_eq!(personal_ok["status"], "confirmed");
    assert_eq!(
        personal_ok["switch"],
        AgentMaintainSwitch::PersonalPreferences.as_str()
    );
    let personal_id: i64 = personal_ok["id"].as_str().unwrap().parse().unwrap();

    let update = suggest(
        &f,
        "beta",
        json!({"scope":"personal","replaces":personal_id,
        "value":"Pending personal change."}),
    )
    .unwrap();
    assert_eq!(update["status"], "suggested");
    let id = update["id"].as_str().unwrap().parse().unwrap();
    let pending = inspect(&f, json!({"kind":"global"}), id, 1);
    assert_eq!(pending["peer_demotions"][0]["id"], personal_id);
    assert_eq!(pending["record"]["key"], "personal-tone");

    let beta_still_off = suggest(
        &f,
        "beta",
        json!({"scope": "project", "key": "beta-project-off", "value": "Beta switch is still off."}),
    )
    .unwrap();
    assert_eq!(beta_still_off["status"], "suggested");

    let settings = f.daemon.control("settings.get", json!({})).unwrap();
    assert_eq!(settings["agent_maintain_personal"], true);
    assert_eq!(settings["agent_maintained_personal_count"], 1);
    assert_eq!(settings["agent_maintained_project_counts"]["alpha"], 1);

    // 6. Daemon restart preserves switch settings and verified Profile records.
    f.restart("run-b");
    let b2 = f.daemon.binding();
    let settings = f.daemon.control("settings.get", json!({})).unwrap();
    assert_eq!(settings["agent_maintain_personal"], true);
    assert_eq!(settings["agent_maintained_personal_count"], 1);
    assert_eq!(settings["agent_maintained_project_counts"]["alpha"], 1);
    let listed = f.daemon.control("project.list", json!({})).unwrap();
    assert_eq!(listed[0]["agent_maintain"], false);

    // Agent beta context includes personal_ok even after restart; operator revokes alpha_id and personal_id.
    let agent_beta = f.daemon.credential("agent-beta.cap");
    let beta_ctx = f
        .daemon
        .call(&agent_beta, "context.get", json!({}))
        .unwrap();
    assert!(beta_ctx.to_string().contains("Prefer direct code diffs."));
    assert!(!beta_ctx.to_string().contains("Pending personal change."));

    f.daemon
        .mutate(
            &b2,
            "op-revoke-alpha",
            Command::DeprecatePreference {
                id: alpha_id,
                scope: Scope::Project {
                    name: "alpha".into(),
                },
                proposal_digest: alpha_inspected["record"]["proposal_digest"]
                    .as_str()
                    .unwrap()
                    .into(),
                channel: Channel::Desktop,
                expected: Expected::Revision(2),
                note: None,
            },
        )
        .unwrap();
    let personal_inspected = inspect(&f, json!({"kind": "global"}), personal_id, 2);
    f.daemon
        .mutate(
            &b2,
            "op-revoke-personal",
            Command::DeprecatePreference {
                id: personal_id,
                scope: Scope::Global,
                proposal_digest: personal_inspected["record"]["proposal_digest"]
                    .as_str()
                    .unwrap()
                    .into(),
                channel: Channel::Desktop,
                expected: Expected::Revision(2),
                note: None,
            },
        )
        .unwrap();

    // After revocation, active counts drop to 0 and agent_confirmed list is empty.
    let settings_after = f.daemon.control("settings.get", json!({})).unwrap();
    assert_eq!(settings_after["agent_maintained_personal_count"], 0);
    assert!(
        settings_after["agent_maintained_project_counts"]
            .get("alpha")
            .is_none()
    );
    let ac_alpha_after = f
        .daemon
        .control(
            "profile.review.agent_confirmed",
            json!({"scope": alpha_scope, "after_id": 0}),
        )
        .unwrap();
    assert_eq!(ac_alpha_after["records"].as_array().unwrap().len(), 0);
    let ac_global_after = f
        .daemon
        .control(
            "profile.review.agent_confirmed",
            json!({"scope": {"kind": "global"}, "after_id": 0}),
        )
        .unwrap();
    assert_eq!(ac_global_after["records"].as_array().unwrap().len(), 0);

    // Operator profile.mutate with Channel::Agent is also refused.
    assert_eq!(
        f.daemon.mutate(
            &b2,
            "op-forged-channel",
            Command::AuthorPreference {
                scope: Scope::Global,
                key: "bad-channel".into(),
                value: "Should fail.".into(),
                tags: vec!["core".into()],
                rule: Default::default(),
                channel: Channel::Agent,
                note: None,
            },
        ),
        Err(Error::InvalidRequest)
    );
    let _ = Origin::Agent;
}

#[test]
fn personal_replacement_takes_effect_only_after_operator_review() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    f.daemon
        .control("settings.agent_maintain_personal", json!({"enabled": true}))
        .unwrap();
    let original = suggest(
        &f,
        "alpha",
        json!({"scope":"personal","key":"summary","value":"Use one paragraph."}),
    )
    .unwrap();
    let old: i64 = original["id"].as_str().unwrap().parse().unwrap();
    let update = suggest(
        &f,
        "alpha",
        json!({"scope":"personal","replaces":old,"value":"Use two paragraphs."}),
    )
    .unwrap();
    let new: i64 = update["id"].as_str().unwrap().parse().unwrap();
    let review = inspect(&f, json!({"kind":"global"}), new, 1);
    assert_eq!(review["record"]["status"], "suggested");
    assert_eq!(review["peer_demotions"][0]["id"], old);
    let agent = f.daemon.credential("agent-alpha.cap");
    let current =
        || f.daemon.call(&agent, "context.get", json!({})).unwrap()["preferences"].to_string();
    assert!(current().contains("Use one paragraph."));
    assert!(!current().contains("Use two paragraphs."));
    f.daemon
        .mutate(
            &b,
            "approve-update",
            Command::ConfirmPreference {
                id: new,
                scope: Scope::Global,
                proposal_digest: review["record"]["proposal_digest"].as_str().unwrap().into(),
                channel: Channel::Desktop,
                expected: Expected::Revision(1),
                note: None,
            },
        )
        .unwrap();
    let after = current();
    assert!(after.contains("Use two paragraphs."));
    assert!(!after.contains("Use one paragraph."));
}
