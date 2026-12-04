use super::*;
use crate::{
    Model, Phase,
    i18n::Msg,
    mcp::{HookState, Hooks, Pointer},
};

fn ready() -> Model {
    let mut m = Model::loading();
    let mut data = crate::Snapshot::fixture();
    data.directory = vec![crate::ProjectEntry {
        name: "alpha".into(),
        label: None,
        root: "/home/u/alpha".into(),
        state: "ready".into(),
        agents: true,
        propose: false,
        gate: false,
        builtins: Vec::new(),
        overrides: Default::default(),
        defaults: Vec::new(),
    }];
    m.data = Some(std::sync::Arc::new(data));
    m.phase = Phase::Ready;
    m.live = true;
    m.selected_project = Some("alpha".into());
    m
}
/// A row by its title, or an agent's row as `(title, agent name)`.
fn find(cs: &[Check], title: impl Into<Row>) -> &Check {
    let Row(title, agent) = title.into();
    cs.iter()
        .find(|c| c.title == title && c.agent.map(|a| a.name) == agent)
        .unwrap()
}
#[derive(Debug)]
struct Row(Msg, Option<&'static str>);
impl From<Msg> for Row {
    fn from(title: Msg) -> Self {
        Row(title, None)
    }
}
impl From<(Msg, &'static str)> for Row {
    fn from((title, agent): (Msg, &'static str)) -> Self {
        Row(title, Some(agent))
    }
}

#[test]
fn connection_level_needs_both_reads_and_names_each_agent() {
    use crate::mcp::{McpEntries, McpEntry};
    let mut m = ready();
    assert_eq!(find(&checks(&m), Msg::DoctorLevel).level, Level::Unknown);
    m.agents.project = Some("alpha".into());
    let hook = |vendor: &str, installed| HookState {
        vendor: vendor.into(),
        installed,
        current: installed,
        ..Default::default()
    };
    m.agents.hooks = Some(Hooks {
        available: true,
        hooks: vec![
            hook("claude", true),
            hook("codex", false),
            hook("kimi", true),
            hook("antigravity", false),
            hook("qoder", true),
            hook("qoder_cn", false),
            hook("workbuddy", true),
            hook("workbuddy_ai", false),
            hook("codebuddy", true),
        ],
        ..Default::default()
    });
    // Hooks read, MCP entries not yet: still not guessed.
    assert_eq!(find(&checks(&m), Msg::DoctorLevel).level, Level::Unknown);
    let entry = |client: &str, installed| McpEntry {
        client: client.into(),
        installed,
        ..Default::default()
    };
    m.agents.mcp = Some(McpEntries {
        available: true,
        clients: vec![
            entry("claude", true),
            entry("codex", true),
            entry("kimi", true),
            entry("antigravity", true),
            entry("qoder", true),
            entry("qoder_cn", true),
            entry("workbuddy", true),
            entry("workbuddy_ai", true),
            entry("codebuddy", true),
        ],
    });
    let c = find(&checks(&m), Msg::DoctorLevel).clone();
    assert_eq!(c.level, Level::Ok);
    assert_eq!(
        c.detail,
        "Claude Code: Hooks + MCP; Codex: MCP only; Kimi Code: Hooks + MCP; Antigravity: MCP only; Qoder: Hooks + MCP; Qoder CN: MCP only; WorkBuddy: Hooks + MCP; WorkBuddy AI: MCP only; CodeBuddy: Hooks + MCP"
    );
    m.agents.mcp = Some(McpEntries {
        available: true,
        clients: vec![
            entry("claude", false),
            entry("codex", false),
            entry("kimi", false),
            entry("antigravity", false),
            entry("qoder", false),
            entry("qoder_cn", false),
            entry("workbuddy", false),
            entry("workbuddy_ai", false),
            entry("codebuddy", false),
        ],
    });
    assert_eq!(find(&checks(&m), Msg::DoctorLevel).level, Level::Attention);
}

#[test]
fn correction_reminders_and_disputes_report_observed_project_state() {
    let mut m = ready();
    let rows = checks(&m);
    assert_eq!(
        rows.iter()
            .filter(|c| c.title == Msg::DoctorPromptOf)
            .count(),
        6
    );
    assert_eq!(
        find(&rows, (Msg::DoctorPromptOf, "claude")).level,
        Level::Unknown
    );
    assert!(!rows.iter().any(|c| c.title == Msg::DoctorMemory));

    m.agents.project = Some("alpha".into());
    m.agents.hooks = Some(serde_json::from_value(serde_json::json!({
        "available": true,
        "hooks": [{"vendor":"claude","file":"settings.json","exists":true,"installed":false,
                    "current":false,"malformed":false,"command":""}],
        "prompt_hooks": [{"vendor":"claude","file":"settings.json","exists":true,"installed":true,
                           "current":true,"malformed":false,"command":""}]
    })).unwrap());
    m.agents.mcp = Some(crate::mcp::McpEntries {
        available: true,
        clients: vec![crate::mcp::McpEntry {
            client: "claude".into(),
            ..Default::default()
        }],
    });
    // A correction reminder alone is not a connection level.
    assert_eq!(m.agents.level("claude"), Some(crate::mcp::Level::None));
    m.agents.mcp.as_mut().unwrap().clients[0].installed = true;
    assert_eq!(m.agents.level("claude"), Some(crate::mcp::Level::Mcp));
    m.memory.list = Some(
        crate::memory::parse(serde_json::json!({"entries":[{
            "id":"aaaaaaaaaaaaaaaa","kind":"lesson","title":"Old","body":"text",
            "updated_ms":1,"weight":40.0,"disputed":{"at_ms":2,"reason":"Fixture reason"}
        }]}))
        .unwrap(),
    );
    m.memory.loaded_key = Some((m.epoch, "alpha".into()));
    let rows = checks(&m);
    assert_eq!(
        find(&rows, (Msg::DoctorPromptOf, "claude")).level,
        Level::Ok
    );
    assert_eq!(find(&rows, (Msg::DoctorHookOf, "claude")).level, Level::Off);
    let memory = find(&rows, Msg::DoctorMemory);
    assert_eq!(
        (memory.level, memory.fix),
        (Level::Attention, Some(Fix::Memory))
    );
    assert!(memory.detail.contains('1'));
    assert!(!report(&m, &rows).contains("Fixture reason"));

    m.selected_project = Some("beta".into());
    let rows = checks(&m);
    assert_eq!(
        find(&rows, (Msg::DoctorPromptOf, "claude")).level,
        Level::Unknown
    );
    assert!(!rows.iter().any(|c| c.title == Msg::DoctorMemory));
}

#[test]
fn repository_rules_and_the_gate_report_what_was_observed() {
    let mut m = ready();
    let cs = checks(&m);
    // The fixture: one verified rule, one uncommitted file, no guards.
    let r = find(&cs, Msg::DoctorRules);
    assert_eq!(r.level, Level::Attention);
    assert!(r.detail.contains("1 applying"), "{}", r.detail);
    assert!(r.detail.contains("1 not committed"));
    assert_eq!(find(&cs, Msg::DoctorGate).level, Level::Off);
    // A guarded hard rule with a failing check, the gate on, no hooks read.
    let data = std::sync::Arc::make_mut(m.data.as_mut().unwrap());
    let ctx = &mut data
        .projects
        .iter_mut()
        .find(|p| p.name == "alpha")
        .unwrap()
        .context;
    ctx.pending_rules.clear();
    ctx.repository_rules[0].enforcement = Some("hard".into());
    ctx.repository_rules[0].guards = 1;
    ctx.repository_rules[0].checks = serde_json::json!({"status":"failing","passed":0,"total":1});
    data.directory[0].gate = true;
    let cs = checks(&m);
    let r = find(&cs, Msg::DoctorRules);
    assert_eq!(r.level, Level::Attention);
    assert!(r.detail.contains("formatter"));
    assert_eq!(find(&cs, Msg::DoctorGate).level, Level::Unknown);
    m.agents.project = Some("alpha".into());
    m.agents.hooks = Some(Hooks {
        available: true,
        hooks: vec![],
        read_hooks: vec![],
        gate_hooks: vec![HookState {
            vendor: "codex".into(),
            installed: true,
            current: true,
            ..Default::default()
        }],
        compact_hooks: vec![],
        prompt_hooks: vec![],
        gate: true,
    });
    let g = find(&checks(&m), Msg::DoctorGate).clone();
    assert_eq!(g.level, Level::Ok, "{}", g.detail);
    assert!(g.detail.contains("Codex"));
    // The gate off with its hook still installed: every call starts the hook
    // for nothing, so it needs attention (and points at Agents).
    std::sync::Arc::make_mut(m.data.as_mut().unwrap()).directory[0].gate = false;
    let g = find(&checks(&m), Msg::DoctorGate).clone();
    assert_eq!(g.level, Level::Attention, "{}", g.detail);
    assert!(g.detail.contains("Codex") && g.detail.contains("checks nothing"));
    std::sync::Arc::make_mut(m.data.as_mut().unwrap()).directory[0].gate = true;
    // An invalid rule file is a problem, named.
    let data = std::sync::Arc::make_mut(m.data.as_mut().unwrap());
    data.projects
        .iter_mut()
        .find(|p| p.name == "alpha")
        .unwrap()
        .context
        .contract_resolution = serde_json::json!({"status":"invalid_source",
                "invalid_files":[".precept/rules/x.md"]});
    let r = find(&checks(&m), Msg::DoctorRules).clone();
    assert_eq!(r.level, Level::Problem);
    assert!(r.detail.contains(".precept/rules/x.md"));
}

#[test]
fn unread_is_never_a_pass_and_each_state_has_its_fix() {
    let mut m = ready();
    let cs = checks(&m);
    assert_eq!(find(&cs, Msg::DoctorDaemon).level, Level::Ok);
    assert_eq!(find(&cs, Msg::DoctorWorkspace).level, Level::Ok);
    for title in [
        Row::from(Msg::DoctorProfile),
        Row::from((Msg::DoctorHookOf, "claude")),
        Row::from((Msg::DoctorMcpOf, "claude")),
        Row::from(Msg::TileAgentsMd),
        Row::from(Msg::DoctorActivity),
        Row::from(Msg::DoctorPreferences),
    ] {
        let name = format!("{title:?}");
        assert_eq!(find(&cs, title).level, Level::Unknown, "{name}");
    }

    *m.profile_info = Some(crate::operator::ProfileInfo {
        selected: true,
        write_enabled: false,
        remembered: false,
        ..Default::default()
    });
    m.agents.project = Some("alpha".into());
    m.agents.hooks = Some(Hooks {
        available: true,
        hooks: vec![
            HookState {
                vendor: "claude".into(),
                file: "~/.claude/settings.json".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
            HookState {
                vendor: "codex".into(),
                installed: true,
                current: false,
                ..Default::default()
            },
            HookState {
                vendor: "antigravity".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
            HookState {
                vendor: "qoder".into(),
                file: "~/.qoder/settings.json".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
            HookState {
                vendor: "qoder_cn".into(),
                ..Default::default()
            },
            HookState {
                vendor: "workbuddy".into(),
                ..Default::default()
            },
            HookState {
                vendor: "workbuddy_ai".into(),
                ..Default::default()
            },
            HookState {
                vendor: "codebuddy".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    m.agents.pointer = Some(Pointer {
        state: Some("absent".into()),
        ..Default::default()
    });
    m.review_count = Some(2);
    m.agents.mcp = Some(crate::mcp::McpEntries {
        available: true,
        clients: vec![
            crate::mcp::McpEntry {
                client: "claude".into(),
                file: "~/.claude.json".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
            crate::mcp::McpEntry {
                client: "codex".into(),
                ..Default::default()
            },
            crate::mcp::McpEntry {
                client: "antigravity".into(),
                file: "~/.gemini/config/mcp_config.json".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
            crate::mcp::McpEntry {
                client: "qoder".into(),
                project: Some("alpha".into()),
                file: ".qoder/settings.local.json".into(),
                installed: true,
                current: true,
                shared: true,
                ..Default::default()
            },
            crate::mcp::McpEntry {
                client: "qoder_cn".into(),
                project: Some("alpha".into()),
                file: ".qoder/settings.local.json".into(),
                installed: true,
                current: true,
                shared: true,
                ..Default::default()
            },
            crate::mcp::McpEntry {
                client: "workbuddy".into(),
                ..Default::default()
            },
            crate::mcp::McpEntry {
                client: "workbuddy_ai".into(),
                ..Default::default()
            },
            crate::mcp::McpEntry {
                client: "codebuddy".into(),
                ..Default::default()
            },
        ],
    });
    let cs = checks(&m);
    assert_eq!(find(&cs, (Msg::DoctorMcpOf, "claude")).level, Level::Ok);
    assert_eq!(find(&cs, (Msg::DoctorMcpOf, "codex")).level, Level::Off);
    assert_eq!(
        find(&cs, (Msg::DoctorMcpOf, "antigravity")).level,
        Level::Ok
    );
    assert_eq!(find(&cs, (Msg::DoctorMcpOf, "qoder")).level, Level::Ok);
    assert_eq!(find(&cs, (Msg::DoctorMcpOf, "qoder_cn")).level, Level::Ok);
    for title in [
        (Msg::DoctorMcpOf, "workbuddy"),
        (Msg::DoctorMcpOf, "workbuddy_ai"),
        (Msg::DoctorMcpOf, "codebuddy"),
    ] {
        assert_eq!(find(&cs, title).level, Level::Off, "{title:?}");
    }
    let profile = find(&cs, Msg::DoctorProfile);
    assert_eq!(
        (profile.level, profile.fix),
        (Level::Attention, Some(Fix::Profile))
    );
    assert_eq!(find(&cs, Msg::DoctorWrites).level, Level::Off);
    assert_eq!(find(&cs, (Msg::DoctorHookOf, "claude")).level, Level::Ok);
    assert_eq!(
        find(&cs, (Msg::DoctorHookOf, "codex")).level,
        Level::Attention
    );
    assert_eq!(
        find(&cs, (Msg::DoctorHookOf, "antigravity")).level,
        Level::Ok
    );
    assert_eq!(find(&cs, (Msg::DoctorHookOf, "qoder")).level, Level::Ok);
    assert_eq!(find(&cs, (Msg::DoctorHookOf, "qoder_cn")).level, Level::Off);
    for title in [
        (Msg::DoctorHookOf, "workbuddy"),
        (Msg::DoctorHookOf, "workbuddy_ai"),
        (Msg::DoctorHookOf, "codebuddy"),
    ] {
        assert_eq!(find(&cs, title).level, Level::Off, "{title:?}");
    }
    assert_eq!(find(&cs, Msg::TileAgentsMd).level, Level::Off);
    // The installed Qoder file: a row only while Git could commit it.
    assert!(!cs.iter().any(|c| c.title == Msg::FeatureGitExclude));
    for (git, level) in [
        ("not_ignored", Some(Level::Attention)),
        ("tracked", Some(Level::Problem)),
        ("ignored", None),
    ] {
        m.agents.exclude = Some(crate::mcp::Exclude {
            supported: true,
            files: vec![crate::mcp::ExcludeFile {
                path: ".qoder/settings.local.json".into(),
                git: Some(git.into()),
            }],
            ..Default::default()
        });
        let cs = checks(&m);
        let row = cs.iter().find(|c| c.title == Msg::FeatureGitExclude);
        assert_eq!(row.map(|c| c.level), level, "{git}");
    }
    let prefs = find(&cs, Msg::DoctorPreferences);
    assert_eq!(
        (prefs.level, prefs.fix),
        (Level::Attention, Some(Fix::Review))
    );

    if let Some(entries) = m.agents.mcp.as_mut() {
        for entry in entries
            .clients
            .iter_mut()
            .filter(|entry| matches!(entry.client.as_str(), "qoder" | "qoder_cn"))
        {
            entry.migration = Some("pending".into());
        }
    }
    let cs = checks(&m);
    for title in [(Msg::DoctorMcpOf, "qoder"), (Msg::DoctorMcpOf, "qoder_cn")] {
        let check = find(&cs, title);
        assert_eq!(check.level, Level::Attention);
        assert_eq!(check.fix, Some(Fix::Agents));
        assert!(check.detail.contains(m.word(Msg::McpMigrationPending)));
    }

    // Another project's integration reads are not this project's.
    m.selected_project = Some("beta".into());
    let cs = checks(&m);
    assert_eq!(
        find(&cs, (Msg::DoctorHookOf, "claude")).level,
        Level::Unknown
    );
    assert_eq!(find(&cs, Msg::DoctorWorkspace).level, Level::Unknown);
}

#[test]
fn workspace_sharing_and_activity_name_the_break() {
    let mut m = ready();
    let mut data = (**m.data.as_ref().unwrap()).clone();
    data.directory[0].state = "unregistered".into();
    data.directory[0].agents = false;
    m.data = Some(std::sync::Arc::new(data));
    m.agents.activity.project = Some("alpha".into());
    m.agents.activity.page = Some(crate::activity::Page::default());
    let cs = checks(&m);
    let ws = find(&cs, Msg::DoctorWorkspace);
    assert_eq!((ws.level, ws.fix), (Level::Problem, Some(Fix::Workspaces)));
    assert_eq!(find(&cs, Msg::DoctorShared).level, Level::Problem);
    assert_eq!(find(&cs, Msg::DoctorActivity).level, Level::Off);
    let (problems, _) = tally(&cs);
    assert_eq!(problems, 2);
    // A Profile left at a moved project's old folder says so, not "gone".
    let mut moved = (**m.data.as_ref().unwrap()).clone();
    moved.directory[0].state = "moved".into();
    m.data = Some(std::sync::Arc::new(moved));
    let cs = checks(&m);
    let ws = find(&cs, Msg::DoctorWorkspace);
    assert_eq!((ws.level, ws.fix), (Level::Problem, Some(Fix::Workspaces)));
    assert_eq!(ws.detail, m.word(Msg::DoctorMoved));

    let event = |kind: &str, outcome: &str, at_ms| crate::activity::Event {
        id: at_ms,
        at_ms,
        kind: kind.into(),
        via: "mcp".into(),
        project: Some("alpha".into()),
        client: Some("qoder hook".into()),
        outcome: outcome.into(),
        duration_ms: 1,
        counts: None,
        session: None,
        rule: None,
        stamp: None,
    };
    m.agents.activity.page = Some(crate::activity::Page {
        daemon_started_ms: 0,
        events: vec![event("started", "ok", 2)],
        more: false,
        chain: None,
    });
    assert_eq!(
        find(&checks(&m), Msg::DoctorActivity).level,
        Level::Attention
    );
    m.agents.activity.page = Some(crate::activity::Page {
        daemon_started_ms: 0,
        events: vec![event("context", "ok", 3_600_000)],
        more: false,
        chain: None,
    });
    let a = find(&checks(&m), Msg::DoctorActivity).clone();
    assert_eq!(a.level, Level::Ok);
    assert!(a.detail.contains("01:00:00 UTC"));
    assert!(a.detail.contains("Qoder · hook"));
}

#[test]
fn profile_identity_mismatch_is_explained_as_read_only() {
    let mut m = ready();
    *m.profile_info = Some(crate::operator::ProfileInfo {
        selected: true,
        write_enabled: false,
        remembered: true,
        write_restore_failure: Some("identity_mismatch".into()),
        ..Default::default()
    });
    let check = find(&checks(&m), Msg::DoctorWrites).clone();
    assert_eq!(check.level, Level::Attention);
    assert!(check.detail.contains("identity no longer matches"));
}

#[test]
fn the_report_carries_no_paths() {
    let m = ready();
    let text = report(&m, &checks(&m));
    assert!(text.starts_with("Precept doctor · alpha\n"));
    assert!(text.contains("Daemon"));
    assert!(!text.contains("/home/u"));
}
