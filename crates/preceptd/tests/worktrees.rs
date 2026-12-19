//! End-to-end regressions for automatic serving of linked Git worktrees:
//! daemon verification, worktree-local context/rules/stamps, shared project
//! memory/sessions, hooks (session-start, pre-tool, prompt), forged `.git`,
//! mismatched registry entries, symlinked worktrees, unregistered repos,
//! cross-project isolation, and removal.
#[allow(dead_code)]
#[path = "support/mcp.rs"]
mod mcp;
#[allow(dead_code)]
mod support;
use mcp::Mcp;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
use support::*;

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn init_repo(root: &Path) {
    git(root, &["init", "-q", "-b", "main"]);
    git(root, &["config", "user.name", "Synthetic"]);
    git(root, &["config", "user.email", "synthetic@example.invalid"]);
    git(root, &["config", "core.autocrlf", "false"]);
    fs::write(root.join("README.md"), "main repo\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "initial"]);
}

fn run_hook(
    f: &Fixture,
    project: &str,
    root: &Path,
    event: &str,
    stdin: &str,
) -> (bool, String, String) {
    let cap = f.daemon.location.credential_path(Some(project)).unwrap();
    let mut child = Command::new(exe("precept-hook"))
        .arg("--runtime-dir")
        .arg(&f.daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&f.daemon.location.endpoint)
        .args(["--project", project, "--vendor", "claude", "--event", event])
        .arg("--capability-file")
        .arg(&cap)
        .arg("--root")
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn linked_worktree_serves_checkout_state_shares_project_state_and_hooks_work() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    let alpha_root = f.temp.path().join("alpha").canonicalize().unwrap();
    init_repo(&alpha_root);
    let main_head = git(&alpha_root, &["rev-parse", "HEAD"]);
    f.register(&b, "alpha");
    f.register(&b, "beta");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    f.daemon
        .control("project.gate", json!({"name":"alpha","enabled":true}))
        .unwrap();

    // Add a real linked worktree on a new branch with its own rule and commit.
    // The test temp root is canonical already (and plain on Windows, which
    // `git worktree add` needs).
    let wt_root = f.temp.path().join("alpha-wt-feat");
    git(
        &alpha_root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/wt-test",
            wt_root.to_str().unwrap(),
        ],
    );
    fs::create_dir_all(wt_root.join(".precept/rules")).unwrap();
    fs::write(
        wt_root.join(".precept/rules/wt-rule.md"),
        "+++\nkey = \"wt-only\"\ntitle = \"Worktree rule\"\nenforcement = \"hard\"\n[[guard]]\ntool = \"shell\"\ndeny = \"danger-wt-cmd\"\n+++\nOnly in the linked worktree.\n",
    )
    .unwrap();
    git(&wt_root, &["add", ".precept/rules/wt-rule.md"]);
    git(&wt_root, &["commit", "-qm", "add worktree rule"]);
    let wt_head = git(&wt_root, &["rev-parse", "HEAD"]);
    assert_ne!(wt_head, main_head);

    // Record a memory note from the main checkout; it must be shared with the worktree.
    let mut main_mcp = Mcp::start_in(&f.daemon, &alpha_root);
    let remembered = main_mcp.request(
        "tools/call",
        json!({"name":"remember","arguments":{"kind":"caution","title":"Shared cache note","body":"Shared across worktrees."}}),
    );
    assert_eq!(remembered["result"]["isError"], false);

    // Open MCP inside the linked worktree (and a subdirectory of it).
    fs::create_dir_all(wt_root.join("sub")).unwrap();
    let mut wt_mcp = Mcp::start_in(&f.daemon, &wt_root.join("sub"));
    let ctx = wt_mcp.context(json!({}));
    assert_eq!(ctx["project"], "alpha");
    assert_eq!(ctx["repository"]["head"], wt_head);
    assert_eq!(ctx["repository"]["branch"], "feat/wt-test");
    assert_eq!(ctx["repository"]["dirty"], false);
    assert_eq!(ctx["worktree"]["folder"], "alpha-wt-feat");
    assert_eq!(ctx["worktree"]["branch"], "feat/wt-test");
    // No private absolute path is exposed in `worktree`.
    assert!(
        !ctx["worktree"]
            .to_string()
            .contains(&f.temp.path().to_string_lossy().to_string())
    );
    // Repository rules come from the worktree checkout.
    assert!(
        ctx["repository_rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["key"] == "wt-only")
    );
    // Memory is shared with the project.
    assert_eq!(ctx["memory"]["counts"]["caution"], 1);

    let read_note = || {
        f.daemon
            .control("memories.list", json!({"project":"alpha"}))
            .unwrap()["entries"][0]
            .clone()
    };
    let note_id = read_note()["id"].clone();
    let mut report = |args: Value| {
        let reply = wt_mcp.request("tools/call", json!({"name":"reaffirm","arguments":args}));
        assert_eq!(reply["result"]["isError"], false);
        read_note()
    };
    let used = report(json!({"id":note_id,"revision":1,"use_only":true}));
    assert_eq!(used["confirmations"], 0);
    let args = json!({"id":note_id,"revision":1,"use_only":false,"basis":"Synthetic check","scope":{"check":"source","mode":"fixture"}});
    let clean = report(args.clone());
    assert_eq!(clean["confirmed_on"]["head"], wt_head);
    assert_eq!(clean["checked_in"]["branch"], "feat/wt-test");
    assert_eq!(clean["checked_in"]["linked"], true);
    assert_eq!(clean["confirmed_on"]["worktree"], "clean");
    fs::write(wt_root.join("scratch"), "a").unwrap();
    let dirty = report(args);
    assert_eq!(dirty["confirmed_on"]["head"], wt_head);
    assert!(
        dirty["confirmed_on"]["worktree"]
            .as_str()
            .unwrap()
            .starts_with("dirty:")
    );
    fs::remove_file(wt_root.join("scratch")).unwrap();
    let read = wt_mcp.request(
        "tools/call",
        json!({"name":"recall","arguments":{"id":note_id}}),
    );
    let text = read["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("[revision 1]")
            && text.contains("feat/wt-test")
            && text.contains("Synthetic check")
    );
    assert!(!text.contains("events") && !text.contains("task_id"));

    // Main checkout still sees main's HEAD and does not have `wt-only`.
    let main_ctx = main_mcp.context(json!({}));
    assert_eq!(main_ctx["repository"]["head"], main_head);
    assert!(main_ctx.get("worktree").is_none());
    assert!(
        main_ctx["repository_rules"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["key"] != "wt-only")
    );

    // Claim stamps in the worktree record the worktree's HEAD and clean state,
    // while the work session itself stays shared under project `alpha`.
    let started = wt_mcp.request(
        "tools/call",
        json!({"name":"start_session","arguments":{"goal":"Worktree task"}}),
    );
    assert_eq!(started["result"]["isError"], false);
    let started_text = started["result"]["content"][0]["text"].as_str().unwrap();
    let json_part = started_text.split_once('\n').unwrap().1;
    let session: Value = serde_json::from_str(json_part).unwrap();
    let sid = session["id"].as_str().unwrap().to_owned();
    assert_eq!(session["started_on"]["head"], wt_head);
    let updated = wt_mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id": sid,
            "expected_rev": 1,
            "operations":[{"op":"claim","claim":{"check":"cargo test","status":"PASS"}}]
        }}),
    );
    assert_eq!(updated["result"]["isError"], false);
    let fetched = wt_mcp.request(
        "tools/call",
        json!({"name":"get_work_session","arguments":{"session_id": sid}}),
    );
    let fetched_text = fetched["result"]["content"][0]["text"].as_str().unwrap();
    let fetched_json: Value =
        serde_json::from_str(fetched_text.split_once('\n').unwrap().1).unwrap();
    assert_eq!(fetched_json["claims"][0]["on"]["head"], wt_head);
    assert_eq!(fetched_json["claims"][0]["on"]["worktree"], "clean");
    assert_eq!(fetched_json["claims"][0]["currency"], "current");

    // Alternate one shared session between checkouts. Resetting a commit
    // does not restore currency while the reworked file is still present.
    let currency = |client: &mut Mcp| {
        let reply = client.request(
            "tools/call",
            json!({"name":"get_work_session","arguments":{"session_id":sid}}),
        );
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str::<Value>(text.split_once('\n').unwrap().1).unwrap()["claims"][0]["currency"].clone()
    };
    assert_eq!(currency(&mut main_mcp), "moved");
    fs::write(wt_root.join("change.txt"), "first").unwrap();
    git(&wt_root, &["add", "change.txt"]);
    git(&wt_root, &["commit", "-qm", "experiment"]);
    assert_eq!(currency(&mut wt_mcp), "moved");
    git(&wt_root, &["reset", "--mixed", &wt_head]);
    fs::write(wt_root.join("change.txt"), "reworked").unwrap();
    assert_eq!(currency(&mut wt_mcp), "worktree_changed");
    assert_eq!(currency(&mut main_mcp), "moved");
    fs::remove_file(wt_root.join("change.txt")).unwrap();
    assert_eq!(currency(&mut wt_mcp), "current");

    // Hooks behave the same way in the worktree:
    // 1) SessionStart briefing includes worktree folder/branch and worktree rule.
    let (ok, out, err) = run_hook(
        &f,
        "alpha",
        &alpha_root,
        "session-start",
        &json!({"source":"startup","cwd": wt_root}).to_string(),
    );
    assert!(ok && err.is_empty(), "stderr: {err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    let briefing = v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(briefing.contains("worktree `alpha-wt-feat`"), "{briefing}");
    assert!(briefing.contains("branch `feat/wt-test`"), "{briefing}");
    assert!(briefing.contains("`wt-only`"), "{briefing}");

    // 2) PreTool gate denies the worktree-committed hard shell guard.
    let (ok, out, err) = run_hook(
        &f,
        "alpha",
        &alpha_root,
        "pre-tool",
        &json!({"cwd": wt_root, "tool_name":"Bash","tool_input":{"command":"danger-wt-cmd now"}})
            .to_string(),
    );
    assert!(ok && err.is_empty(), "stderr: {err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["permissionDecision"], "deny");

    // 3) Prompt hook matches shared project memory from inside the worktree.
    let (ok, out, err) = run_hook(
        &f,
        "alpha",
        &alpha_root,
        "prompt",
        &json!({"cwd": wt_root, "prompt": "Actually, the shared cache note is wrong."}).to_string(),
    );
    assert!(ok && err.is_empty(), "stderr: {err}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(
        v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("Shared cache note")
    );

    // Removal: once removed from `.git/worktrees`, the running MCP stops serving
    // it on the very next request. Windows cannot delete a directory that is a
    // running process's working directory (the MCP server's, here), so there
    // the registry entry alone is removed, as `git worktree remove` does first.
    #[cfg(not(windows))]
    git(
        &alpha_root,
        &["worktree", "remove", "--force", wt_root.to_str().unwrap()],
    );
    #[cfg(windows)]
    fs::remove_dir_all(alpha_root.join(".git/worktrees/alpha-wt-feat")).unwrap();
    let after_remove = wt_mcp.request(
        "tools/call",
        json!({"name":"get_effective_context","arguments":{}}),
    );
    assert_eq!(after_remove["result"]["isError"], true);
    assert!(
        after_remove["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not part of a project registered in Precept")
    );
}

#[test]
fn worktree_security_refuses_forged_mismatched_symlinked_foreign_and_unregistered() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    // Canonical and plain already (see the test above).
    let base = f.temp.path().to_path_buf();
    let alpha_root = base.join("alpha");
    let beta_root = base.join("beta");
    init_repo(&alpha_root);
    init_repo(&beta_root);
    f.register(&b, "alpha");
    f.register(&b, "beta");

    let wt_alpha = base.join("wt-alpha");
    git(
        &alpha_root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/a",
            wt_alpha.to_str().unwrap(),
        ],
    );

    let agent_alpha = f.daemon.credential("agent-alpha.cap");
    let agent_beta = f.daemon.credential("agent-beta.cap");

    // Cross-project isolation: project B never serves project A's worktree.
    let ans = f
        .daemon
        .call(&agent_beta, "project.worktree", json!({"path": wt_alpha}))
        .unwrap();
    assert_eq!(ans["served"], false);
    let cross = f.daemon.call(
        &agent_beta,
        "context.get",
        json!({"include_documents": false, "worktree": wt_alpha}),
    );
    assert_eq!(cross, Err(precept_ipc::Error::ScopeMismatch));

    // 1. Forged `.git` file pointing into alpha's git dir without a registry entry.
    let forged = base.join("forged-wt");
    fs::create_dir_all(&forged).unwrap();
    fs::write(
        forged.join(".git"),
        format!(
            "gitdir: {}\n",
            alpha_root.join(".git/worktrees/wt-alpha").display()
        ),
    )
    .unwrap();
    let ans = f
        .daemon
        .call(&agent_alpha, "project.worktree", json!({"path": forged}))
        .unwrap();
    assert_eq!(ans["served"], false);
    let mut forged_mcp = Mcp::start_in(&f.daemon, &forged);
    let r = forged_mcp.request(
        "tools/call",
        json!({"name":"get_effective_context","arguments":{}}),
    );
    assert_eq!(r["result"]["isError"], true);

    // 2. Registry entry whose `gitdir` points elsewhere (mismatch).
    let target = base.join("mismatched-wt");
    fs::create_dir_all(&target).unwrap();
    fs::write(
        target.join(".git"),
        format!(
            "gitdir: {}\n",
            alpha_root.join(".git/worktrees/wrong-name").display()
        ),
    )
    .unwrap();
    let bad_entry = alpha_root.join(".git/worktrees/mismatched");
    fs::create_dir_all(&bad_entry).unwrap();
    fs::write(
        bad_entry.join("gitdir"),
        format!("{}\n", target.join(".git").display()),
    )
    .unwrap();
    fs::write(bad_entry.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let ans = f
        .daemon
        .call(&agent_alpha, "project.worktree", json!({"path": target}))
        .unwrap();
    assert_eq!(ans["served"], false);

    // 3. Symlinked worktree path is refused.
    #[cfg(unix)]
    {
        let link = base.join("wt-alpha-link");
        std::os::unix::fs::symlink(&wt_alpha, &link).unwrap();
        let ans = f
            .daemon
            .call(&agent_alpha, "project.worktree", json!({"path": link}))
            .unwrap();
        assert_eq!(ans["served"], false);
        let direct = f.daemon.call(
            &agent_alpha,
            "context.get",
            json!({"include_documents": false, "worktree": link}),
        );
        assert_eq!(direct, Err(precept_ipc::Error::ScopeMismatch));
    }

    // 4. Worktree of an unregistered repo is never served.
    let unreg_repo = base.join("unregistered");
    fs::create_dir_all(&unreg_repo).unwrap();
    init_repo(&unreg_repo);
    let unreg_wt = base.join("unregistered-wt");
    git(
        &unreg_repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "feat/u",
            unreg_wt.to_str().unwrap(),
        ],
    );
    let ans = f
        .daemon
        .call(&agent_alpha, "project.worktree", json!({"path": unreg_wt}))
        .unwrap();
    assert_eq!(ans["served"], false);
    let mut unreg_mcp = Mcp::start_in(&f.daemon, &unreg_wt);
    let r = unreg_mcp.request(
        "tools/call",
        json!({"name":"get_effective_context","arguments":{}}),
    );
    assert_eq!(r["result"]["isError"], true);
}

/// Reports elapsed time without imposing a machine-dependent timing gate.
#[test]
#[ignore = "manual claim latency benchmark on a synthetic repository"]
fn claim_latency_by_checkout() {
    let f = Fixture::created();
    let root = f.temp.path().join("alpha").canonicalize().unwrap();
    init_repo(&root);
    for i in 0..1000 {
        fs::write(root.join(format!("sample-{i}.txt")), "original\n").unwrap();
    }
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "sample files"]);
    let linked = f.temp.path().join("linked");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().unwrap(),
        ],
    );
    f.register(&f.daemon.binding(), "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    for (label, dir) in [("main", &root), ("linked", &linked)] {
        let call = |method: &str, mut params: Value| {
            if dir == &linked {
                params["worktree"] = json!(dir);
            }
            f.daemon.call(&agent, method, params).unwrap()
        };
        let started = call("session.start", json!({"goal":"Measure claim recording"}));
        let mut rev = started["rev"].clone();
        for state in ["clean", "dirty"] {
            if state == "dirty" {
                fs::write(dir.join("sample-1.txt"), "changed\n").unwrap();
                fs::write(dir.join("extra.txt"), "untracked\n").unwrap();
            }
            let mut samples = Vec::new();
            for i in 0..7 {
                let request = json!({"id":started["id"],"expected_rev":rev,
                    "operations":[{"op":"claim","claim":{"check":format!("check-{state}-{i}"),"status":"PASS"}}]});
                let then = std::time::Instant::now();
                let result = call("session.update", request);
                samples.push(then.elapsed().as_micros());
                rev = result["rev"].clone();
            }
            samples.sort_unstable();
            println!("{label} {state} median_us={} n=7", samples[3]);
        }
        call(
            "session.close",
            json!({"id":started["id"],"expected_rev":rev}),
        );
    }
}

#[test]
fn close_rechecks_committed_rules_in_the_target_checkout_after_reset_and_rework() {
    let f = Fixture::created();
    let root = f.temp.path().join("alpha").canonicalize().unwrap();
    init_repo(&root);
    let rule = ".precept/rules/check.md";
    let commit_rule = |dir: &Path, key: &str, marker: &str| {
        fs::write(dir.join(rule),format!(
            "+++\nkey = \"{key}\"\nenforcement = \"verify\"\n[[check]]\nfile = \"README.md\"\ncontains = \"{marker}\"\n+++\nCheck the marker.\n"
        )).unwrap();
        git(dir, &["add", "."]);
        git(dir, &["commit", "-qm", "add marker check"]);
    };
    fs::create_dir_all(root.join(".precept/rules")).unwrap();
    commit_rule(&root, "main-check", "main repo");
    let linked = f.temp.path().join("experiment");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            linked.to_str().unwrap(),
        ],
    );
    fs::write(linked.join("README.md"), "experiment").unwrap();
    commit_rule(&linked, "linked-check", "experiment");
    let head = git(&linked, &["rev-parse", "HEAD"]);
    f.register(&f.daemon.binding(), "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let close = |dir: &Path| {
        let call = |method: &str, mut p: Value| {
            if dir == linked {
                p["worktree"] = json!(dir);
            }
            f.daemon.call(&agent, method, p).unwrap()
        };
        let started = call("session.start", json!({"goal":"Verify checkout"}));
        call(
            "session.close",
            json!({"id":started["id"],"expected_rev":started["rev"],
            "claims":[{"check":"Reported by agent","status":"PASS"}]}),
        )["attached"]
            .clone()
    };
    let check = |dir: &Path, key: &str, status: &str| {
        let attached = close(dir);
        assert!(attached.get("unread").is_none());
        let rules = attached["verified"].as_array().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0]["rule"], key);
        assert_eq!(rules[0]["status"], status);
    };
    check(&root, "main-check", "verified");
    check(&linked, "linked-check", "verified");
    fs::write(linked.join("README.md"), "intermediate").unwrap();
    git(&linked, &["commit", "-qam", "intermediate"]);
    git(&linked, &["reset", "--mixed", &head]);
    fs::write(linked.join("README.md"), "reworked").unwrap();
    check(&linked, "linked-check", "failing");
    check(&root, "main-check", "verified");
    fs::write(linked.join(rule), "invalid").unwrap();
    let unread = close(&linked);
    assert_eq!(unread["unread"], json!(["rule_checks"]));
    assert_eq!(unread["verified"], json!([]));
    git(&linked, &["restore", "--", rule, "README.md"]);
    check(&linked, "linked-check", "verified");
}
