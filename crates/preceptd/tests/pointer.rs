//! The AGENTS.md pointer through a real daemon: Operator-only, guarded by the
//! previewed digest, preserves the repository's own text, reversible.
#[allow(dead_code)] // Shared harness; this suite uses part of it.
mod support;
use precept_ipc::Error;
use serde_json::json;
use std::fs;
use support::*;

#[test]
fn pointer_is_previewed_guarded_reversible_and_operator_only() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let file = f.temp.path().join("alpha/AGENTS.md");
    let original = fs::read_to_string(&file).unwrap();

    let status = f
        .daemon
        .control("integration.pointer", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(status["state"], "absent");
    assert!(
        status["block"]
            .as_str()
            .unwrap()
            .contains("on the `precept` MCP server")
    );
    let digest = status["sha256"].as_str().unwrap().to_owned();

    // Agents cannot read or write it; unknown projects and bad digests refused.
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon
            .call(&agent, "integration.pointer", json!({"project":"alpha"})),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        f.daemon
            .control("integration.pointer", json!({"project":"beta"})),
        Err(Error::NotFound)
    );
    assert_eq!(
        f.daemon.control(
            "integration.pointer.apply",
            json!({"project":"alpha","enabled":true,"expected_sha256":"zz"})
        ),
        Err(Error::InvalidRequest)
    );
    // A file that changed since the preview is never overwritten.
    fs::write(&file, format!("{original}Edited after preview.\n")).unwrap();
    assert_eq!(
        f.daemon.control(
            "integration.pointer.apply",
            json!({"project":"alpha","enabled":true,"expected_sha256":digest})
        ),
        Err(Error::Conflict)
    );
    fs::write(&file, &original).unwrap();

    let added = f
        .daemon
        .control(
            "integration.pointer.apply",
            json!({"project":"alpha","enabled":true,"expected_sha256":digest}),
        )
        .unwrap();
    assert_eq!(added["action"], "updated");
    assert_eq!(added["state"], "current");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.starts_with(&original), "the repository's text is kept");
    assert!(text.contains("<!-- precept:begin v1 -->"));

    let removed = f
        .daemon
        .control(
            "integration.pointer.apply",
            json!({"project":"alpha","enabled":false,"expected_sha256":added["sha256"]}),
        )
        .unwrap();
    assert_eq!(removed["action"], "removed");
    assert_eq!(fs::read_to_string(&file).unwrap(), original);
}

#[test]
fn git_exclude_block_reports_git_and_is_guarded_reversible_and_operator_only() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let root = f.temp.path().join("alpha");
    let init = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["init", "-q"])
        .status()
        .unwrap();
    assert!(init.success());
    let file = root.join(".git/info/exclude");
    let original = fs::read_to_string(&file).ok();

    let status = f
        .daemon
        .control("integration.exclude", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(status["supported"], true);
    assert_eq!(status["state"], "absent");
    assert_eq!(status["files"][0]["path"], ".qoder/settings.local.json");
    assert_eq!(status["files"][0]["git"], "not_ignored");
    assert!(
        status["block"]
            .as_str()
            .unwrap()
            .contains("\n/.qoder/settings.local.json\n")
    );
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon
            .call(&agent, "integration.exclude", json!({"project":"alpha"})),
        Err(Error::Unauthorized)
    );
    let stale = json!({"project":"alpha","enabled":true,"expected_sha256":"0".repeat(64)});
    assert_eq!(
        f.daemon.control("integration.exclude.apply", stale),
        Err(Error::Conflict)
    );

    let added = f
        .daemon
        .control(
            "integration.exclude.apply",
            json!({"project":"alpha","enabled":true,"expected_sha256":status["sha256"]}),
        )
        .unwrap();
    assert_eq!(added["state"], "current");
    assert_eq!(added["files"][0]["git"], "ignored");
    let text = fs::read_to_string(&file).unwrap();
    if let Some(original) = &original {
        assert!(text.starts_with(original.as_str()), "Git's own lines stay");
    }

    let removed = f
        .daemon
        .control(
            "integration.exclude.apply",
            json!({"project":"alpha","enabled":false,"expected_sha256":added["sha256"]}),
        )
        .unwrap();
    assert_eq!(removed["state"], "absent");
    assert_eq!(removed["files"][0]["git"], "not_ignored");
    assert_eq!(fs::read_to_string(&file).ok(), original);

    // A linked worktree keeps its exclude file outside the checkout.
    fs::remove_dir_all(root.join(".git")).unwrap();
    fs::write(root.join(".git"), "gitdir: /elsewhere/.git/worktrees/w\n").unwrap();
    let linked = f
        .daemon
        .control("integration.exclude", json!({"project":"alpha"}));
    if let Ok(linked) = &linked {
        assert_eq!(linked["supported"], false);
    }
    assert!(
        f.daemon
            .control(
                "integration.exclude.apply",
                json!({"project":"alpha","enabled":true})
            )
            .is_err()
    );
}
