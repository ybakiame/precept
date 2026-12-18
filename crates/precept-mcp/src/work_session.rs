use precept_core::operator::SessionCaps;
use precept_ipc::Error;
use serde_json::{Map, Value, json};

const MAX_OPERATIONS: usize = SessionCaps::MAX_ITEMS;

fn item_schema() -> Value {
    json!({"type":"object","properties":{
        "id":{"type":"string","maxLength":24,"description":"Stable lowercase id (letters, digits, hyphens); assigned when omitted"},
        "text":{"type":"string","minLength":1,"maxLength":200},
        "kind":{"type":"string","enum":["milestone","task"],"default":"task"},
        "state":{"type":"string","enum":["todo","doing","blocked","deferred","done"],"default":"todo"},
        "depends_on":{"type":"array","maxItems":SessionCaps::MAX_ITEMS,"items":{"type":"string","maxLength":24},"description":"Ids of items in the same session that must finish first"},
        "owner":{"type":"string","maxLength":64},
        "blocked_reason":{"type":"string","maxLength":200},
        "continues":{"type":"string","maxLength":64,"description":"<session id>/<item id> of another session's item this carries on (instead of copying it); that item then shows where it continued"}
    },"required":["text"],"additionalProperties":false})
}

fn item_list_schema() -> Value {
    json!({"type":"array","maxItems":SessionCaps::MAX_ITEMS,"items":item_schema()})
}

fn claim_schema() -> Value {
    json!({"type":"object","properties":{
        "id":{"type":"string","maxLength":24,"description":"Stable lowercase id; assigned when omitted"},
        "check":{"type":"string","minLength":1,"maxLength":120,"description":"What was checked, e.g. cargo test --workspace, or a manual review of the login flow"},
        "status":{"type":"string","enum":["PASS","FAIL","SKIPPED","NOT_RUN"]},
        "reason":{"type":"string","maxLength":200,"description":"Required for SKIPPED and NOT_RUN: why"},
        "item":{"type":"string","maxLength":24,"description":"The work item it supports"},
        "scope":{"type":"string","maxLength":120,"description":"What it covered"},
        "reverifies":{"type":"string","maxLength":64,"description":"<session id>/<claim id> of an earlier claim this checks again"},
        "ran_on":{"type":"string","minLength":7,"maxLength":64,"description":"The commit the check ran on (lowercase hash), when you record it after HEAD moved on; omit for a check of the current checkout"}
    },"required":["check","status"],"additionalProperties":false})
}

fn client_usage_schema() -> Value {
    let integer = json!({"type":"integer","minimum":0});
    json!({"type":"object","properties":{
        "model":{"type":"string","maxLength":80,"description":"Known initial model only. Omit unknowns."},
        "model_changes":{"type":"array","maxItems":16,"items":{"type":"string","minLength":1,"maxLength":80},"description":"Subsequent models in switch order"},
        "includes_children":{"type":"boolean","description":"True for inclusive usage (excluded from totals)"},
        "input_tokens":integer,
        "cached_input_tokens":integer,
        "output_tokens":integer,
        "cost_usd_micros":integer,
        "source":{"type":"string","maxLength":48,"description":"Usage source, e.g. self_reported"},
        "cost_estimated":{"type":"boolean","description":"Whether cost is an API-equivalent estimate rather than billed cost"}
    },"additionalProperties":false})
}

fn decision_schema() -> Value {
    json!({"type":"object","properties":{
        "id":{"type":"string","maxLength":24,"description":"Stable lowercase id; assigned when omitted"},
        "text":{"type":"string","minLength":1,"maxLength":200,"description":"What the developer decided, e.g. remove the Dashboard daemon card"},
        "reason":{"type":"string","maxLength":200,"description":"Why, as the developer gave it"},
        "files":{"type":"array","maxItems":8,"items":{"type":"string","minLength":1,"maxLength":200},"description":"Repository-relative contract files the decision changed or settles"},
        "item":{"type":"string","maxLength":24,"description":"The work item it concerns"},
        "supersedes":{"type":"string","maxLength":24,"description":"Id of an earlier active decision in this session that this decision replaces; the earlier one stays readable as superseded and no longer counts toward the active cap"}
    },"required":["text"],"additionalProperties":false})
}

fn operation_schema() -> Value {
    let id = json!({"type":"string","maxLength":24});
    json!({"oneOf":[
        {"type":"object","properties":{"op":{"const":"add"},"item":item_schema()},"required":["op","item"],"additionalProperties":false},
        {"type":"object","properties":{
            "op":{"const":"update"},"id":id,"text":{"type":"string","maxLength":200},
            "kind":{"type":"string","enum":["milestone","task"]},
            "depends_on":{"type":"array","maxItems":SessionCaps::MAX_ITEMS,"items":{"type":"string","maxLength":24}},
            "owner":{"type":"string","maxLength":64},"blocked_reason":{"type":"string","maxLength":200}
        },"required":["op","id"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"start"},"id":id},"required":["op","id"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"complete"},"id":id},"required":["op","id"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"defer"},"id":id},"required":["op","id"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"block"},"id":id,"reason":{"type":"string","minLength":1,"maxLength":200}},"required":["op","id","reason"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"reopen"},"id":id},"required":["op","id"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"remove"},"id":id},"required":["op","id"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"claim"},"claim":claim_schema()},"required":["op","claim"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"decide"},"decision":decision_schema()},"required":["op","decision"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"land"},"id":id,"files":{"type":"array","maxItems":8,"items":{"type":"string","minLength":1,"maxLength":200},"description":"Repository-relative contract files it landed in, added to the ones the decision named; at least one in total"}},"required":["op","id"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"constrain"},"text":{"type":"string","minLength":1,"maxLength":200}},"required":["op","text"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"unconstrain"},"text":{"type":"string","minLength":1,"maxLength":200}},"required":["op","text"],"additionalProperties":false},
        {"type":"object","properties":{"op":{"const":"ack_constraint"},"text":{"type":"string","minLength":1,"maxLength":200}},"required":["op","text"],"additionalProperties":false}
    ]})
}

fn operation_list_schema() -> Value {
    json!({"type":"array","maxItems":MAX_OPERATIONS,"items":operation_schema()})
}

pub(super) fn tools() -> [Value; 4] {
    let write_annotations = crate::protocol::annotations(false, true, false);
    let read_annotations = crate::protocol::annotations(true, false, true);
    [
        json!({"name":"start_session","description":"Start multi-step work and, with include_context true, receive its scoped context in this same reply. Reuse an open session for this conversation_id. Use task_id to join an open Task, resume_session_id for a handover, or continues_session after compaction or at the cap. Record new constraints immediately with update_work_state. Recall relevant_notes before relying on them.","annotations":write_annotations,"inputSchema":{"type":"object","properties":{
            "goal":{"type":"string","minLength":1,"maxLength":500,"description":"Required for fresh work. Omit on resume to keep the current goal."},
            "conversation_id":{"type":"string","maxLength":128},
            "delegated_by":{"type":"string","minLength":16,"maxLength":16,"description":"For delegated work, pass the open parent session id and its task_id"},
            "task_id":{"type":"string","minLength":8,"maxLength":8,"description":"Id of an existing open Task to join"},
            "include_context":{"type":"boolean","default":false,"description":"Return the scoped applicable context slice in this reply"},
            "selector":{"type":"object","properties":{"agent_id":{"type":"string"},"path":{"type":"string"},"language":{"type":"string"},"task_tags":{"type":"array","items":{"type":"string"},"maxItems":64}},"additionalProperties":false},
            "resume_session_id":{"type":"string","maxLength":32,"description":"Id of an open or waiting handover to resume (requires expected_rev); conversation_id also rebinds it to that conversation"},
            "continues_session":{"type":"string","maxLength":32,"description":"Id of an open or handed-over session to continue into a new session (requires expected_rev)"},
            "expected_rev":{"type":"integer","minimum":0,"description":"Required when resume_session_id or continues_session is supplied"},
            "items":item_list_schema(),
            "constraints":{"type":"array","maxItems":SessionCaps::MAX_CONSTRAINTS,"items":{"type":"string","minLength":1,"maxLength":200},"description":"What the work must not do or must keep, e.g. do not push; no schema change. Descriptive only."}
        },"additionalProperties":false}}),
        json!({"name":"update_work_state","description":"Batch mid-session updates. Send final changes directly in close_session operations. Record each new user constraint with constrain when stated. Repeated claims update the result and run count. Use decide for developer decisions and land once their contract files are updated. The reply reports revision, changes and warnings. On Conflict, read get_work_session and retry with its revision.","annotations":write_annotations,"inputSchema":{"type":"object","properties":{
            "session_id":{"type":"string","maxLength":32},
            "goal":{"type":"string","minLength":1,"maxLength":500},
            "expected_rev":{"type":"integer","minimum":0},
            "operations":operation_list_schema()
        },"required":["session_id","expected_rev"],"additionalProperties":false}}),
        json!({"name":"close_session","description":"Keep open across turns. Close done after completing or deferring items. For work continuing elsewhere use handover. Reconcile untouched items or retry with carry_open_items true. Batch final operations and claims at latest expected_rev. Report known models, switches and session-only usage via client_usage. Never guess.","annotations":write_annotations,"inputSchema":{"type":"object","properties":{
            "session_id":{"type":"string","maxLength":32},
            "outcome":{"type":"string","enum":["done","handover"],"default":"done"},
            "summary":{"type":"string","maxLength":1000},
            "carry_open_items":{"type":"boolean","description":"Handover only: explicitly carry open items unchanged since start or takeover."},
            "claims":{"type":"array","maxItems":SessionCaps::MAX_CLAIMS,"items":claim_schema()},
            "client_usage":client_usage_schema(),
            "operations":operation_list_schema(),
            "expected_rev":{"type":"integer","minimum":0}
        },"required":["session_id","expected_rev"],"additionalProperties":false}}),
        json!({"name":"get_work_session","description":"Read full session state, including items, constraints, decisions, check currency and close evidence. Use before resuming or after Conflict.","annotations":read_annotations,"inputSchema":{"type":"object","properties":{
            "session_id":{"type":"string","maxLength":32}
        },"required":["session_id"],"additionalProperties":false}}),
    ]
}

fn string(value: &Value, max: usize, field: &str) -> Result<(), String> {
    if value
        .as_str()
        .is_some_and(|text| text.chars().count() <= max)
    {
        Ok(())
    } else {
        Err(format!(
            "{field} must be a string of at most {max} characters"
        ))
    }
}

fn item(value: &Value, field: &str) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Err(format!("{field} must be an object"));
    };
    if object.keys().any(|key| {
        ![
            "id",
            "text",
            "kind",
            "state",
            "depends_on",
            "owner",
            "blocked_reason",
            "continues",
        ]
        .contains(&key.as_str())
    }) {
        return Err(format!("{field} contains an unknown field"));
    }
    if let Some(target) = object.get("continues") {
        string(target, 64, &format!("{field}.continues"))?;
    }
    string(
        object.get("text").unwrap_or(&Value::Null),
        200,
        &format!("{field}.text"),
    )?;
    if let Some(id) = object.get("id") {
        string(id, 24, &format!("{field}.id"))?;
    }
    if let Some(kind) = object.get("kind")
        && !matches!(kind.as_str(), Some("milestone" | "task"))
    {
        return Err(format!("{field}.kind must be milestone or task"));
    }
    if let Some(state) = object.get("state")
        && !matches!(
            state.as_str(),
            Some("todo" | "doing" | "blocked" | "deferred" | "done")
        )
    {
        return Err(format!("{field}.state is invalid"));
    }
    if let Some(deps) = object.get("depends_on") {
        let Some(deps) = deps.as_array() else {
            return Err(format!("{field}.depends_on must be an array"));
        };
        if deps.len() > SessionCaps::MAX_ITEMS {
            return Err(format!("{field}.depends_on has too many entries"));
        }
        for (index, dep) in deps.iter().enumerate() {
            string(dep, 24, &format!("{field}.depends_on[{index}]"))?;
        }
    }
    if let Some(owner) = object.get("owner") {
        string(owner, 64, &format!("{field}.owner"))?;
    }
    if let Some(reason) = object.get("blocked_reason") {
        string(reason, 200, &format!("{field}.blocked_reason"))?;
    }
    Ok(())
}

fn claim(value: &Value, field: &str) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Err(format!("{field} must be an object"));
    };
    let allowed = [
        "id",
        "check",
        "status",
        "reason",
        "item",
        "scope",
        "reverifies",
        "ran_on",
    ];
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("{field} contains an unknown field"));
    }
    string(
        object.get("check").unwrap_or(&Value::Null),
        120,
        &format!("{field}.check"),
    )?;
    if !matches!(
        object.get("status").and_then(Value::as_str),
        Some("PASS" | "FAIL" | "SKIPPED" | "NOT_RUN")
    ) {
        return Err(format!(
            "{field}.status must be PASS, FAIL, SKIPPED or NOT_RUN"
        ));
    }
    for (key, max) in [
        ("id", 24),
        ("reason", 200),
        ("item", 24),
        ("scope", 120),
        ("reverifies", 64),
        ("ran_on", 64),
    ] {
        if let Some(value) = object.get(key) {
            string(value, max, &format!("{field}.{key}"))?;
        }
    }
    Ok(())
}

fn client_usage(value: &Value) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Err("client_usage must be an object".into());
    };
    let allowed = [
        "model",
        "model_changes",
        "includes_children",
        "input_tokens",
        "cached_input_tokens",
        "output_tokens",
        "cost_usd_micros",
        "source",
        "cost_estimated",
    ];
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("client_usage contains an unknown field".into());
    }
    if object
        .get("includes_children")
        .is_some_and(|v| !v.is_boolean())
    {
        return Err("client_usage.includes_children must be boolean".into());
    }
    if let Some(changes) = object.get("model_changes") {
        let changes = changes
            .as_array()
            .filter(|a| a.len() <= 16)
            .ok_or("expected at most 16 model changes")?;
        let mut previous = object
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        for value in changes {
            let label = value.as_str().ok_or("expected a model label")?;
            if previous.is_empty()
                || label == previous
                || label.is_empty()
                || label.trim() != label
                || label.chars().count() > 80
                || label.chars().any(char::is_control)
            {
                return Err("supply an initial model and distinct consecutive model labels".into());
            }
            previous = label;
        }
    }
    if let Some(model) = object.get("model") {
        string(model, 80, "client_usage.model")?;
        if model
            .as_str()
            .is_some_and(|m| m.chars().any(char::is_control))
        {
            return Err("client_usage.model cannot contain control characters".into());
        }
    }
    for key in [
        "input_tokens",
        "cached_input_tokens",
        "output_tokens",
        "cost_usd_micros",
    ] {
        if object
            .get(key)
            .is_some_and(|value| value.as_u64().is_none())
        {
            return Err(format!("client_usage.{key} must be a non-negative integer"));
        }
    }
    if let Some(source) = object.get("source") {
        string(source, 48, "client_usage.source")?;
        if source
            .as_str()
            .is_some_and(|source| !source.bytes().all(|byte| (0x20..=0x7e).contains(&byte)))
        {
            return Err("client_usage.source must contain only printable ASCII".into());
        }
    }
    if object
        .get("cost_estimated")
        .is_some_and(|value| !value.is_boolean())
    {
        return Err("client_usage.cost_estimated must be boolean".into());
    }
    Ok(())
}

fn decision(value: &Value, field: &str) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Err(format!("{field} must be an object"));
    };
    if object
        .keys()
        .any(|key| !["id", "text", "reason", "files", "item", "supersedes"].contains(&key.as_str()))
    {
        return Err(format!("{field} contains an unknown field"));
    }
    string(
        object.get("text").unwrap_or(&Value::Null),
        200,
        &format!("{field}.text"),
    )?;
    for (key, max) in [
        ("id", 24),
        ("reason", 200),
        ("item", 24),
        ("supersedes", 24),
    ] {
        if let Some(value) = object.get(key) {
            string(value, max, &format!("{field}.{key}"))?;
        }
    }
    if let Some(files) = object.get("files") {
        let Some(files) = files.as_array().filter(|f| f.len() <= 8) else {
            return Err(format!("{field}.files must be an array of at most 8 paths"));
        };
        for (index, file) in files.iter().enumerate() {
            string(file, 200, &format!("{field}.files[{index}]"))?;
        }
    }
    Ok(())
}

fn items(value: &Value, field: &str) -> Result<(), String> {
    let Some(values) = value.as_array() else {
        return Err(format!("{field} must be an array"));
    };
    if values.len() > SessionCaps::MAX_ITEMS {
        return Err(format!(
            "{field} has more than {} items",
            SessionCaps::MAX_ITEMS
        ));
    }
    for (index, value) in values.iter().enumerate() {
        item(value, &format!("{field}[{index}]"))?;
    }
    Ok(())
}

fn operation(value: &Value, field: &str) -> Result<(), String> {
    let Some(object) = value.as_object() else {
        return Err(format!("{field} must be an object"));
    };
    let Some(op) = object.get("op").and_then(Value::as_str) else {
        return Err(format!("{field}.op is required"));
    };
    let allowed: &[&str] = match op {
        "add" => &["op", "item"],
        "update" => &[
            "op",
            "id",
            "text",
            "kind",
            "depends_on",
            "owner",
            "blocked_reason",
        ],
        "block" => &["op", "id", "reason"],
        "start" | "complete" | "defer" | "reopen" | "remove" => &["op", "id"],
        "claim" => &["op", "claim"],
        "decide" => &["op", "decision"],
        "land" => &["op", "id", "files"],
        "constrain" | "unconstrain" | "ack_constraint" => &["op", "text"],
        _ => return Err(format!("{field}.op is invalid")),
    };
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("{field} contains a field not allowed for {op}"));
    }
    if op == "add" {
        return item(
            object.get("item").unwrap_or(&Value::Null),
            &format!("{field}.item"),
        );
    }
    if op == "claim" {
        return claim(
            object.get("claim").unwrap_or(&Value::Null),
            &format!("{field}.claim"),
        );
    }
    if op == "decide" {
        return decision(
            object.get("decision").unwrap_or(&Value::Null),
            &format!("{field}.decision"),
        );
    }
    if op == "land"
        && let Some(files) = object.get("files")
    {
        let Some(files) = files.as_array().filter(|f| f.len() <= 8) else {
            return Err(format!("{field}.files must be an array of at most 8 paths"));
        };
        for (index, file) in files.iter().enumerate() {
            string(file, 200, &format!("{field}.files[{index}]"))?;
        }
    }
    if op == "constrain" || op == "unconstrain" || op == "ack_constraint" {
        return string(
            object.get("text").unwrap_or(&Value::Null),
            200,
            &format!("{field}.text"),
        );
    }
    string(
        object.get("id").unwrap_or(&Value::Null),
        24,
        &format!("{field}.id"),
    )?;
    if op == "block" {
        string(
            object.get("reason").unwrap_or(&Value::Null),
            200,
            &format!("{field}.reason"),
        )?;
    }
    if op == "update" {
        if let Some(text) = object.get("text") {
            string(text, 200, &format!("{field}.text"))?;
        }
        if let Some(kind) = object.get("kind")
            && !matches!(kind.as_str(), Some("milestone" | "task"))
        {
            return Err(format!("{field}.kind must be milestone or task"));
        }
        if let Some(deps) = object.get("depends_on") {
            let Some(deps) = deps.as_array() else {
                return Err(format!("{field}.depends_on must be an array"));
            };
            if deps.len() > SessionCaps::MAX_ITEMS {
                return Err(format!("{field}.depends_on has too many entries"));
            }
            for (index, dep) in deps.iter().enumerate() {
                string(dep, 24, &format!("{field}.depends_on[{index}]"))?;
            }
        }
        if let Some(owner) = object.get("owner") {
            string(owner, 64, &format!("{field}.owner"))?;
        }
        if let Some(reason) = object.get("blocked_reason") {
            string(reason, 200, &format!("{field}.blocked_reason"))?;
        }
    }
    Ok(())
}

fn operations(value: &Value, field: &str) -> Result<(), String> {
    let Some(values) = value.as_array() else {
        return Err(format!("{field} must be an array"));
    };
    if values.len() > MAX_OPERATIONS {
        return Err(format!("{field} has more than {MAX_OPERATIONS} operations"));
    }
    for (index, value) in values.iter().enumerate() {
        operation(value, &format!("{field}[{index}]"))?;
    }
    Ok(())
}

pub(super) fn request(
    tool: &str,
    args: &Map<String, Value>,
) -> Result<(&'static str, Value), String> {
    let allowed: &[&str] = match tool {
        "start_session" => &[
            "goal",
            "conversation_id",
            "resume_session_id",
            "continues_session",
            "task_id",
            "delegated_by",
            "include_context",
            "selector",
            "expected_rev",
            "items",
            "constraints",
        ],
        "update_work_state" => &["session_id", "goal", "expected_rev", "operations"],
        "close_session" => &[
            "session_id",
            "summary",
            "expected_rev",
            "outcome",
            "claims",
            "operations",
            "carry_open_items",
            "client_usage",
        ],
        "get_work_session" => &["session_id"],
        _ => return Err("unknown work-session tool".into()),
    };
    if args.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("work-session arguments contain an unknown field".into());
    }
    for (key, max) in [
        ("goal", 500),
        ("conversation_id", 128),
        ("resume_session_id", 32),
        ("continues_session", 32),
        ("task_id", 8),
        ("session_id", 32),
        ("summary", 1000),
    ] {
        if let Some(value) = args.get(key) {
            string(value, max, key)?;
        }
    }
    if let Some(value) = args.get("expected_rev")
        && value.as_u64().is_none()
    {
        return Err("expected_rev must be a non-negative integer".into());
    }
    if let Some(value) = args.get("include_context")
        && !value.is_boolean()
    {
        return Err("include_context must be boolean".into());
    }
    if let Some(selector) = args.get("selector") {
        if args.get("include_context").and_then(Value::as_bool) != Some(true) {
            return Err("selector requires include_context: true".into());
        }
        if !serde_json::from_value::<precept_core::contracts::SelectorQuery>(selector.clone())
            .is_ok_and(|query| query.validate().is_ok())
        {
            return Err("selector is invalid".into());
        }
    }
    if let Some(value) = args.get("items") {
        items(value, "items")?;
    }
    if let Some(value) = args.get("operations") {
        operations(value, "operations")?;
    }
    if let Some(value) = args.get("constraints") {
        let Some(values) = value
            .as_array()
            .filter(|v| v.len() <= SessionCaps::MAX_CONSTRAINTS)
        else {
            return Err(format!(
                "constraints must be an array of at most {} strings",
                SessionCaps::MAX_CONSTRAINTS
            ));
        };
        for (index, value) in values.iter().enumerate() {
            string(value, 200, &format!("constraints[{index}]"))?;
        }
    }
    if let Some(value) = args.get("claims") {
        let Some(values) = value
            .as_array()
            .filter(|v| v.len() <= SessionCaps::MAX_CLAIMS)
        else {
            return Err(format!(
                "claims must be an array of at most {} claims",
                SessionCaps::MAX_CLAIMS
            ));
        };
        for (index, value) in values.iter().enumerate() {
            claim(value, &format!("claims[{index}]"))?;
        }
    }
    if let Some(value) = args.get("outcome")
        && !matches!(value.as_str(), Some("done" | "handover"))
    {
        return Err("outcome must be done or handover".into());
    }
    if let Some(carry) = args.get("carry_open_items")
        && (!carry.is_boolean() || args.get("outcome").and_then(Value::as_str) != Some("handover"))
    {
        return Err("carry_open_items must be boolean and is only allowed for handover".into());
    }
    if let Some(usage) = args.get("client_usage") {
        client_usage(usage)?;
    }
    match tool {
        "start_session" => {
            if args.contains_key("resume_session_id") && args.contains_key("continues_session") {
                return Err("cannot specify both resume_session_id and continues_session".into());
            }
            if let Some(parent) = args.get("delegated_by")
                && (!args.contains_key("task_id")
                    || !parent.as_str().is_some_and(|id| {
                        id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
                    }))
            {
                return Err("delegated_by requires a session id and task_id".into());
            }
            if !args.contains_key("goal")
                && !args.contains_key("resume_session_id")
                && !args.contains_key("continues_session")
                && !args.contains_key("task_id")
            {
                return Err("goal is required for fresh work".into());
            }
            if args.contains_key("resume_session_id") && !args.contains_key("expected_rev") {
                return Err("expected_rev is required with resume_session_id".into());
            }
            if args.contains_key("continues_session") && !args.contains_key("expected_rev") {
                return Err("expected_rev is required with continues_session".into());
            }
        }
        "update_work_state" => {
            if !args.contains_key("session_id") || !args.contains_key("expected_rev") {
                return Err("session_id and expected_rev are required".into());
            }
            if !args.contains_key("goal") && !args.contains_key("operations") {
                return Err("goal or operations is required".into());
            }
        }
        "close_session" => {
            if !args.contains_key("session_id") || !args.contains_key("expected_rev") {
                return Err("session_id and expected_rev are required".into());
            }
        }
        "get_work_session" if !args.contains_key("session_id") => {
            return Err("session_id is required".into());
        }
        "get_work_session" => {}
        _ => {}
    }
    let mut params = Map::new();
    for (key, value) in args {
        let name = match key.as_str() {
            "session_id" | "resume_session_id" => "id",
            "conversation_id" => "conversation",
            other => other,
        };
        params.insert(name.into(), value.clone());
    }
    let method = match tool {
        "start_session" => "session.start",
        "update_work_state" => "session.update",
        "close_session" => "session.close",
        "get_work_session" => "session.get",
        _ => unreachable!(),
    };
    Ok((method, Value::Object(params)))
}

/// What a session tool tells the agent.
/// `update_work_state` (`session.update`) replies compactly with only the new
/// revision, one line per change, and warnings; `start_session`, `close_session`
/// and `get_work_session` keep the full state.
pub(super) fn session_reply(method: &str, result: Result<Value, Error>) -> Value {
    let text = match result {
        Ok(value) => {
            let id = value.get("id").and_then(Value::as_str).unwrap_or("?");
            let status = value.get("status").and_then(Value::as_str).unwrap_or("?");
            let rev = value.get("rev").and_then(Value::as_u64).unwrap_or(0);
            if method == "session.update" {
                let mut out = format!("Session `{id}` ({status}, rev {rev}).");
                if let Some(changes) = value.get("changes").and_then(Value::as_array)
                    && !changes.is_empty()
                {
                    out.push_str("\nChanges:");
                    for change in changes {
                        if let Some(line) = change.as_str() {
                            out.push_str(&format!("\n- {line}"));
                        }
                    }
                }
                if let Some(warnings) = value.get("warnings").and_then(Value::as_array)
                    && !warnings.is_empty()
                {
                    out.push_str("\nWarnings:");
                    for warning in warnings {
                        if let Some(line) = warning.as_str() {
                            out.push_str(&format!("\n- {line}"));
                        }
                    }
                }
                return json!({"content":[{"type":"text","text":out}],"isError":false});
            }
            let next = match (status, value["continued_by"].as_str()) {
                ("handover", Some(next)) => format!("Work continued in session `{next}`."),
                ("handover", None) => "It now waits for pickup. Resume with start_session using resume_session_id and expected_rev. Omit goal to keep it.".to_owned(),
                ("closed", _) => "It is closed.".to_owned(),
                _ => format!("Use expected_rev={rev} for the next update; call get_work_session after Conflict."),
            };
            let candidates = value
                .get("candidates")
                .and_then(Value::as_array)
                .filter(|c| !c.is_empty())
                .map(|c| {
                    format!(
                        "\nThis project has {} other session(s) you may be continuing (listed under candidates). If one of them is this work, resume it with resume_session_id instead of keeping this new one.",
                        c.len()
                    )
                })
                .unwrap_or_default();
            let notes = if value["relevant_notes"].as_array().is_some_and(|n| !n.is_empty()) {
                "\nRecall by id any note under relevant_notes before relying on it."
            } else {
                ""
            };
            return json!({"content":[{"type":"text","text":format!(
                "Session `{id}` ({status}, rev {rev}). {next}{candidates}{notes}\n{}",
                value
            )}],"isError":false});
        }
        Err(Error::Unauthorized) => {
            "The developer has not allowed this project's agents to record work sessions (Precept, Agents page). Do not retry.".to_owned()
        }
        Err(Error::NotFound) => {
            "NotFound. Check get_effective_context with the original conversation_id if known. Inspect work_hint.conversation_session and confirm the intended work with get_work_session before writing. Do not guess an ID or start duplicate work.".to_owned()
        }
        Err(Error::InvalidTransition) => "InvalidTransition. The session must be open to change it. Resume a handed-over session with start_session using resume_session_id and expected_rev. For a closed session, start a new one.".to_owned(),
        Err(Error::Conflict) => {
            "Conflict. Read the intended session with get_work_session. Check the goal and status, then retry only outstanding changes using the current revision as expected_rev.".to_owned()
        }
        Err(Error::InvalidWorkState { field, reason }) => {
            format!("Invalid work state at {field}: {reason}.")
        }
        Err(Error::InvalidRequest) => {
            "Invalid work-session arguments; check the tool schema and field types.".to_owned()
        }
        Err(_) => {
            "Precept could not record the session. Do not retry; continue your task.".to_owned()
        }
    };
    crate::protocol::tool_error(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_requests_map_to_single_item_ipc_operations() {
        let args = serde_json::from_value(json!({
            "session_id":"ab",
            "expected_rev":4,
            "operations":[
                {"op":"add","item":{"id":"ui","text":"UI","kind":"task","depends_on":["api"]}},
                {"op":"start","id":"ui"},
                {"op":"block","id":"ui","reason":"Waiting for API review"}
            ]
        }))
        .unwrap();
        let (method, params) = request("update_work_state", &args).unwrap();
        assert_eq!(method, "session.update");
        assert_eq!(params["id"], "ab");
        assert_eq!(params["expected_rev"], 4);
        assert_eq!(params["operations"][0]["item"]["depends_on"][0], "api");
    }

    #[test]
    fn claims_constraints_and_handover_pass_through_checked() {
        let args = serde_json::from_value(json!({
            "session_id":"ab","expected_rev":2,
            "operations":[
                {"op":"claim","claim":{"check":"cargo test","status":"PASS","item":"ui"}},
                {"op":"constrain","text":"do not push"}
            ]
        }))
        .unwrap();
        let (_, params) = request("update_work_state", &args).unwrap();
        assert_eq!(params["operations"][0]["claim"]["status"], "PASS");
        let close = serde_json::from_value(json!({
            "session_id":"ab","expected_rev":3,"outcome":"handover",
            "claims":[{"check":"windows acceptance","status":"NOT_RUN","reason":"no host"}],
            "client_usage":{"model":"synthetic-model","input_tokens":120,"cached_input_tokens":20,
                "output_tokens":30,"cost_usd_micros":42,"source":"claude_otel","cost_estimated":true}
        }))
        .unwrap();
        let (method, params) = request("close_session", &close).unwrap();
        assert_eq!(
            (method, params["outcome"].as_str()),
            ("session.close", Some("handover"))
        );
        assert_eq!(params["client_usage"]["input_tokens"], 120);
        assert_eq!(params["client_usage"]["source"], "claude_otel");
        assert_eq!(params["client_usage"]["cost_estimated"], true);
        for bad in [
            json!({"session_id":"ab","expected_rev":3,"outcome":"later"}),
            json!({"session_id":"ab","expected_rev":3,"claims":[{"check":"x","status":"OK"}]}),
            json!({"session_id":"ab","expected_rev":3,"claims":[{"check":"x","status":"PASS","level":"verified"}]}),
            json!({"session_id":"ab","expected_rev":3,"client_usage":{"model":"bad\nmodel"}}),
            json!({"session_id":"ab","expected_rev":3,"client_usage":{"input_tokens":-1}}),
            json!({"session_id":"ab","expected_rev":3,"client_usage":{"source":"x".repeat(49)}}),
            json!({"session_id":"ab","expected_rev":3,"client_usage":{"source":"otel\n"}}),
            json!({"session_id":"ab","expected_rev":3,"client_usage":{"source":"非ASCII"}}),
            json!({"session_id":"ab","expected_rev":3,"client_usage":{"cost_estimated":"yes"}}),
            json!({"session_id":"ab","expected_rev":3,"client_usage":{"other":1}}),
        ] {
            let args = serde_json::from_value(bad.clone()).unwrap();
            assert!(request("close_session", &args).is_err(), "{bad}");
        }
        let start =
            serde_json::from_value(json!({"goal":"Ship","constraints":["do not push"]})).unwrap();
        assert!(request("start_session", &start).is_ok());
        let cont = serde_json::from_value(json!({
            "continues_session":"0123456789abcdef","expected_rev":4
        }))
        .unwrap();
        let (method, params) = request("start_session", &cont).unwrap();
        assert_eq!(method, "session.start");
        assert_eq!(params["continues_session"], "0123456789abcdef");
        let resume = serde_json::from_value(json!({
            "resume_session_id":"0123456789abcdef","expected_rev":4,
            "goal":"Ship","conversation_id":"next-conversation"
        }))
        .unwrap();
        let (method, params) = request("start_session", &resume).unwrap();
        assert_eq!(method, "session.start");
        assert_eq!(params["id"], "0123456789abcdef");
        assert_eq!(params["conversation"], "next-conversation");
        let reply = session_reply(
            "session.close",
            Ok(json!({"id":"ab","status":"handover","rev":4})),
        );
        assert!(
            reply["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("waits for pickup")
        );
        let fresh = session_reply(
            "session.start",
            Ok(json!({"id":"cd","status":"open","rev":1,
            "candidates":[{"id":"ab","status":"handover"}]})),
        );
        assert!(
            fresh["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("resume it with resume_session_id")
        );
    }

    #[test]
    fn invalid_operations_name_the_exact_field() {
        let args = serde_json::from_value(json!({
            "session_id":"ab",
            "expected_rev":4,
            "operations":[{"op":"block","id":"ui"}]
        }))
        .unwrap();
        let error = request("update_work_state", &args).unwrap_err();
        assert!(error.contains("operations[0].reason"), "{error}");
        let error = request("close_session", &args).unwrap_err();
        assert!(error.contains("operations[0].reason"), "{error}");
    }

    #[test]
    fn replies_return_compact_updates_full_reads_and_precise_daemon_validation() {
        let full = session_reply(
            "session.get",
            Ok(json!({
                "id":"ab","status":"open","rev":4,"goal":"Ship","items":[{"id":"api","text":"API"}]
            })),
        );
        let text = full["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("Session `ab` (open, rev 4)."));
        assert!(text.contains("expected_rev=4") && text.contains("\"items\""));

        let compact = session_reply(
            "session.update",
            Ok(json!({
                "id":"ab","status":"open","rev":5,
                "changes":["started `api`","claimed `c1` (cargo test): PASS"],
                "warnings":["active decisions at 10/12 (near cap)"]
            })),
        );
        let text = compact["content"][0]["text"].as_str().unwrap();
        assert_eq!(
            text,
            "Session `ab` (open, rev 5).\nChanges:\n- started `api`\n- claimed `c1` (cargo test): PASS\nWarnings:\n- active decisions at 10/12 (near cap)"
        );

        let bad = session_reply(
            "session.update",
            Err(Error::InvalidWorkState {
                field: "operations[0].id".into(),
                reason: "item not found".into(),
            }),
        );
        assert_eq!(bad["isError"], true);
        assert_eq!(
            bad["content"][0]["text"],
            "Invalid work state at operations[0].id: item not found."
        );
    }
}

#[cfg(test)]
mod task_continuity_tests {
    use super::*;

    #[test]
    fn work_history_reports_are_bounded_and_forwarded() {
        let args = json!({"task_id":"deadbeef","delegated_by":"0123456789abcdef"});
        assert_eq!(
            request("start_session", args.as_object().unwrap())
                .unwrap()
                .1["delegated_by"],
            args["delegated_by"]
        );
        let bad = json!({"goal":"Child","delegated_by":"0123456789abcdef"});
        assert!(request("start_session", bad.as_object().unwrap()).is_err());
        for usage in [
            json!({"model_changes":["b"]}),
            json!({"model":"a","model_changes":["a"]}),
            json!({"model":"a","model_changes":["b","b"]}),
            json!({"includes_children":"false"}),
        ] {
            assert!(client_usage(&usage).is_err());
        }
        let close = json!({"session_id":"ab","expected_rev":1,"client_usage":{"model":"a","model_changes":["b","a"],"includes_children":true}});
        assert_eq!(
            request("close_session", close.as_object().unwrap())
                .unwrap()
                .1["client_usage"],
            close["client_usage"]
        );
    }

    #[test]
    fn task_startup_and_constraint_acknowledgement_pass_through() {
        let start = serde_json::from_value(json!({
            "task_id":"01234567",
            "include_context":true,
            "selector":{"path":"src/lib.rs","task_tags":["relay"]}
        }))
        .unwrap();
        let (method, params) = request("start_session", &start).unwrap();
        assert_eq!(method, "session.start");
        assert_eq!(params["task_id"], "01234567");
        assert_eq!(params["include_context"], true);
        assert_eq!(params["selector"]["path"], "src/lib.rs");

        let update = serde_json::from_value(json!({
            "session_id":"0123456789abcdef","expected_rev":2,
            "operations":[{"op":"ack_constraint","text":"do not push"}]
        }))
        .unwrap();
        let (_, params) = request("update_work_state", &update).unwrap();
        assert_eq!(params["operations"][0]["op"], "ack_constraint");
        assert!(request("close_session", &update).is_ok());

        let invalid = serde_json::from_value(json!({
            "goal":"Missing context flag","selector":{"language":"rust"}
        }))
        .unwrap();
        assert!(request("start_session", &invalid).is_err());
    }
}
