use crate::work_session;
use precept_ipc::Error;
use serde_json::{Value, json};

pub(super) const LEGACY: &str = "2025-11-25";
pub(super) const STATELESS: &str = "2026-07-28";

pub(super) fn info() -> Value {
    json!({"name":"precept","version":env!("CARGO_PKG_VERSION")})
}

/// Sent once in `initialize`: what the server is for and when to call it.
pub(super) const INSTRUCTIONS: &str = "Precept serves only the registered project containing this session's folder: the developer's confirmed preferences, repository contracts, Tasks, work sessions and memory. For multi-step work where recording is allowed, call start_session(goal, items, include_context: true, selector: ...) before planning or editing; use task_id when joining an open Task, or resume_session_id/continues_session for a handover. This one call returns the applicable context slice, so do not also call get_effective_context for startup. For read-only or single-turn work without a session, call get_effective_context(selector: ...) directly. Scoped reads return full bodies for matching rules and body_omitted index entries for others; use explain_rule for an omitted or conflicting rule. Re-read context after compaction. Current repository files and contracts outrank preferences; report conflicts instead of choosing silently. Where allowed, suggest_rule files lasting preferences or conventions for review; only the developer's opt-in agent-maintained setting confirms new advisory rules directly. Keep the work session current with update_work_state: record user constraints with constrain when stated, acknowledge them with ack_constraint (reported, never verified), and claim checks as they happen. Put final item, claim, constraint and decision updates in close_session operations; use outcome done when finished or handover when another agent or conversation continues. A short fresh task needs only start_session and close_session. Memory holds unreviewed project notes: remember environment facts, cautions, lessons and attempts; recall before repeating attempts, report adoption with use_only=true, and replace or dispute corrected beliefs promptly. Rules and current code always win over memory.";

pub(super) fn prompts() -> Value {
    json!([
        {
            "name": "tidy-memory",
            "description": "Review and tidy this project's Precept memory using the upkeep index: merge duplicates, reaffirm verified notes, replace or dispute outdated ones, and forget obsolete notes safely."
        }
    ])
}

pub(super) fn prompt_get(name: &str) -> Option<Value> {
    if name != "tidy-memory" {
        return None;
    }
    let text = "\
Tidy this project's Precept memory now using the memory tools:

1. Call `recall` with `{\"upkeep\": true}` to list upkeep candidates in priority order: notes written this session, possible duplicates, unused notes older than 14 days, fading notes, unresolved attempts, and disputed notes.
2. For any note you need to verify before acting, call `recall` with `{\"id\": \"<id>\"}` to read its full body and check it against the current repository files, code or tests.
3. For each candidate, choose the right action:
   - **Replace** a wrong or outdated belief with `remember` passing `replaces: \"<old_id>\"` and a distinct title or kind so history stays visible to the developer.
   - **Merge** duplicates by keeping or updating the clearest note with `remember`, then removing the redundant duplicate with `forget`.
   - **Reaffirm** notes you verified still hold with `reaffirm` (state what verified it in `basis`).
   - **Resolve** an open `attempt` whose answer is now known by recording a `lesson` with `resolves: \"<attempt_id>\"`.
   - **Forget** obsolete agent notes that are no longer relevant with `forget` (agent forgetting is recoverable by the developer for 14 days).
   - **Never forget** a note the developer pinned, edited or confirmed, or any note you cannot verify/judge: leave it alone unless directly contradicted in the same scope, then call `dispute`.
4. Finish with a concise summary of what you reaffirmed, merged, replaced, resolved, disputed or forgot.";
    Some(json!({
        "description": "Review and tidy this project's Precept memory using the upkeep index.",
        "messages": [
            {
                "role": "user",
                "content": {
                    "type": "text",
                    "text": text
                }
            }
        ]
    }))
}

pub(super) fn annotations(read_only: bool, destructive: bool, idempotent: bool) -> Value {
    json!({
        "readOnlyHint": read_only,
        "destructiveHint": destructive,
        "idempotentHint": idempotent,
        "openWorldHint": false
    })
}

#[cfg(test)]
pub(super) fn tools() -> Value {
    tools_for(true)
}

pub(super) fn tools_for(may_propose: bool) -> Value {
    let read_annotations = annotations(true, false, true);
    let write_annotations = annotations(false, false, false);
    let changing_annotations = annotations(false, true, false);
    let selector = json!({"type":"object","properties":{
        "agent_id":{"type":"string"},"path":{"type":"string"},"language":{"type":"string"},
        "task_tags":{"type":"array","items":{"type":"string"},"maxItems":64}
    },"additionalProperties":false});
    let [
        start_session,
        update_work_state,
        close_session,
        get_work_session,
    ] = work_session::tools();
    let tools = json!([
        {"name":"get_effective_context","description":"Read the developer's confirmed preferences and applicable rules, plus Task, session and memory summaries. For read-only work, pass a path, language or task_tags selector: matching rules keep full bodies and others become body_omitted index entries. Use get_work_session for full work state, recall for note bodies and explain_rule for omitted rules. Selector labels never grant authorization.","annotations":read_annotations,"inputSchema":{"type":"object","properties":{"conversation_id":{"type":"string","minLength":1,"maxLength":128,"description":"Original conversation key for an open-session hint"},"include_documents":{"type":"boolean","default":false},"compact":{"type":"boolean","default":false},"selector":selector},"additionalProperties":false}},
        {"name":"explain_rule","description":"Show which rules for a key apply and why others do not. Use for missing or conflicting rules. Read-only.","annotations":read_annotations,"inputSchema":{"type":"object","properties":{"key":{"type":"string","maxLength":120},"selector":selector},"required":["key"],"additionalProperties":false}},
        {"name":"suggest_rule","description":"Suggest a lasting preference or verified convention for operator review. Use a kebab-case key and omit one-off instructions and private data. Updates and hard or verify rules always need review. Only new advisory rules can take effect immediately under the matching agent-maintained setting. To update a confirmed rule, pass replaces with its ID from get_effective_context and keep its scope (the key can be omitted).","annotations":write_annotations,"inputSchema":{"type":"object","properties":{
            "scope":{"type":"string","enum":["project","personal"]},
            "key":{"type":"string","maxLength":120},
            "value":{"type":"string","maxLength":4096,"description":"State when the rule applies, what to check or do, and permitted alternatives where helpful."},
            "tags":{"type":"array","items":{"type":"string"},"maxItems":8,"description":"Short lowercase labels; defaults to [\"agent\"]"},
            "applies_to":{"type":"object","properties":{
                "agents":{"type":"array","items":{"type":"string"}},
                "languages":{"type":"array","items":{"type":"string"}},
                "paths":{"type":"array","items":{"type":"string"}},
                "task_tags":{"type":"array","items":{"type":"string"}}
            },"additionalProperties":false},
            "enforcement":{"type":"string","enum":["advisory","verify","hard"]},
            "replaces":{"type":"integer","minimum":1,"description":"The id of the confirmed rule this updates (same scope); key may then be left out"}
        },"required":["scope","value"],"additionalProperties":false}},
        start_session,
        update_work_state,
        close_session,
        get_work_session,
        {"name":"remember","description":"Save a project note without secrets or personal data. Same kind and title updates it. For corrections use replaces with a new title or kind. Dispute if unsure.","annotations":changing_annotations,"inputSchema":{"type":"object","properties":{
            "kind":{"type":"string","enum":["environment","caution","lesson","attempt"]},
            "title":{"type":"string","maxLength":120},
            "body":{"type":"string","maxLength":2000},
            "resolves":{"type":"string","description":"Attempt ID resolved by this lesson"},
            "replaces":{"type":"string","description":"Superseded note ID"}
        },"required":["kind","title","body"],"additionalProperties":false}},
        {"name":"recall","description":"Search memory by topic or package@version and platform. Prefer index for scope, id for text, upkeep for review.","annotations":annotations(true, false, false),"inputSchema":{"type":"object","properties":{
            "query":{"type":"string","maxLength":200},
            "kind":{"type":"string","enum":["environment","caution","lesson","attempt"]},
            "limit":{"type":"integer","minimum":1,"maximum":50},
            "index":{"type":"boolean","default":false},
            "mine":{"type":"boolean","default":false,"description":"Written or updated by this agent"},
            "since_ms":{"type":"integer","minimum":0,"description":"Updated since Unix ms"},
            "upkeep":{"type":"boolean","default":false,"description":"Uncounted review list. Omit query and index."},
            "id":{"type":"string"}
        },"additionalProperties":false}},
        {"name":"reaffirm","description":"Adopt without testing: use_only=true, no basis or scope. Fresh verification: false, new basis and matching scope.","annotations":write_annotations,"inputSchema":{"type":"object","properties":{
            "id":{"type":"string"},
            "basis":{"type":"string","maxLength":300},
            "revision":{"type":"integer","minimum":1},"use_only":{"type":"boolean"},
            "scope":{"type":"object","required":["check"],"additionalProperties":false,"properties":{
                "check":{"enum":["source","build","test","runtime"],"type":"string"},
                "toolchain":{"type":"string","maxLength":64},"dependency":{"type":"string","maxLength":64},
                "platform":{"type":"string","maxLength":64},"mode":{"type":"string","maxLength":64}
            }}
        },"required":["id","revision","use_only"],"additionalProperties":false}},
        {"name":"dispute","description":"Withhold only for direct contradiction in the same scope. Include stored scope if present.","annotations":changing_annotations,"inputSchema":{"type":"object","properties":{
            "id":{"type":"string"},
            "revision":{"type":"integer","minimum":1},"scope":{"type":"object"},"reason":{"type":"string","maxLength":240}
        },"required":["id","revision","reason"],"additionalProperties":false}},
        {"name":"forget","description":"Remove an obsolete note. The operator can recover it for 14 days. Keep uncertain notes.","annotations":changing_annotations,"inputSchema":{"type":"object","properties":{
            "id":{"type":"string"}
        },"required":["id"],"additionalProperties":false}}
    ]);
    if may_propose {
        return tools;
    }
    Value::Array(
        tools
            .as_array()
            .expect("tool schemas are an array")
            .iter()
            .filter(|tool| {
                matches!(
                    tool["name"].as_str(),
                    Some("get_effective_context" | "explain_rule" | "get_work_session" | "recall")
                )
            })
            .cloned()
            .collect(),
    )
}

pub(super) fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

pub(super) fn tool_error(message: &str) -> Value {
    json!({"content":[{"type":"text","text":message}],"isError":true})
}

/// What `suggest_rule` tells the agent: the outcome and what to do next.
pub(super) fn suggestion_reply(result: Result<Value, Error>) -> Value {
    let text = match result {
        Ok(v) => {
            let id = v.get("id").and_then(Value::as_str).unwrap_or("?");
            if v.get("status").and_then(Value::as_str) == Some("confirmed") {
                return json!({"content":[{"type":"text","text":format!(
                    "Added and confirmed rule #{id} under the developer's agent-maintained rules setting. The developer can review or revoke it in Precept."
                )}],"isError":false});
            }
            return json!({"content":[{"type":"text","text":format!(
                "Filed as suggestion #{id}. It is not active: the developer reviews it in Precept. Keep following your current instructions; you may mention the suggestion in your reply."
            )}],"isError":false});
        }
        Err(Error::Unauthorized) => {
            "The developer has not allowed this project's agents to suggest rules (Precept, Agents page). Do not retry; mention the rule in your reply instead."
        }
        Err(Error::Unavailable) => {
            "Precept is not accepting suggestions for this project now (propose access is off). Do not retry; mention the rule in your reply instead."
        }
        Err(Error::Conflict) => {
            "This exact rule is already suggested or confirmed, or an existing confirmed rule already uses this key under agent-maintained rules. Nothing was filed."
        }
        Err(Error::Capacity) => {
            "The suggestion limit is reached for now. Do not file more; mention further rules in your reply."
        }
        Err(Error::NotFound) => {
            "replaces names no confirmed rule of that scope. Check the id and scope in get_effective_context, or file a new rule without replaces."
        }
        Err(Error::InvalidTransition) => {
            "The daemon refused this rule transition. Nothing was filed. Do not retry automatically."
        }
        Err(Error::ScopeMismatch | Error::InvalidRequest) => {
            "Invalid suggestion: check the key (short, kebab-case), value, tags, applies_to and enforcement."
        }
        Err(_) => {
            "Precept could not file the suggestion. Do not retry; mention the rule in your reply instead."
        }
    };
    tool_error(text)
}

/// What a memory tool tells the agent.
pub(super) fn memory_reply(method: &str, result: Result<Value, Error>) -> Value {
    let text = match result {
        Ok(v) => {
            let line = |e: &Value| {
                let mut out = format!(
                    "- [{}] {} ({}): {}",
                    e["kind"].as_str().unwrap_or("?"),
                    e["title"].as_str().unwrap_or("?"),
                    e["id"].as_str().unwrap_or("?"),
                    e["body"].as_str().unwrap_or("")
                );
                if let Some(rev) = e["revision"].as_u64() {
                    out.push_str(&format!(" [revision {rev}]"));
                }
                if method == "memory.get" && e["confirmations"].as_u64().unwrap_or(0) > 0 {
                    let mut report = serde_json::Map::new();
                    for key in ["basis", "scope", "checked_in", "confirmed_on"] {
                        if !e[key].is_null() {
                            report.insert(key.to_owned(), e[key].clone());
                        }
                    }
                    if !report.is_empty() {
                        out.push_str(&format!(
                            "\nLast reported evidence (check applicability): {}",
                            Value::Object(report)
                        ));
                    }
                }
                if method == "memory.get" {
                    out.push_str("\nDifferent target or insufficient evidence: leave unchanged. Adoption alone: reaffirm(use_only=true), omit basis and scope. Only a fresh matching check can verify or contradict this note.");
                }
                if let Some(id) = e["replaced_by"].as_str() {
                    out.push_str(&format!(" — Replaced by {id}."));
                }
                if let Some(reason) = e["disputed"]["reason"].as_str() {
                    out.push_str(&format!(" — Disputed: {reason}"));
                }
                if let Some(notice) = e["notice"].as_str() {
                    out.push_str(&format!(" — {notice}"));
                }
                out
            };
            let text = match method {
                "memory.remember" => format!(
                    "Memory {}: {}",
                    v["status"].as_str().unwrap_or("kept"),
                    line(&v["entry"])
                ),
                "memory.get" => format!("Memory note: {}", line(&v["entry"])),
                "memory.recall" => {
                    let entries = v["entries"].as_array().cloned().unwrap_or_default();
                    if v["upkeep"] == json!(true) {
                        if entries.is_empty() {
                            "Memory upkeep index: nothing needs attention right now.".to_owned()
                        } else {
                            let mut out = String::from(
                                "Memory upkeep index (agents' notes, unreviewed; fetch full text with recall id=...):\n",
                            );
                            for e in &entries {
                                let mut flags = Vec::new();
                                if e["pinned"] == json!(true) {
                                    flags.push("pinned");
                                }
                                if e["edited_by_operator"] == json!(true) {
                                    flags.push("operator-edited");
                                }
                                let flag_str = if flags.is_empty() {
                                    String::new()
                                } else {
                                    format!(" [{}]", flags.join(", "))
                                };
                                out.push_str(&format!(
                                    "- [{}] {} ({}){flag_str} — {}\n",
                                    e["kind"].as_str().unwrap_or("?"),
                                    e["title"].as_str().unwrap_or("?"),
                                    e["id"].as_str().unwrap_or("?"),
                                    e["reason"].as_str().unwrap_or("?")
                                ));
                            }
                            out
                        }
                    } else if entries.is_empty() {
                        "No memory notes match.".to_owned()
                    } else if v["index"] == json!(true) {
                        let mut out = String::from(
                            "Memory index (agents' notes, unreviewed; fetch a note's full text with recall id=...):\n",
                        );
                        for e in &entries {
                            out.push_str(&format!(
                                "- [{}] {} ({} weight {})",
                                e["kind"].as_str().unwrap_or("?"),
                                e["title"].as_str().unwrap_or("?"),
                                e["id"].as_str().unwrap_or("?"),
                                e["weight"]
                            ));
                            if let Some(scope) = e.get("scope").filter(|s| s.is_object()) {
                                out.push_str(&format!(" scope {scope}"));
                            }
                            out.push('\n');
                        }
                        out
                    } else {
                        let mut out = String::from(
                            "Memory notes (agents' notes, unreviewed; rules and current code win):\n",
                        );
                        for e in &entries {
                            out.push_str(&line(e));
                            out.push('\n');
                        }
                        out
                    }
                }
                "memory.reaffirm" if v["use_only"] == true => {
                    "Recorded use without confirmation.".to_owned()
                }
                "memory.reaffirm" => "Reaffirmed.".to_owned(),
                "memory.dispute" => {
                    "Disputed. The developer can restore or delete the note.".to_owned()
                }
                _ => {
                    let days = v["recoverable_days"].as_u64().unwrap_or(14);
                    format!("Forgotten (recoverable by the developer for {days} days).")
                }
            };
            return json!({"content":[{"type":"text","text":text}],"isError":false});
        }
        Err(Error::Unauthorized) => {
            "The developer has not allowed this project's agents to write (Precept, Agents page). Do not retry; mention the note in your reply instead."
        }
        Err(Error::NotFound) => "No memory note has that id; recall to find it.",
        Err(Error::MemoryReplaced) => {
            "That note was already replaced. Recall it by id to find its replacement."
        }
        Err(Error::MemoryDisputed) => {
            "That note is disputed. The developer can restore or delete it."
        }
        Err(Error::MemorySelfReplacement) => {
            "A note cannot replace itself. Give the new note a distinct kind or title."
        }
        Err(Error::MemoryProtected) => {
            "The developer pinned or edited this note. If it may be wrong, dispute it."
        }
        Err(Error::Conflict) if matches!(method, "memory.reaffirm" | "memory.dispute") => {
            "Revision or scope differs. Recall again. Leave unrelated evidence unchanged."
        }
        Err(Error::InvalidRequest) if method == "memory.reaffirm" => {
            "Check revision and basis. Scope requires both and simple labels without paths. Use only requires a revision and no evidence."
        }
        Err(Error::InvalidRequest) if method == "memory.dispute" => {
            "Provide a valid note id and a reason of at most 240 characters, without control characters."
        }
        Err(Error::InvalidRequest) => {
            "Invalid note: a kind, a title (at most 120 characters) and a text (at most 2000), without control characters."
        }
        Err(Error::Conflict) => "Another note of that kind already has this title.",
        Err(_) => "Precept could not reach project memory. Do not retry; continue your task.",
    };
    tool_error(text)
}
