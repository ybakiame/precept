use super::*;
use precept_core::agents::{AGENTS, named};

fn launch(root: &Path) -> HookLaunch {
    HookLaunch {
        hook: "/usr/bin/precept-hook".into(),
        runtime_dir: "/run/x".into(),
        endpoint: "/run/x/control.sock".into(),
        capability: "/run/x/agent-alpha.cap".into(),
        root: root.into(),
    }
}

#[test]
fn hooks_keep_other_settings_and_hooks_in_place_and_are_reversible() {
    let home = precept_test_support::tempdir().unwrap();
    let home = home.path();
    let cmd = command(
        &launch(Path::new("/home/u/my repo")),
        named("claude"),
        "alpha",
        HookEvent::SessionStart,
    );
    assert!(cmd.starts_with(&format!(
        "/usr/bin/precept-hook --vendor claude --project alpha --root {}",
        word("/home/u/my repo")
    )));
    let s = hook_status(
        home,
        named("claude"),
        "alpha",
        &cmd,
        HookEvent::SessionStart,
    )
    .unwrap();
    assert_eq!(s["installed"], false);
    assert_eq!(s["file"], "~/.claude/settings.json");
    // Absent file: created owner-only with just our entry.
    let added = hook_apply(
        home,
        named("claude"),
        "alpha",
        &cmd,
        true,
        None,
        HookEvent::SessionStart,
    )
    .unwrap();
    assert_eq!(added["action"], "added");
    assert_eq!(added["current"], true);
    let file = home.join(".claude/settings.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let d = added["sha256"].as_str().unwrap().to_owned();
    assert_eq!(
        hook_apply(
            home,
            named("claude"),
            "alpha",
            &cmd,
            true,
            Some(&d),
            HookEvent::SessionStart
        )
        .unwrap()["action"],
        "unchanged"
    );
    // An existing file: other keys, order and hooks stay.
    let theirs = "{\n  \"model\": \"opus\",\n  \"hooks\": {\n    \"SessionStart\": [{\"matcher\": \"startup\", \"hooks\": [{\"type\": \"command\", \"command\": \"echo hi\"}]}],\n    \"Stop\": []\n  },\n  \"theme\": \"dark\"\n}\n";
    fs::write(&file, theirs).unwrap();
    let d = pointer::digest(theirs.as_bytes());
    assert_eq!(
        hook_apply(
            home,
            named("claude"),
            "alpha",
            &cmd,
            true,
            Some("0".repeat(64).as_str()),
            HookEvent::SessionStart
        ),
        Err(Error::Conflict)
    );
    let added = hook_apply(
        home,
        named("claude"),
        "alpha",
        &cmd,
        true,
        Some(&d),
        HookEvent::SessionStart,
    )
    .unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.find("model").unwrap() < text.find("hooks").unwrap());
    assert!(text.find("hooks").unwrap() < text.find("theme").unwrap());
    assert!(text.contains("echo hi") && text.contains("\"Stop\""));
    assert_eq!(
        fs::read_to_string(home.join(".claude/settings.json.precept.bak")).unwrap(),
        theirs
    );
    // Another project's entry stays when alpha is removed.
    let beta = command(
        &launch(Path::new("/b")),
        named("claude"),
        "beta",
        HookEvent::SessionStart,
    );
    let d = added["sha256"].as_str().unwrap().to_owned();
    let both = hook_apply(
        home,
        named("claude"),
        "beta",
        &beta,
        true,
        Some(&d),
        HookEvent::SessionStart,
    )
    .unwrap();
    let d = both["sha256"].as_str().unwrap().to_owned();
    let removed = hook_apply(
        home,
        named("claude"),
        "alpha",
        &cmd,
        false,
        Some(&d),
        HookEvent::SessionStart,
    )
    .unwrap();
    assert_eq!(removed["installed"], false);
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("--project beta") && !text.contains("--project alpha"));
    assert!(text.contains("echo hi"));
    // Not JSON: refused, untouched.
    fs::write(home.join(".codex"), "").ok();
    fs::create_dir_all(home.join(".codex2")).unwrap();
    let codex = home.join(".codex");
    let _ = fs::remove_file(&codex);
    fs::create_dir_all(&codex).unwrap();
    fs::write(codex.join("hooks.json"), "{nope").unwrap();
    let s = hook_status(home, named("codex"), "alpha", &cmd, HookEvent::SessionStart).unwrap();
    assert_eq!(s["malformed"], true);
    let d = s["sha256"].as_str().unwrap().to_owned();
    assert_eq!(
        hook_apply(
            home,
            named("codex"),
            "alpha",
            &cmd,
            true,
            Some(&d),
            HookEvent::SessionStart
        ),
        Err(Error::InvalidRequest)
    );
    assert_eq!(
        fs::read_to_string(codex.join("hooks.json")).unwrap(),
        "{nope"
    );
}

#[test]
fn gate_entries_sit_beside_session_start_and_leave_independently() {
    for vendor in AGENTS {
        let dir = precept_test_support::tempdir().unwrap();
        let home = dir.path();
        let l = launch(Path::new("/r"));
        let start = command(&l, vendor, "alpha", HookEvent::SessionStart);
        let gate = command(&l, vendor, "alpha", HookEvent::PreTool);
        assert!(gate.ends_with("--event pre-tool"));
        let digest = |e| {
            hook_status(home, vendor, "alpha", "", e).unwrap()["sha256"]
                .as_str()
                .map(str::to_owned)
        };
        hook_apply(
            home,
            vendor,
            "alpha",
            &start,
            true,
            None,
            HookEvent::SessionStart,
        )
        .unwrap();
        let d = digest(HookEvent::SessionStart);
        let added = hook_apply(
            home,
            vendor,
            "alpha",
            &gate,
            true,
            d.as_deref(),
            HookEvent::PreTool,
        )
        .unwrap();
        assert_eq!(added["installed"], true, "{vendor:?}");
        assert_eq!(added["current"], true);
        let raw = fs::read_to_string(config_file(home, vendor)).unwrap();
        assert!(
            raw.contains(HookEvent::PreTool.key()) && raw.contains(HookEvent::SessionStart.key())
        );
        if let Some(matcher) = HookEvent::PreTool.matcher(vendor) {
            assert!(raw.contains(matcher), "{vendor:?}");
        }
        let start_status =
            hook_status(home, vendor, "alpha", &start, HookEvent::SessionStart).unwrap();
        assert_eq!(start_status["current"], true, "{vendor:?}");
        // Removing the gate keeps the briefing.
        let d = digest(HookEvent::PreTool);
        hook_apply(
            home,
            vendor,
            "alpha",
            &gate,
            false,
            d.as_deref(),
            HookEvent::PreTool,
        )
        .unwrap();
        let raw = fs::read_to_string(config_file(home, vendor)).unwrap();
        assert!(!raw.contains(HookEvent::PreTool.key()), "{vendor:?}");
        assert!(!raw.contains("pre-tool"));
        assert_eq!(
            hook_status(home, vendor, "alpha", &start, HookEvent::SessionStart).unwrap()["current"],
            true
        );
    }
}

#[test]
fn workbuddy_and_codebuddy_vendors_use_their_own_data_roots_and_claude_shape() {
    for (vendor, dir_name, name) in [
        (named("workbuddy"), ".workbuddy", "workbuddy"),
        (named("workbuddy_ai"), ".workbuddy-ai", "workbuddy_ai"),
        (named("codebuddy"), ".codebuddy", "codebuddy"),
    ] {
        assert_eq!(vendor.name, name);
        assert_eq!(serde_json::to_value(vendor).unwrap(), json!(name));
        assert_eq!(
            (vendor.hook_dir, vendor.hook_file),
            (dir_name, "settings.json")
        );
        assert!(vendor.full_events);
        assert_eq!(
            HookEvent::PreTool.matcher(vendor),
            Some("Bash|Write|Edit|MultiEdit|NotebookEdit")
        );
        let dir = precept_test_support::tempdir().unwrap();
        let home = dir.path();
        let file = config_file(home, vendor);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(
            &file,
            r#"{"theme":"dark","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo other"}]}]}}"#,
        )
        .unwrap();
        let l = launch(Path::new("/r"));
        for event in HookEvent::ALL
            .into_iter()
            .filter(|event| event.supported(vendor))
        {
            let cmd = command(&l, vendor, "alpha", event);
            let d = hook_status(home, vendor, "alpha", &cmd, event).unwrap()["sha256"]
                .as_str()
                .map(str::to_owned);
            let on = hook_apply(home, vendor, "alpha", &cmd, true, d.as_deref(), event).unwrap();
            assert_eq!(on["installed"], true, "{name} {event:?}");
            assert_eq!(on["file"], format!("~/{dir_name}/settings.json"));
        }
        let text = fs::read_to_string(&file).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["theme"], "dark");
        assert_eq!(
            v["hooks"]["SessionStart"][0]["hooks"][0]["command"],
            "echo other"
        );
        for key in [
            "SessionStart",
            "PreToolUse",
            "PostToolUse",
            "PreCompact",
            "UserPromptSubmit",
        ] {
            assert!(v["hooks"][key].is_array(), "{name} {key}");
        }
        assert!(v["hooks"]["UserPromptSubmit"][0].get("matcher").is_none());
        if vendor.session_end {
            assert!(v["hooks"]["Stop"].is_array(), "{name} Stop");
            assert!(text.contains("--event session-end"));
        } else {
            assert!(v["hooks"].get("Stop").is_none());
        }
        assert!(text.contains("--event prompt"));
        assert!(text.contains(&format!("--vendor {name} --project alpha")));
        assert!(
            home.join(format!("{dir_name}/settings.json.precept.bak"))
                .exists()
        );
    }
}

#[test]
fn antigravity_named_hooks_keep_other_hooks_and_separate_events() {
    let dir = precept_test_support::tempdir().unwrap();
    let home = dir.path();
    let gemini = home.join(".gemini/config");
    fs::create_dir_all(&gemini).unwrap();
    let file = gemini.join("hooks.json");
    let theirs = "{\n  \"other-tool\": {\n    \"SessionStart\": [{\"type\": \"command\", \"command\": \"echo other\"}]\n  }\n}\n";
    fs::write(&file, theirs).unwrap();
    let l = launch(Path::new("/r"));
    let start = command(&l, named("antigravity"), "alpha", HookEvent::SessionStart);
    let gate = command(&l, named("antigravity"), "alpha", HookEvent::PreTool);
    let d = hook_status(
        home,
        named("antigravity"),
        "alpha",
        &start,
        HookEvent::SessionStart,
    )
    .unwrap()["sha256"]
        .as_str()
        .map(str::to_owned);
    let s1 = hook_apply(
        home,
        named("antigravity"),
        "alpha",
        &start,
        true,
        d.as_deref(),
        HookEvent::SessionStart,
    )
    .unwrap();
    assert_eq!(s1["action"], "added");
    assert_eq!(s1["current"], true);
    let s2 = hook_apply(
        home,
        named("antigravity"),
        "alpha",
        &gate,
        true,
        s1["sha256"].as_str(),
        HookEvent::PreTool,
    )
    .unwrap();
    assert_eq!(s2["action"], "added");
    assert_eq!(s2["current"], true);
    let parsed: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        parsed["other-tool"]["SessionStart"][0]["command"],
        "echo other"
    );
    assert_eq!(parsed["precept-alpha"]["SessionStart"][0]["command"], start);
    assert_eq!(
        parsed["precept-alpha"]["PreToolUse"][0]["matcher"],
        HookEvent::PreTool.matcher(named("antigravity")).unwrap()
    );
    assert_eq!(
        parsed["precept-alpha"]["PreToolUse"][0]["hooks"][0]["command"],
        gate
    );
    assert!(gemini.join("hooks.json.precept.bak").exists());
    // Refresh rewrites outdated command to the current command.
    let stale_start = start.replacen("/usr/bin/precept-hook", "/old/bin/precept-hook", 1);
    let stale_text = fs::read_to_string(&file)
        .unwrap()
        .replace(&start, &stale_start);
    fs::write(&file, &stale_text).unwrap();
    let stale_sha = pointer::digest(stale_text.as_bytes());
    let refreshed = hook_refresh(
        home,
        named("antigravity"),
        &[("alpha".into(), HookEvent::SessionStart, start.clone())],
        Some(&stale_sha),
        None,
    )
    .unwrap();
    assert_eq!(refreshed.0, 1);
    let after_refresh = hook_status(
        home,
        named("antigravity"),
        "alpha",
        &start,
        HookEvent::SessionStart,
    )
    .unwrap();
    assert_eq!(after_refresh["current"], true);
    // Remove SessionStart keeps PreToolUse; remove PreToolUse cleans precept-alpha.
    let s3 = hook_apply(
        home,
        named("antigravity"),
        "alpha",
        &start,
        false,
        after_refresh["sha256"].as_str(),
        HookEvent::SessionStart,
    )
    .unwrap();
    assert_eq!(s3["installed"], false);
    let parsed: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert!(parsed["precept-alpha"].get("SessionStart").is_none());
    assert!(parsed["precept-alpha"].get("PreToolUse").is_some());
    let s4 = hook_apply(
        home,
        named("antigravity"),
        "alpha",
        &gate,
        false,
        s3["sha256"].as_str(),
        HookEvent::PreTool,
    )
    .unwrap();
    assert_eq!(s4["installed"], false);
    let parsed: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert!(parsed.get("precept-alpha").is_none());
    assert_eq!(
        parsed["other-tool"]["SessionStart"][0]["command"],
        "echo other"
    );
}

#[test]
fn session_end_entries_are_independent_and_only_offered_where_supported() {
    for vendor in AGENTS {
        let dir = precept_test_support::tempdir().unwrap();
        let home = dir.path();
        let l = launch(Path::new("/r"));
        let event = HookEvent::SessionEnd;
        assert_eq!(event.supported(vendor), vendor.session_end);
        let cmd = command(&l, vendor, "alpha", event);
        assert!(cmd.ends_with("--event session-end"));
        if !vendor.session_end {
            continue;
        }
        let start = command(&l, vendor, "alpha", HookEvent::SessionStart);
        let started = hook_apply(
            home,
            vendor,
            "alpha",
            &start,
            true,
            None,
            HookEvent::SessionStart,
        )
        .unwrap();
        let added = hook_apply(
            home,
            vendor,
            "alpha",
            &cmd,
            true,
            started["sha256"].as_str(),
            event,
        )
        .unwrap();
        assert_eq!(added["installed"], true, "{vendor:?}");
        let raw = fs::read_to_string(config_file(home, vendor)).unwrap();
        assert!(raw.contains("\"Stop\""), "{vendor:?}");
        assert!(raw.contains("session-end"), "{vendor:?}");
        assert!(raw.contains("SessionStart"), "{vendor:?}");
        let removed = hook_apply(
            home,
            vendor,
            "alpha",
            &cmd,
            false,
            added["sha256"].as_str(),
            event,
        )
        .unwrap();
        assert_eq!(removed["installed"], false);
        let raw = fs::read_to_string(config_file(home, vendor)).unwrap();
        assert!(!raw.contains("session-end"));
        assert!(raw.contains("SessionStart"));
    }
}
