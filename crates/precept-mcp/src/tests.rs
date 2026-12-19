use crate::{
    Args,
    binding::{MAX_CLIENT_LABEL, client_label, format_client_label},
    bridge::Bridge,
    protocol::{INSTRUCTIONS, info, memory_reply, suggestion_reply, tools, tools_for},
};
use clap::Parser;
use precept_core::agents::{AGENTS, named};
use precept_ipc::{Error, Location};
use serde_json::json;

#[test]
fn server_metadata_uses_the_package_version() {
    let info = info();
    assert_eq!(info["name"], "precept");
    assert_eq!(info["version"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn initialize_instructions_cover_current_writes_within_a_static_byte_budget() {
    const MAX_INSTRUCTION_BYTES: usize = 1280;

    assert!(
        INSTRUCTIONS.len() <= MAX_INSTRUCTION_BYTES,
        "initialize instructions are {} bytes, above the {MAX_INSTRUCTION_BYTES}-byte budget",
        INSTRUCTIONS.len()
    );
    for required in [
        "start_session(goal, items, include_context: true, selector: ...)",
        "do not also call get_effective_context for startup",
        "get_effective_context(selector: ...) directly",
        "body_omitted index entries",
        "ack_constraint (reported, never verified)",
        "close_session operations",
    ] {
        assert!(INSTRUCTIONS.contains(required), "missing {required:?}");
    }
    assert!(!INSTRUCTIONS.contains("never an active rule"));
}

#[test]
fn schemas_expose_read_suggest_session_and_memory_tools_none_naming_a_project() {
    let v = tools();
    assert_eq!(v.as_array().unwrap().len(), 12);
    for t in v.as_array().unwrap() {
        assert_eq!(t["inputSchema"]["additionalProperties"], false);
        assert!(
            !t["inputSchema"]["properties"]
                .as_object()
                .unwrap()
                .contains_key("project")
        );
    }
}

#[test]
fn memory_replies_mark_notes_as_unreviewed_and_say_whether_to_retry() {
    let ok = memory_reply(
        "memory.recall",
        Ok(json!({"entries":[{"kind":"caution","title":"WSL","id":"ab","body":"slow"}]})),
    );
    let text = ok["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("unreviewed") && text.contains("- [caution] WSL (ab): slow"));
    let none = memory_reply("memory.recall", Ok(json!({"entries":[]})));
    assert!(
        none["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("No memory")
    );
    // Index lines carry no body and say how to fetch the full text.
    let index = memory_reply(
        "memory.recall",
        Ok(json!({"index":true,"entries":[
            {"kind":"caution","title":"WSL","id":"ab","weight":61.0}
        ]})),
    );
    let text = index["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("- [caution] WSL (ab weight 61.0)") && text.contains("recall id="));
    assert!(!text.contains("slow"));
    // A fetch by id and a stale notice.
    let got = memory_reply(
        "memory.get",
        Ok(
            json!({"entry":{"kind":"lesson","title":"Run","id":"cd","body":"cargo test",
            "notice":"Not verified for 9 days; check it."}}),
        ),
    );
    let text = got["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("- [lesson] Run (cd): cargo test")
            && text.contains("Not verified for 9 days")
    );
    for (e, needle) in [
        (Error::Unauthorized, "Do not retry"),
        (Error::NotFound, "recall"),
        (Error::InvalidRequest, "at most 120"),
        (Error::MemoryReplaced, "already replaced"),
        (Error::MemorySelfReplacement, "cannot replace itself"),
        (Error::MemoryDisputed, "developer can restore or delete"),
    ] {
        let r = memory_reply("memory.remember", Err(e));
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"].as_str().unwrap().contains(needle));
    }
}

#[test]
fn correction_tools_forward_project_bound_requests() {
    let bridge = Bridge::new(
        Location {
            runtime_dir: "/r".into(),
            endpoint: "/r/c".into(),
        },
        None,
    )
    .unwrap();
    for (tool, expected, args) in [
        (
            "remember",
            "memory.remember",
            json!({"kind":"lesson","title":"New result","body":"Use the fixture.","replaces":"1234567890abcdef"}),
        ),
        (
            "dispute",
            "memory.dispute",
            json!({"id":"1234567890abcdef","revision":1,"reason":"A test disagrees."}),
        ),
        ("recall", "memory.get", json!({"id":"1234567890abcdef"})),
    ] {
        assert_eq!(
            bridge.build_request(&json!(tool), &args).unwrap(),
            (expected, args.clone())
        );
        let mut outside = args;
        outside["project"] = json!("beta");
        assert!(bridge.build_request(&json!(tool), &outside).is_err());
    }
}
#[test]
fn suggestion_replies_say_it_is_not_active_and_whether_to_retry() {
    let ok = suggestion_reply(Ok(json!({"status":"suggested","id":"7"})));
    assert_eq!(ok["isError"], false);
    let text = ok["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("#7") && text.contains("not active"));
    let maintained = suggestion_reply(Ok(json!({"status":"confirmed","id":"8"})));
    assert_eq!(maintained["isError"], false);
    let maintained_text = maintained["content"][0]["text"].as_str().unwrap();
    assert!(maintained_text.contains("#8") && maintained_text.contains("revoke"));
    for (e, needle) in [
        (Error::Unauthorized, "not allowed"),
        (Error::Unavailable, "propose access is off"),
        (Error::Conflict, "already"),
        (Error::Capacity, "limit"),
        (Error::InvalidTransition, "Nothing was filed"),
        (Error::InvalidRequest, "Invalid suggestion"),
    ] {
        let r = suggestion_reply(Err(e));
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"].as_str().unwrap().contains(needle));
    }
    assert!(
        tools()
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "suggest_rule")
    );
}

#[test]
fn agent_flag_accepts_catalog_names_and_rejects_unknown_ones() {
    let base = ["precept-mcp", "--runtime-dir", "/r", "--endpoint", "/r/c"];
    let none = Args::try_parse_from(base).unwrap();
    assert!(none.agent.is_none());

    for known in AGENTS {
        let mut argv = base.to_vec();
        argv.extend(["--agent", known.name]);
        let parsed = Args::try_parse_from(argv).unwrap();
        assert_eq!(parsed.agent, Some(known));
    }

    let configured = Args::try_parse_from([
        "precept-mcp",
        "--runtime-dir",
        "/r",
        "--endpoint",
        "/r/c",
        "--binding-source",
        "config",
    ])
    .unwrap();
    assert_eq!(configured.binding_source.as_deref(), Some("config"));
    assert!(
        Args::try_parse_from([
            "precept-mcp",
            "--runtime-dir",
            "/r",
            "--endpoint",
            "/r/c",
            "--binding-source",
            "elsewhere"
        ])
        .is_err()
    );

    let mut bad = base.to_vec();
    bad.extend(["--agent", "unknown-agent"]);
    let err = Args::try_parse_from(bad).err().unwrap().to_string();
    assert!(err.contains("expected one of"), "{err}");
    for known in AGENTS {
        assert!(err.contains(known.name), "{err}");
    }
}

#[test]
fn client_label_combines_agent_and_client_info_within_64_chars() {
    let info = client_label(&json!({"clientInfo":{"name":"precept","version":"1.0.0"}}));
    assert_eq!(info.as_deref(), Some("precept 1.0.0"));
    assert_eq!(
        format_client_label(Some("workbuddy"), info.as_deref()).as_deref(),
        Some("workbuddy · precept 1.0.0")
    );
    assert_eq!(
        format_client_label(Some("workbuddy"), None).as_deref(),
        Some("workbuddy")
    );
    assert_eq!(
        format_client_label(None, info.as_deref()).as_deref(),
        Some("precept 1.0.0")
    );
    assert_eq!(format_client_label(None, None), None);

    // Truncates only clientInfo to keep the 64-character bound, never the agent name.
    let long = "x".repeat(80);
    let combined = format_client_label(Some("workbuddy_ai"), Some(&long)).unwrap();
    assert_eq!(combined.chars().count(), MAX_CLIENT_LABEL);
    assert!(combined.starts_with("workbuddy_ai · "));
    assert_eq!(
        combined.strip_prefix("workbuddy_ai · ").unwrap().len(),
        MAX_CLIENT_LABEL - "workbuddy_ai · ".chars().count()
    );
}

#[test]
fn process_conversation_key_reuses_one_key_and_preserves_explicit_id() {
    let location = Location {
        runtime_dir: "/r".into(),
        endpoint: "/r/c".into(),
    };
    let bridge = Bridge::new(location.clone(), Some(named("codex"))).unwrap();

    let (m1, p1) = bridge
        .build_request(&json!("start_session"), &json!({"goal":"First turn"}))
        .unwrap();
    assert_eq!(m1, "session.start");
    let key1 = p1["conversation"].as_str().unwrap();
    assert!(key1.starts_with("mcp-"), "{key1}");
    let hex = key1.strip_prefix("mcp-").unwrap();
    assert_eq!(hex.len(), 16, "{key1}");
    assert!(
        hex.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "{key1}"
    );
    assert_eq!(p1["client"], "codex");

    // Second start_session without conversation_id sends the exact same key.
    let (m2, p2) = bridge
        .build_request(&json!("start_session"), &json!({"goal":"Second turn"}))
        .unwrap();
    assert_eq!(m2, "session.start");
    assert_eq!(p2["conversation"].as_str(), Some(key1));

    // get_effective_context sends the same key too.
    let (mc, pc) = bridge
        .build_request(&json!("get_effective_context"), &json!({}))
        .unwrap();
    assert_eq!(mc, "context.get");
    assert_eq!(pc["conversation"].as_str(), Some(key1));

    // Explicit conversation_id always wins.
    let (me, pe) = bridge
        .build_request(
            &json!("start_session"),
            &json!({"goal":"Explicit","conversation_id":"explicit-conv-42"}),
        )
        .unwrap();
    assert_eq!(me, "session.start");
    assert_eq!(pe["conversation"], "explicit-conv-42");
    let context = |id: serde_json::Value| {
        bridge.build_request(
            &json!("get_effective_context"),
            &json!({"conversation_id":id}),
        )
    };
    assert_eq!(
        context(json!(" explicit-conv-42 ")).unwrap().1["conversation"],
        "explicit-conv-42"
    );
    for id in [
        json!(null),
        json!(42),
        json!(" "),
        json!("bad\nkey"),
        json!("x".repeat(129)),
    ] {
        assert!(context(id).is_err());
    }

    // A separate bridge gets its own key.
    let other = Bridge::new(location, None).unwrap();
    let (_, po) = other
        .build_request(&json!("start_session"), &json!({"goal":"Other"}))
        .unwrap();
    assert_ne!(po["conversation"].as_str(), Some(key1));
}

#[test]
fn tools_expose_spec_annotations_and_prompts_expose_tidy_memory() {
    let read_tools = [
        "get_effective_context",
        "explain_rule",
        "recall",
        "get_work_session",
    ];
    let write_tools = [
        "suggest_rule",
        "start_session",
        "update_work_state",
        "close_session",
        "remember",
        "reaffirm",
        "dispute",
        "forget",
    ];
    let list = tools();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), read_tools.len() + write_tools.len());
    for tool in list {
        let name = tool["name"].as_str().unwrap();
        let ann = tool["annotations"].as_object().expect("annotations object");
        assert_eq!(ann["openWorldHint"], json!(false), "{name}");
        let destructive =
            !read_tools.contains(&name) && !matches!(name, "suggest_rule" | "reaffirm");
        assert_eq!(ann["destructiveHint"], json!(destructive), "{name}");
        if read_tools.contains(&name) {
            assert_eq!(ann["readOnlyHint"], json!(true), "{name}");
            assert_eq!(ann["idempotentHint"], json!(name != "recall"), "{name}");
        } else {
            assert!(write_tools.contains(&name), "unexpected tool {name}");
            assert_eq!(ann["readOnlyHint"], json!(false), "{name}");
            assert_eq!(ann["idempotentHint"], json!(false), "{name}");
        }
    }
    let prompts = crate::protocol::prompts();
    assert_eq!(prompts[0]["name"], "tidy-memory");
    let got = crate::protocol::prompt_get("tidy-memory").unwrap();
    let text = got["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.contains("upkeep") && text.contains("dispute"));
    assert!(crate::protocol::prompt_get("unknown").is_none());

    let upkeep_reply = memory_reply(
        "memory.recall",
        Ok(json!({
            "upkeep": true,
            "entries": [{
                "id": "ab12", "kind": "caution", "title": "Pinned note",
                "reason": "fading (70d since last confirmation)",
                "pinned": true, "edited_by_operator": false
            }]
        })),
    );
    let text = upkeep_reply["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("ab12") && text.contains("[pinned]") && text.contains("fading"));
    let forgot = memory_reply(
        "memory.forget",
        Ok(json!({"forgotten": "ab12", "recoverable_days": 14})),
    );
    assert!(
        forgot["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("14 days")
    );
}

#[test]
fn tools_list_hides_write_tools_when_propose_is_off_and_measures_byte_reduction() {
    const FULL_LIST_BUDGET: usize = 21 * 1024;
    const READ_ONLY_LIST_BUDGET: usize = 2 * 1024;

    let full = tools_for(true);
    let read_only = tools_for(false);
    assert_eq!(tools(), full);
    assert_eq!(full.as_array().unwrap().len(), 12);
    let names: Vec<&str> = read_only
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["get_effective_context", "explain_rule",]);

    let full_bytes = serde_json::to_vec(&json!({"tools":full})).unwrap().len();
    let read_only_bytes = serde_json::to_vec(&json!({"tools":read_only}))
        .unwrap()
        .len();
    assert!(
        read_only_bytes * 2 < full_bytes,
        "read-only tools/list is {read_only_bytes} bytes; full list is {full_bytes} bytes"
    );
    assert!(
        full_bytes <= FULL_LIST_BUDGET,
        "full tools/list is {full_bytes} bytes, above the {FULL_LIST_BUDGET}-byte budget"
    );
    assert!(
        read_only_bytes <= READ_ONLY_LIST_BUDGET,
        "read-only tools/list is {read_only_bytes} bytes, above the {READ_ONLY_LIST_BUDGET}-byte budget"
    );

    let close = full
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "close_session")
        .unwrap();
    let update = full
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "update_work_state")
        .unwrap();
    assert_eq!(
        close["inputSchema"]["properties"]["operations"],
        update["inputSchema"]["properties"]["operations"]
    );
}

#[test]
fn recall_index_shows_reported_scope_without_body_or_basis() {
    let reply = memory_reply(
        "memory.recall",
        Ok(json!({"index":true,"entries":[
            {"id":"a","title":"First","kind":"lesson","scope":{"platform":"Android","dependency":"@org/widget@2","mode":"release","check":"runtime","toolchain":"SDK 17","unknown":"private"},"basis":"private basis","body":"private text"},
            {"id":"b","title":"Second","kind":"lesson"}
        ]})),
    );
    let text = reply["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("scope dependency=@org/widget@2, platform=Android, mode=release, check=runtime, toolchain=SDK 17"));
    assert!(text.contains("Match scope before weight"));
    assert!(text.contains("\n- [lesson] Second"));
    assert!(!text.contains("private"));
}

#[test]
fn recall_limits_distinguish_search_from_upkeep_and_explain_recovery() {
    let bridge = Bridge::new(
        Location {
            runtime_dir: "/r".into(),
            endpoint: "/r/c".into(),
        },
        None,
    )
    .unwrap();
    let list = tools();
    let schema = &list
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "recall")
        .unwrap()["inputSchema"];
    assert_eq!(schema["properties"]["limit"]["maximum"], 50);
    assert_eq!(schema["if"]["required"], json!(["upkeep"]));
    assert_eq!(schema["if"]["properties"]["upkeep"]["const"], true);
    assert_eq!(schema["else"]["properties"]["limit"]["maximum"], 20);
    for args in [
        json!({"limit":1}),
        json!({"index":true,"limit":20}),
        json!({"upkeep":true,"limit":50}),
    ] {
        assert_eq!(
            bridge.build_request(&json!("recall"), &args).unwrap().0,
            "memory.recall"
        );
    }
    for args in [
        json!({"limit":0}),
        json!({"limit":21}),
        json!({"index":true,"limit":21}),
        json!({"upkeep":true,"limit":51}),
    ] {
        let reply = bridge
            .build_request(&json!("recall"), &args)
            .unwrap_err()
            .unwrap();
        assert_eq!(reply["isError"], true);
        let hint = reply["content"][0]["text"].as_str().unwrap();
        assert!(hint.contains("1-20") && hint.contains("1-50"));
    }
    for args in [
        json!({"query":"x".repeat(201)}),
        json!({"id":"x","index":true}),
        json!({"upkeep":true,"query":"x"}),
    ] {
        assert_eq!(
            bridge
                .build_request(&json!("recall"), &args)
                .unwrap_err()
                .unwrap()["isError"],
            true
        );
    }
}

#[test]
fn selector_guidance_is_consistent_across_context_tools() {
    use crate::protocol::{selector_schema, validate_selector};
    let list = tools();
    for name in ["get_effective_context", "explain_rule", "start_session"] {
        let tool = list
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap();
        assert_eq!(
            tool["inputSchema"]["properties"]["selector"],
            selector_schema()
        );
    }
    for path in [".", "./src", "../other", "src/*", "/private/example"] {
        let hint = validate_selector(&json!({"path":path})).unwrap_err();
        assert!(hint.contains("omit path") && !hint.contains("private"));
    }
    assert!(validate_selector(&json!({"path":"src/lib.rs"})).is_ok());
    assert!(validate_selector(&json!({"task_tags":["release"]})).is_ok());
    assert!(validate_selector(&json!({"project":"other"})).is_err());
}
