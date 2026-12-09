use super::*;
use std::path::Path;

#[test]
fn tool_calls_are_read_from_the_hook_input() {
    let call = |v: Value| tool_call(agents::named("claude"), v.to_string().as_bytes());
    assert_eq!(
        call(json!({"tool_name":"Bash","tool_input":{"command":"git push --force"}})),
        Some(Call::Shell("git push --force".into()))
    );
    assert_eq!(
        call(json!({"tool_name":"Edit","tool_input":{"file_path":"/r/Cargo.lock"}})),
        Some(Call::Write(vec!["/r/Cargo.lock".into()]))
    );
    assert_eq!(
        call(json!({"tool_name":"apply_patch","tool_input":{"command":
            "*** Begin Patch\n*** Update File: src/a.rs\n@@\n*** Add File: Cargo.lock\n*** End Patch"}})),
        Some(Call::Write(vec!["src/a.rs".into(), "Cargo.lock".into()]))
    );
    assert_eq!(
        call(json!({"tool_name":"Read","tool_input":{"file_path":"a"}})),
        None
    );
    // Antigravity CLI and IDE toolCall shapes
    assert_eq!(
        call(json!({"toolCall":{"name":"run_command","args":{"CommandLine":"git push --force"}}})),
        Some(Call::Shell("git push --force".into()))
    );
    assert_eq!(
        call(json!({"toolCall":{"name":"write_file","args":{"Path":"/r/Cargo.lock"}}})),
        Some(Call::Write(vec!["/r/Cargo.lock".into()]))
    );
    assert_eq!(
        call(json!({"toolCall":{"name":"edit_file","args":{"Path":"/r/src/lib.rs"}}})),
        Some(Call::Write(vec!["/r/src/lib.rs".into()]))
    );
    assert_eq!(
        call(
            json!({"toolCall":{"name":"replace_file_content","args":{"TargetFile":"/r/Cargo.lock"}}})
        ),
        Some(Call::Write(vec!["/r/Cargo.lock".into()]))
    );
    assert_eq!(tool_call(agents::named("claude"), b"not json"), None);
}

#[test]
fn kimi_write_and_edit_use_path_without_changing_claude_input() {
    for tool in ["Write", "Edit"] {
        let input = json!({"tool_name":tool,"tool_input":{"path":"/r/Cargo.lock"}}).to_string();
        assert_eq!(
            tool_call(agents::named("kimi"), input.as_bytes()),
            Some(Call::Write(vec!["/r/Cargo.lock".into()]))
        );
        assert_eq!(tool_call(agents::named("claude"), input.as_bytes()), None);
    }
}

#[test]
fn paths_are_made_repository_relative_or_dropped() {
    let root = Path::new("/w/repo");
    let cwd = Path::new("/w/repo/src");
    assert_eq!(
        repo_relative(root, cwd, "lib.rs").as_deref(),
        Some("src/lib.rs")
    );
    assert_eq!(
        repo_relative(root, cwd, "../Cargo.lock").as_deref(),
        Some("Cargo.lock")
    );
    assert_eq!(
        repo_relative(root, cwd, "/w/repo/./vendor/x").as_deref(),
        Some("vendor/x")
    );
    assert_eq!(repo_relative(root, cwd, "../../other/x"), None);
    assert_eq!(repo_relative(root, cwd, "/etc/passwd"), None);
    assert_eq!(repo_relative(root, cwd, ".."), None);
}

/// Another spelling of an existing file inside the checkout (here a link
/// to it; on Windows also a short name or different case) is inside.
#[cfg(unix)]
#[test]
fn another_spelling_of_an_existing_file_is_inside() {
    let temp = precept_test_support::tempdir().unwrap();
    let real = temp.path().join("real");
    std::fs::create_dir_all(real.join("docs")).unwrap();
    std::fs::write(real.join("docs/a.md"), "x").unwrap();
    std::os::unix::fs::symlink(&real, temp.path().join("alias")).unwrap();
    let root = real.canonicalize().unwrap();
    let alias = temp.path().join("alias/docs/a.md");
    assert_eq!(
        repo_relative(&root, Path::new("/"), alias.to_str().unwrap()).as_deref(),
        Some("docs/a.md")
    );
    // A missing file keeps the lexical answer: outside.
    let missing = temp.path().join("alias/docs/none.md");
    assert_eq!(
        repo_relative(&root, Path::new("/"), missing.to_str().unwrap()),
        None
    );
}

/// Windows names one file in several spellings (case here; short names
/// on hosted runners); the canonical comparison accepts them all.
#[cfg(windows)]
#[test]
fn another_case_of_an_existing_file_is_inside() {
    let temp = precept_test_support::tempdir().unwrap();
    let real = temp.path().join("Repo");
    std::fs::create_dir_all(real.join("docs")).unwrap();
    std::fs::write(real.join("docs/a.md"), "x").unwrap();
    let root = real.canonicalize().unwrap();
    let other = temp.path().join("REPO").join("DOCS").join("a.md");
    assert_eq!(
        repo_relative(&root, Path::new("C:\\"), other.to_str().unwrap()).as_deref(),
        Some("docs/a.md")
    );
}

#[cfg(windows)]
#[test]
fn verbatim_prefixes_do_not_hide_the_repository() {
    let root = Path::new(r"\\?\C:\w\repo");
    let cwd = Path::new(r"C:\w\repo\src");
    assert_eq!(
        repo_relative(root, cwd, "lib.rs").as_deref(),
        Some("src/lib.rs")
    );
    assert_eq!(
        repo_relative(root, cwd, r"C:\w\repo\docs\a.md").as_deref(),
        Some("docs/a.md")
    );
    assert_eq!(repo_relative(root, cwd, r"C:\other\x"), None);
}

#[test]
fn shapes_and_moments() {
    let denied = deny_output(agents::named("claude"), "no");
    assert_eq!(denied["hookSpecificOutput"]["permissionDecision"], "deny");
    assert_eq!(
        denied["hookSpecificOutput"]["permissionDecisionReason"],
        "no"
    );
    assert_eq!(
        deny_output(agents::named("antigravity"), "no"),
        json!({"decision": "deny", "reason": "no"})
    );
    assert_eq!(moment(br#"{"source":"compact"}"#), Moment::Compact);
    assert_eq!(moment(br#"{"source":"startup"}"#), Moment::Start);
    assert_eq!(moment(b"not json"), Moment::Start);
    assert_eq!(
        output(agents::named("claude"), "b")["hookSpecificOutput"]["additionalContext"],
        "b"
    );
    // WorkBuddy, WorkBuddy AI and CodeBuddy read Claude Code's full shape.
    for (vendor, label) in [
        (agents::named("workbuddy"), "workbuddy hook"),
        (agents::named("workbuddy_ai"), "workbuddy_ai hook"),
        (agents::named("codebuddy"), "codebuddy hook"),
    ] {
        assert_eq!(format!("{} hook", vendor.activity), label);
        assert_eq!(
            output(vendor, "b")["hookSpecificOutput"]["additionalContext"],
            "b"
        );
        assert_eq!(
            deny_output(vendor, "no")["hookSpecificOutput"]["permissionDecision"],
            "deny"
        );
        assert_eq!(
            read_output(vendor, "w"),
            Some(json!({
                "hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": "w"}
            }))
        );
        assert_eq!(
            compact_output(vendor, "n"),
            Some(json!({
                "hookSpecificOutput": {"hookEventName": "PreCompact", "additionalContext": "n"}
            }))
        );
    }
    assert_eq!(
        output(agents::named("antigravity"), "b"),
        json!({"injectSteps": [{"systemMessage": {"systemMessage": "b"}}]})
    );
    assert_eq!(
        compact_output(agents::named("claude"), "n"),
        Some(json!({
            "hookSpecificOutput": {"hookEventName": "PreCompact", "additionalContext": "n"}
        }))
    );
    assert_eq!(compact_output(agents::named("codex"), "n"), None);
    assert_eq!(compact_output(agents::named("antigravity"), "n"), None);
    assert_eq!(read_output(agents::named("codex"), "w"), None);
    assert_eq!(read_output(agents::named("antigravity"), "w"), None);
    assert_eq!(
        conversation(br#"{"conversationId":"conv-123"}"#).as_deref(),
        Some("conv-123")
    );
    let dir = std::env::temp_dir();
    let sub = dir.join(format!("precept-hook-{}", std::process::id()));
    std::fs::create_dir_all(&sub).unwrap();
    let input = |p: &std::path::Path| format!("{{\"cwd\":{}}}", Value::from(p.to_str().unwrap()));
    assert!(inside(&dir, input(&sub).as_bytes()));
    assert!(!inside(&sub, input(&dir).as_bytes()));
    let ws_input = format!(
        "{{\"workspacePaths\":[{}]}}",
        Value::from(sub.to_str().unwrap())
    );
    assert!(inside(&dir, ws_input.as_bytes()));
    assert!(!inside(&sub, br#"{"cwd":"/no/such/dir"}"#));
    std::fs::remove_dir(&sub).unwrap();
}

#[test]
fn session_end_uses_each_documented_stop_feedback_shape_once() {
    let note = "Precept: update or close the open work session.";
    for vendor in ["claude", "codex"] {
        assert_eq!(
            session_end_output(agents::named(vendor), note.into()),
            Some(Effect::Json(json!({"decision":"block","reason":note})))
        );
    }
    assert_eq!(
        session_end_output(agents::named("antigravity"), note.into()),
        Some(Effect::Json(json!({"decision":"continue","reason":note})))
    );
    for vendor in ["kimi", "qoder", "qoder_cn", "codebuddy"] {
        assert_eq!(
            session_end_output(agents::named(vendor), note.into()),
            Some(Effect::AgentMessage(note.into()))
        );
    }
    for vendor in ["workbuddy", "workbuddy_ai"] {
        assert_eq!(session_end_output(agents::named(vendor), note.into()), None);
    }
    assert!(stop_hook_active(br#"{"stop_hook_active":true}"#));
    assert!(!stop_hook_active(br#"{"stop_hook_active":false}"#));
    assert!(!stop_hook_active(b"not json"));
}

#[test]
fn session_end_reminds_only_about_a_session_left_without_updates() {
    let now = 10 * SESSION_END_STALE_MS;
    assert!(
        !stale(Some(now - 60_000), now),
        "updated a minute ago is current"
    );
    assert!(!stale(Some(now - SESSION_END_STALE_MS + 1), now));
    assert!(stale(Some(now - SESSION_END_STALE_MS), now));
    assert!(!stale(None, now), "unknown update time is never nagged");
}
