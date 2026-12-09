use super::*;
use precept_core::{agents::named, repo_fs::Repository};
use std::{collections::BTreeMap, fs};

fn launch(root: &str) -> Launch {
    Launch {
        command: "/usr/bin/precept-mcp".into(),
        args: vec!["--runtime-dir".into(), root.into()],
        cwd: None,
    }
}
fn digest(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|t| pointer::digest(t.as_bytes()))
}
fn target<'a>(project: &'a str, client: &'static Agent) -> ProjectTarget<'a> {
    ProjectTarget { client, project }
}

#[test]
fn json_clients_get_one_entry_and_lose_old_per_project_ones() {
    let dir = precept_test_support::tempdir().unwrap();
    let home = dir.path();
    let file = home.join(".claude.json");
    let theirs = r#"{"numStartups": 3, "mcpServers": {"other": {"command": "x", "args": []}, "precept-alpha": {"command": "/usr/bin/precept-mcp", "args": []}, "precept-beta": {"command": "/usr/bin/precept-mcp", "args": []}, "precept-theirs": {"command": "node", "args": []}}, "projects": {}}"#;
    fs::write(&file, theirs).unwrap();
    let l = launch("/r");
    let s = status(home, named("claude"), &l).unwrap();
    assert_eq!(s["file"], "~/.claude.json");
    assert_eq!(s["server"], "precept");
    assert_eq!(s["installed"], false);
    assert_eq!(s["legacy"], 2);
    assert_eq!(
        apply(home, named("claude"), &l, true, None),
        Err(Error::Conflict)
    );
    let on = apply(home, named("claude"), &l, true, digest(&file).as_deref()).unwrap();
    assert_eq!(on["current"], true);
    assert_eq!(on["legacy"], 0);
    let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(v["mcpServers"]["precept"]["type"], "stdio");
    assert_eq!(
        v["mcpServers"]["precept"]["args"],
        json!(["--runtime-dir", "/r", "--agent", "claude"])
    );
    assert!(v["mcpServers"].get("precept-alpha").is_none());
    assert!(v["mcpServers"].get("precept-beta").is_none());
    // Someone else's server that happens to share the prefix stays.
    assert_eq!(v["mcpServers"]["precept-theirs"]["command"], "node");
    assert_eq!(v["mcpServers"]["other"]["command"], "x");
    assert_eq!(v["numStartups"], 3);
    assert!(home.join(".claude.json.precept.bak").exists());
    let again = apply(home, named("claude"), &l, true, digest(&file).as_deref()).unwrap();
    assert_eq!(again["action"], "unchanged");
    let off = apply(home, named("claude"), &l, false, digest(&file).as_deref()).unwrap();
    assert_eq!(off["installed"], false);
    let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        v["mcpServers"],
        json!({"other":{"command":"x","args":[]},"precept-theirs":{"command":"node","args":[]}})
    );

    // Not JSON: reported, never written.
    fs::write(&file, "{nope").unwrap();
    assert_eq!(
        status(home, named("claude"), &l).unwrap()["malformed"],
        true
    );
    assert_eq!(
        apply(home, named("claude"), &l, true, digest(&file).as_deref()),
        Err(Error::InvalidRequest)
    );
}

#[test]
fn codex_toml_changes_only_precepts_tables() {
    let dir = precept_test_support::tempdir().unwrap();
    let home = dir.path();
    fs::create_dir_all(home.join(".codex")).unwrap();
    let file = home.join(".codex/config.toml");
    let theirs = "model = \"gpt\"\n\n[mcp_servers.node]\ncommand = \"node\"\n\n[mcp_servers.\"precept-alpha\"]\ncommand = \"/usr/bin/precept-mcp\"\nargs = []\n\n# their comment\n[profiles.fast]\nmodel = \"mini\"\n";
    fs::write(&file, theirs).unwrap();
    let l = launch("/home/u/it's here");
    assert_eq!(status(home, named("codex"), &l).unwrap()["legacy"], 1);
    let on = apply(home, named("codex"), &l, true, digest(&file).as_deref()).unwrap();
    assert_eq!(on["current"], true);
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("model = \"gpt\"\n\n[mcp_servers.node]\ncommand = \"node\"\n\n# their comment\n[profiles.fast]\nmodel = \"mini\"\n\n[mcp_servers.\"precept\"]\n"), "{text}");
    let parsed: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(
        parsed["mcp_servers"]["precept"]["args"],
        toml::Value::Array(vec![
            "--runtime-dir".into(),
            "/home/u/it's here".into(),
            "--agent".into(),
            "codex".into(),
        ])
    );
    assert!(!text.contains("precept-alpha"));
    let off = apply(home, named("codex"), &l, false, digest(&file).as_deref()).unwrap();
    assert_eq!(off["installed"], false);
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "model = \"gpt\"\n\n[mcp_servers.node]\ncommand = \"node\"\n\n# their comment\n[profiles.fast]\nmodel = \"mini\"\n"
    );
    // An inline table Precept cannot edit as text: refused, untouched.
    let inline = "mcp_servers = { node = { command = \"node\" } }\n";
    fs::write(&file, inline).unwrap();
    assert_eq!(
        apply(home, named("codex"), &l, true, digest(&file).as_deref()),
        Err(Error::InvalidRequest)
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), inline);
}

#[test]
fn json_mcp_entries_are_written_to_each_clients_own_mcp_json() {
    for (client, file, name) in [
        (named("kimi"), ".kimi-code/mcp.json", "kimi"),
        (named("workbuddy"), ".workbuddy/mcp.json", "workbuddy"),
        (
            named("workbuddy_ai"),
            ".workbuddy-ai/mcp.json",
            "workbuddy_ai",
        ),
        (named("codebuddy"), ".codebuddy/mcp.json", "codebuddy"),
    ] {
        assert_eq!(serde_json::to_value(client).unwrap(), json!(name));
        let dir = precept_test_support::tempdir().unwrap();
        let home = dir.path();
        let path = home.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            r#"{"mcpServers":{"other":{"url":"https://example.com/mcp"}},"disabledMcpServers":[]}"#,
        )
        .unwrap();
        let l = launch("/r");
        let s = status(home, client, &l).unwrap();
        assert_eq!(s["file"], format!("~/{file}"));
        assert_eq!(s["client"], name);
        assert_eq!(s["installed"], false);
        let on = apply(home, client, &l, true, digest(&path).as_deref()).unwrap();
        assert_eq!(on["action"], "added");
        assert_eq!(on["current"], true);
        let text = fs::read_to_string(&path).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            v["mcpServers"]["precept"]["command"],
            "/usr/bin/precept-mcp"
        );
        assert_eq!(
            v["mcpServers"]["precept"]["args"],
            json!(["--runtime-dir", "/r", "--agent", name])
        );
        assert!(v["mcpServers"]["precept"].get("type").is_none());
        assert_eq!(v["mcpServers"]["other"]["url"], "https://example.com/mcp");
        assert_eq!(v["disabledMcpServers"], json!([]));
        assert!(home.join(format!("{file}.precept.bak")).exists());
        let off = apply(home, client, &l, false, digest(&path).as_deref()).unwrap();
        assert_eq!(off["installed"], false);
        let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            v["mcpServers"],
            json!({"other": {"url": "https://example.com/mcp"}})
        );
    }
}

#[test]
fn qoder_project_mcp_uses_cwd_and_migrates_both_user_files() {
    let temp = precept_test_support::tempdir().unwrap();
    let home = temp.path().join("home");
    let root = temp.path().join("checkout");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&root).unwrap();
    let repository = Repository::open(&root).unwrap();
    for (dir, vendor) in [(".qoder", "qoder"), (".qoder-cn", "qoder_cn")] {
        let path = home.join(dir).join("settings.json");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            &path,
            json!({
                "theme":"dark",
                "hooks":{"SessionStart":[{"hooks":[{"type":"command","command":format!("precept-hook --vendor {vendor}"),"timeout":10}]}]},
                "mcpServers":{
                    "other":{"command":"node","args":[]},
                    "precept":{"command":"/old/precept-mcp","args":[]}
                }
            })
            .to_string(),
        )
        .unwrap();
    }
    let launch = Launch {
        command: "/usr/bin/precept-mcp".into(),
        args: vec![
            "--runtime-dir".into(),
            "/run/precept".into(),
            "--endpoint".into(),
            "precept".into(),
        ],
        cwd: Some(root.to_string_lossy().into_owned()),
    };
    let status =
        project_status(&home, &repository, target("alpha", named("qoder")), &launch).unwrap();
    assert_eq!(status["file"], PROJECT_FILE);
    assert_eq!(status["project"], "alpha");
    assert_eq!(status["cwd"], root.to_string_lossy().as_ref());
    assert_eq!(status["installed"], false);
    assert_eq!(status["migration"], "pending");
    assert_eq!(status["legacy_users"]["qoder"]["installed"], true);
    assert_eq!(status["legacy_users"]["qoder_cn"]["installed"], true);
    let legacy: BTreeMap<_, _> = status["legacy_users"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, user)| (name.clone(), user["sha256"].as_str().map(str::to_owned)))
        .collect();
    let on = project_apply(
        &home,
        &repository,
        target("alpha", named("qoder")),
        &launch,
        true,
        None,
        &legacy,
        &|_: &str| Ok(()),
    )
    .unwrap();
    assert_eq!(on["action"], "added");
    assert_eq!(on["current"], true);
    assert_eq!(on["migration"], "clean");
    assert!(on["migration_written"]["qoder"].is_string());
    assert!(on["migration_written"]["qoder_cn"].is_string());
    let project: Value =
        serde_json::from_str(&fs::read_to_string(root.join(PROJECT_FILE)).unwrap()).unwrap();
    assert_eq!(
        project["mcpServers"]["precept"]["cwd"],
        root.to_string_lossy().as_ref()
    );
    assert_eq!(
        project["mcpServers"]["precept"]["command"],
        "/usr/bin/precept-mcp"
    );
    assert_eq!(
        project["mcpServers"]["precept"]["args"],
        json!([
            "--runtime-dir",
            "/run/precept",
            "--endpoint",
            "precept",
            "--binding-source",
            "config"
        ])
    );
    for dir in [".qoder", ".qoder-cn"] {
        let path = home.join(dir).join("settings.json");
        let user: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(user["theme"], "dark");
        assert!(user["hooks"]["SessionStart"].is_array());
        assert!(user["mcpServers"].get("precept").is_none());
        assert_eq!(user["mcpServers"]["other"]["command"], "node");
        assert!(path.with_file_name("settings.json.precept.bak").exists());
    }

    let stale = Launch {
        cwd: Some("/old/checkout".into()),
        ..launch.clone()
    };
    let current =
        project_status(&home, &repository, target("alpha", named("qoder")), &launch).unwrap();
    let legacy: BTreeMap<_, _> = current["legacy_users"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, user)| (name.clone(), user["sha256"].as_str().map(str::to_owned)))
        .collect();
    project_apply(
        &home,
        &repository,
        target("alpha", named("qoder")),
        &stale,
        true,
        current["sha256"].as_str(),
        &legacy,
        &|_: &str| Ok(()),
    )
    .unwrap();
    let status = project_status(
        &home,
        &repository,
        target("alpha", named("qoder_cn")),
        &launch,
    )
    .unwrap();
    assert_eq!(status["current"], false);
    let digest = status["sha256"].as_str().unwrap().to_owned();
    let legacy: BTreeMap<_, _> = status["legacy_users"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, user)| (name.clone(), user["sha256"].as_str().map(str::to_owned)))
        .collect();
    let before = fs::read_to_string(root.join(PROJECT_FILE)).unwrap();
    let kept = std::cell::RefCell::new(None);
    let updated = project_apply(
        &home,
        &repository,
        target("alpha", named("qoder_cn")),
        &launch,
        true,
        Some(&digest),
        &legacy,
        &|old: &str| {
            *kept.borrow_mut() = Some(old.to_owned());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(updated["action"], "updated");
    assert_eq!(updated["current"], true);
    // The replaced file goes to the backup writer, never into the checkout.
    assert_eq!(kept.borrow().as_deref(), Some(before.as_str()));
    assert!(!root.join(format!("{PROJECT_FILE}.precept.bak")).exists());

    let status =
        project_status(&home, &repository, target("alpha", named("qoder")), &launch).unwrap();
    let digest = status["sha256"].as_str().unwrap().to_owned();
    fs::write(root.join(PROJECT_FILE), "{}\n").unwrap();
    assert_eq!(
        project_apply(
            &home,
            &repository,
            target("alpha", named("qoder")),
            &launch,
            true,
            Some(&digest),
            &BTreeMap::new(),
            &|_: &str| Ok(())
        ),
        Err(Error::Conflict)
    );
    fs::write(root.join(PROJECT_FILE), "{bad").unwrap();
    let malformed =
        project_status(&home, &repository, target("alpha", named("qoder")), &launch).unwrap();
    assert_eq!(malformed["malformed"], true);
    assert_eq!(
        project_apply(
            &home,
            &repository,
            target("alpha", named("qoder")),
            &launch,
            true,
            malformed["sha256"].as_str(),
            &BTreeMap::new(),
            &|_: &str| Ok(())
        ),
        Err(Error::InvalidRequest)
    );
}

#[test]
fn qoder_project_apply_keeps_pending_when_user_cleanup_cannot_be_read() {
    let temp = precept_test_support::tempdir().unwrap();
    let home = temp.path().join("home");
    let root = temp.path().join("checkout");
    fs::create_dir_all(home.join(".qoder/settings.json")).unwrap();
    fs::create_dir_all(&root).unwrap();
    let repository = Repository::open(&root).unwrap();
    let launch = Launch {
        command: "/usr/bin/precept-mcp".into(),
        args: vec![],
        cwd: Some(root.to_string_lossy().into_owned()),
    };
    let status =
        project_status(&home, &repository, target("alpha", named("qoder")), &launch).unwrap();
    assert_eq!(status["migration"], "pending");
    assert_eq!(
        status["legacy_users"]["qoder"]["error"],
        Error::UnsafeRuntime.to_string()
    );
    let applied = project_apply(
        &home,
        &repository,
        target("alpha", named("qoder")),
        &launch,
        true,
        None,
        &BTreeMap::new(),
        &|_: &str| Ok(()),
    )
    .unwrap();
    assert_eq!(applied["action"], "added");
    assert_eq!(applied["migration"], "pending");
    assert_eq!(
        applied["legacy_users"]["qoder"]["error"],
        Error::UnsafeRuntime.to_string()
    );
    assert!(root.join(PROJECT_FILE).is_file());
}

#[test]
fn qoder_project_mcp_is_isolated_per_registered_root() {
    let temp = precept_test_support::tempdir().unwrap();
    let home = temp.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let alpha = temp.path().join("alpha");
    let beta = temp.path().join("beta");
    fs::create_dir_all(&alpha).unwrap();
    fs::create_dir_all(&beta).unwrap();
    let alpha_repo = Repository::open(&alpha).unwrap();
    let beta_repo = Repository::open(&beta).unwrap();
    for (project, root, repository) in [("alpha", &alpha, &alpha_repo), ("beta", &beta, &beta_repo)]
    {
        let launch = Launch {
            command: "/usr/bin/precept-mcp".into(),
            args: vec![],
            cwd: Some(root.to_string_lossy().into_owned()),
        };
        project_apply(
            &home,
            repository,
            target(project, named("qoder")),
            &launch,
            true,
            None,
            &BTreeMap::new(),
            &|_: &str| Ok(()),
        )
        .unwrap();
    }
    let alpha: Value =
        serde_json::from_str(&fs::read_to_string(alpha.join(PROJECT_FILE)).unwrap()).unwrap();
    let beta: Value =
        serde_json::from_str(&fs::read_to_string(beta.join(PROJECT_FILE)).unwrap()).unwrap();
    assert_ne!(
        alpha["mcpServers"]["precept"]["cwd"],
        beta["mcpServers"]["precept"]["cwd"]
    );
}

#[test]
fn antigravity_json_config_adds_cleans_legacy_backs_up_and_removes() {
    let dir = precept_test_support::tempdir().unwrap();
    let home = dir.path();
    fs::create_dir_all(home.join(".gemini/config")).unwrap();
    let file = home.join(".gemini/config/mcp_config.json");
    let theirs = r#"{"mcpServers": {"other": {"url": "https://example.com/mcp"}, "precept-alpha": {"command": "/old/precept-mcp", "args": []}}}"#;
    fs::write(&file, theirs).unwrap();
    let l = launch("/r");
    let s = status(home, named("antigravity"), &l).unwrap();
    assert_eq!(s["file"], "~/.gemini/config/mcp_config.json");
    assert_eq!(s["installed"], false);
    assert_eq!(s["legacy"], 1);
    let on = apply(
        home,
        named("antigravity"),
        &l,
        true,
        digest(&file).as_deref(),
    )
    .unwrap();
    assert_eq!(on["action"], "added");
    assert_eq!(on["current"], true);
    assert_eq!(on["legacy"], 0);
    assert!(
        home.join(".gemini/config/mcp_config.json.precept.bak")
            .exists()
    );
    let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        v["mcpServers"]["precept"]["command"],
        "/usr/bin/precept-mcp"
    );
    assert_eq!(
        v["mcpServers"]["precept"]["args"],
        json!(["--runtime-dir", "/r", "--agent", "antigravity"])
    );
    assert!(v["mcpServers"]["precept"].get("type").is_none());
    assert!(v["mcpServers"].get("precept-alpha").is_none());
    assert_eq!(v["mcpServers"]["other"]["url"], "https://example.com/mcp");
    let again = apply(
        home,
        named("antigravity"),
        &l,
        true,
        digest(&file).as_deref(),
    )
    .unwrap();
    assert_eq!(again["action"], "unchanged");
    let off = apply(
        home,
        named("antigravity"),
        &l,
        false,
        digest(&file).as_deref(),
    )
    .unwrap();
    assert_eq!(off["action"], "removed");
    assert_eq!(off["installed"], false);
    let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(
        v["mcpServers"],
        json!({"other": {"url": "https://example.com/mcp"}})
    );
}

#[test]
fn entry_without_agent_flag_is_outdated_and_rewritten_with_agent() {
    let dir = precept_test_support::tempdir().unwrap();
    let home = dir.path();
    let l = launch("/r");

    // Claude JSON without --agent.
    let claude = home.join(".claude.json");
    fs::write(
        &claude,
        json!({"mcpServers":{"precept":{"type":"stdio","command":"/usr/bin/precept-mcp","args":["--runtime-dir","/r"],"env":{}}}}).to_string(),
    )
    .unwrap();
    let st = status(home, named("claude"), &l).unwrap();
    assert_eq!(st["installed"], true);
    assert_eq!(st["current"], false);
    let updated = apply(home, named("claude"), &l, true, st["sha256"].as_str()).unwrap();
    assert_eq!(updated["action"], "added");
    assert_eq!(updated["current"], true);
    let v: Value = serde_json::from_str(&fs::read_to_string(&claude).unwrap()).unwrap();
    assert_eq!(
        v["mcpServers"]["precept"]["args"],
        json!(["--runtime-dir", "/r", "--agent", "claude"])
    );

    // Codex TOML without --agent.
    let codex = home.join(".codex/config.toml");
    fs::create_dir_all(codex.parent().unwrap()).unwrap();
    fs::write(
        &codex,
        "[mcp_servers.\"precept\"]\ncommand = \"/usr/bin/precept-mcp\"\nargs = [\"--runtime-dir\", \"/r\"]\n",
    )
    .unwrap();
    let st = status(home, named("codex"), &l).unwrap();
    assert_eq!(st["installed"], true);
    assert_eq!(st["current"], false);
    let updated = apply(home, named("codex"), &l, true, st["sha256"].as_str()).unwrap();
    assert_eq!(updated["current"], true);
    let table: toml::Table = toml::from_str(&fs::read_to_string(&codex).unwrap()).unwrap();
    assert_eq!(
        table["mcp_servers"]["precept"]["args"],
        toml::Value::Array(vec![
            "--runtime-dir".into(),
            "/r".into(),
            "--agent".into(),
            "codex".into(),
        ])
    );

    // Plain mcpServers JSON (WorkBuddy) without --agent.
    let wb = home.join(".workbuddy/mcp.json");
    fs::create_dir_all(wb.parent().unwrap()).unwrap();
    fs::write(
        &wb,
        json!({"mcpServers":{"precept":{"command":"/usr/bin/precept-mcp","args":["--runtime-dir","/r"]}}})
            .to_string(),
    )
    .unwrap();
    let st = status(home, named("workbuddy"), &l).unwrap();
    assert_eq!(st["installed"], true);
    assert_eq!(st["current"], false);
    let updated = apply(home, named("workbuddy"), &l, true, st["sha256"].as_str()).unwrap();
    assert_eq!(updated["current"], true);
    let v: Value = serde_json::from_str(&fs::read_to_string(&wb).unwrap()).unwrap();
    assert_eq!(
        v["mcpServers"]["precept"]["args"],
        json!(["--runtime-dir", "/r", "--agent", "workbuddy"])
    );
}
