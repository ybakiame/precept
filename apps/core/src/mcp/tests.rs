use super::*;
fn agent(name: &str) -> Client {
    Client::Agent(precept_core::agents::named(name))
}
fn launch() -> Launch {
    Launch {
        name: "alpha".into(),
        shared: true,
        executable: Some("/usr/bin/precept-mcp".into()),
        args: [
            "--runtime-dir",
            "/home/u/.local/state/precept/runtime",
            "--endpoint",
            "/home/u/.local/state/precept/runtime/control.sock",
        ]
        .map(String::from)
        .to_vec(),
        project_args: [
            "--project",
            "alpha",
            "--capability-file",
            "/home/u/.local/state/precept/runtime/agent-alpha.cap",
        ]
        .map(String::from)
        .to_vec(),
        hook: Some("/usr/bin/precept-hook".into()),
        cwd: Some("/home/u/alpha".into()),
    }
}
#[test]
fn hooks_name_the_vendor_wrap_wsl_and_skip_other_clients() {
    let same = hook_snippet(agent("claude"), &launch(), &Host::Same).unwrap();
    assert!(same.starts_with("// ~/.claude/settings.json"));
    let json: serde_json::Value = serde_json::from_str(same.split_once('\n').unwrap().1).unwrap();
    let cmd = json["hooks"]["SessionStart"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap();
    assert!(cmd.starts_with("/usr/bin/precept-hook --vendor claude --runtime-dir "));
    assert!(cmd.ends_with("agent-alpha.cap"));
    let host = Host::WindowsToWsl {
        distribution: "archlinux".into(),
        user: "u".into(),
    };
    let win = hook_snippet(agent("codex"), &launch(), &host).unwrap();
    assert!(win.contains("wsl.exe -d archlinux -u u --exec /usr/bin/precept-hook --vendor codex"));
    assert!(hook_snippet(Client::Json, &launch(), &Host::Same).is_none());
    let none = Launch {
        hook: None,
        ..launch()
    };
    assert!(hook_snippet(agent("claude"), &none, &Host::Same).is_none());
}
#[test]
fn claude_code_gets_one_command_and_windows_wraps_wsl_exe() {
    let same = snippet(agent("claude"), &launch(), &Host::Same).unwrap();
    assert!(
        same.starts_with(
            "claude mcp add --scope user precept -- /usr/bin/precept-mcp --runtime-dir "
        )
    );
    assert!(
        same.ends_with(
            "--endpoint /home/u/.local/state/precept/runtime/control.sock --agent claude"
        )
    );
    assert!(!same.contains("--project"));
    let host = Host::WindowsToWsl {
        distribution: "archlinux".into(),
        user: "u".into(),
    };
    let win = snippet(agent("claude"), &launch(), &host).unwrap();
    assert!(win.contains("-- wsl.exe -d archlinux -u u --exec /usr/bin/precept-mcp --runtime-dir"));
    assert!(win.ends_with("--agent claude"));
}
#[test]
fn codex_toml_and_json_carry_the_same_command() {
    let host = Host::WindowsToWsl {
        distribution: "Ubuntu 24.04".into(),
        user: "u".into(),
    };
    let toml = snippet(agent("codex"), &launch(), &host).unwrap();
    assert!(toml.contains("[mcp_servers.\"precept\"]"));
    assert!(toml.contains("command = \"wsl.exe\""));
    assert!(toml.contains("\"Ubuntu 24.04\""));
    assert!(toml.contains("\"--agent\", \"codex\"]"));
    let json: serde_json::Value =
        serde_json::from_str(&snippet(Client::Json, &launch(), &Host::Same).unwrap()).unwrap();
    assert_eq!(
        json["mcpServers"]["precept"]["command"],
        "/usr/bin/precept-mcp"
    );
    let ag = snippet(agent("antigravity"), &launch(), &Host::Same).unwrap();
    assert!(ag.starts_with("# ~/.gemini/config/mcp_config.json: merge into its \"mcpServers\"\n"));
    assert!(ag.contains("\"precept\""));
    let ag_json: serde_json::Value = serde_json::from_str(ag.split_once('\n').unwrap().1).unwrap();
    assert!(
        ag_json["mcpServers"]["precept"]["args"]
            .as_array()
            .unwrap()
            .ends_with(&[
                serde_json::json!("--agent"),
                serde_json::json!("antigravity")
            ])
    );
    let ag_hook = hook_snippet(agent("antigravity"), &launch(), &Host::Same).unwrap();
    assert!(ag_hook.starts_with("// ~/.gemini/config/hooks.json"));
    assert!(ag_hook.contains("precept-alpha"));
    let generic_args = json["mcpServers"]["precept"]["args"].as_array().unwrap();
    assert_eq!(generic_args.len(), 4);
    assert!(!generic_args.iter().any(|a| a == "--agent"));
    // A shell word with a space is quoted.
    let claude = snippet(agent("claude"), &launch(), &host).unwrap();
    assert!(claude.contains("-d 'Ubuntu 24.04' -u u"));
}
#[test]
fn workbuddy_and_codebuddy_snippets_use_separate_hooks_and_mcp_files() {
    for (client, mcp_file, hook_file, vendor) in [
        (
            agent("workbuddy"),
            "~/.workbuddy/mcp.json",
            "~/.workbuddy/settings.json",
            "workbuddy",
        ),
        (
            agent("workbuddy_ai"),
            "~/.workbuddy-ai/mcp.json",
            "~/.workbuddy-ai/settings.json",
            "workbuddy_ai",
        ),
        (
            agent("codebuddy"),
            "~/.codebuddy/mcp.json",
            "~/.codebuddy/settings.json",
            "codebuddy",
        ),
    ] {
        let mcp = snippet(client, &launch(), &Host::Same).unwrap();
        assert!(mcp.starts_with(&format!("# {mcp_file}")), "{mcp}");
        let json: serde_json::Value =
            serde_json::from_str(mcp.split_once('\n').unwrap().1).unwrap();
        assert_eq!(
            json["mcpServers"]["precept"]["command"],
            "/usr/bin/precept-mcp"
        );
        assert!(
            json["mcpServers"]["precept"]["args"]
                .as_array()
                .unwrap()
                .ends_with(&[serde_json::json!("--agent"), serde_json::json!(vendor)])
        );
        let hook = hook_snippet(client, &launch(), &Host::Same).unwrap();
        assert!(hook.starts_with(&format!("// {hook_file}")), "{hook}");
        let json: serde_json::Value =
            serde_json::from_str(hook.split_once('\n').unwrap().1).unwrap();
        let cmd = json["hooks"]["SessionStart"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        assert!(cmd.starts_with(&format!("/usr/bin/precept-hook --vendor {vendor} ")));
    }
    assert_eq!(AGENTS.len(), 9);
    assert!(Client::all().any(|c| c == agent("workbuddy_ai")));
}
#[test]
fn kimi_snippets_use_mcp_json_and_toml_hooks() {
    let mcp = snippet(agent("kimi"), &launch(), &Host::Same).unwrap();
    assert!(mcp.starts_with("# ~/.kimi-code/mcp.json"));
    let json: serde_json::Value = serde_json::from_str(mcp.split_once('\n').unwrap().1).unwrap();
    assert_eq!(
        json["mcpServers"]["precept"]["command"],
        "/usr/bin/precept-mcp"
    );
    assert!(
        json["mcpServers"]["precept"]["args"]
            .as_array()
            .unwrap()
            .ends_with(&[serde_json::json!("--agent"), serde_json::json!("kimi")])
    );
    let hook = hook_snippet(agent("kimi"), &launch(), &Host::Same).unwrap();
    assert!(hook.starts_with("# ~/.kimi-code/config.toml\n[[hooks]]\n"));
    assert!(hook.contains("event = \"SessionStart\""));
    assert!(hook.contains("--vendor kimi"));
    assert!(hook.contains("timeout = 10"));
}
#[test]
fn no_executable_means_no_snippet() {
    let mut l = launch();
    l.executable = None;
    assert!(snippet(agent("codex"), &l, &Host::Same).is_none());
}
#[test]
fn qoder_clients_share_project_local_mcp_and_keep_user_hooks() {
    for (client, file, vendor) in [
        (agent("qoder"), "~/.qoder/settings.json", "qoder"),
        (agent("qoder_cn"), "~/.qoder-cn/settings.json", "qoder_cn"),
    ] {
        let mcp = snippet(client, &launch(), &Host::Same).unwrap();
        assert!(
            mcp.starts_with("# <project>/.qoder/settings.local.json"),
            "{mcp}"
        );
        let json: serde_json::Value =
            serde_json::from_str(mcp.split_once('\n').unwrap().1).unwrap();
        assert_eq!(
            json["mcpServers"]["precept"]["command"],
            "/usr/bin/precept-mcp"
        );
        assert_eq!(json["mcpServers"]["precept"]["cwd"], "/home/u/alpha");
        assert!(
            !json["mcpServers"]["precept"]["args"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--agent"),
            "shared Qoder project snippet must omit --agent"
        );
        let hook = hook_snippet(client, &launch(), &Host::Same).unwrap();
        assert!(hook.starts_with(&format!("// {file}")), "{hook}");
        let json: serde_json::Value =
            serde_json::from_str(hook.split_once('\n').unwrap().1).unwrap();
        let cmd = json["hooks"]["SessionStart"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap();
        assert!(cmd.starts_with(&format!("/usr/bin/precept-hook --vendor {vendor} ")));
        assert!(cmd.ends_with("agent-alpha.cap"));
    }
    assert!(
        snippet(
            agent("qoder"),
            &launch(),
            &Host::WindowsToWsl {
                distribution: "Ubuntu".into(),
                user: "u".into(),
            },
        )
        .is_none()
    );
}
