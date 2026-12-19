use crate::{
    binding::{Binding, UNBOUND, client_label, format_client_label, resolve},
    protocol::{
        INSTRUCTIONS, LEGACY, STATELESS, error, info, memory_reply, prompt_get, prompts,
        suggestion_reply, tool_error, tools_for,
    },
    work_session,
};
use precept_core::agents::{Agent, BindingSource};
use precept_ipc::{Access, Client, Error, Location, load_credential};
use serde_json::{Value, json};
use std::path::PathBuf;

/// One random conversation key per `precept-mcp` process: `mcp-<16 lowercase hex>`.
pub(super) fn conversation_key() -> precept_ipc::Result<String> {
    let mut nonce = [0_u8; 8];
    getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
    let mut key = String::with_capacity(20);
    key.push_str("mcp-");
    for b in nonce {
        use std::fmt::Write;
        let _ = write!(&mut key, "{b:02x}");
    }
    Ok(key)
}

pub(super) struct Bridge {
    pub(super) trace: bool,
    location: Location,
    /// The harness named by `--agent`, when configured.
    agent: Option<&'static Agent>,
    /// Per-process conversation key used when a tool call omits `conversation_id`.
    conversation: String,
    /// The served project and optional linked worktree; `None`
    /// serves nothing. Tool calls reload the project's current capability.
    bound: Option<Binding>,
    /// How the current binding was established, never its folder.
    binding_source: BindingSource,
    /// The current binding's "started" evidence was recorded.
    started: bool,
    initialized: bool,
    ready: bool,
    /// The client label passed to the daemon's activity log and session
    /// attribution (bounded, printable; `--agent` combined with `clientInfo`).
    client: Option<String>,
    /// Only a successful start/resume selects work for subsequent attribution.
    /// Looking up another session does not switch the client to that work.
    session: Option<String>,
    /// Captured once. Late registration can only resolve this same directory.
    launch: Option<PathBuf>,
}

impl Bridge {
    #[cfg(test)]
    pub(super) fn new(
        location: Location,
        agent: Option<&'static Agent>,
    ) -> precept_ipc::Result<Self> {
        Self::with_source(location, agent, BindingSource::Cwd)
    }

    pub(super) fn with_source(
        location: Location,
        agent: Option<&'static Agent>,
        binding_source: BindingSource,
    ) -> precept_ipc::Result<Self> {
        Ok(Self {
            trace: false,
            location,
            agent,
            conversation: conversation_key()?,
            bound: None,
            binding_source,
            started: false,
            initialized: false,
            ready: false,
            client: format_client_label(agent.map(|a| a.name), None),
            session: None,
            launch: std::env::current_dir().ok(),
        })
    }

    pub(super) fn build_request(
        &self,
        name: &Value,
        args: &Value,
    ) -> Result<(&'static str, Value), Result<Value, Value>> {
        let Some(args) = args.as_object() else {
            return Err(Err(error(
                Value::Null,
                -32602,
                "arguments must be an object",
            )));
        };
        let (method, params) = match name.as_str() {
            Some("get_effective_context") => {
                if args.keys().any(|k| {
                    ![
                        "include_documents",
                        "compact",
                        "selector",
                        "conversation_id",
                    ]
                    .contains(&k.as_str())
                }) || !args
                    .get("include_documents")
                    .unwrap_or(&Value::Bool(false))
                    .is_boolean()
                    || !args
                        .get("compact")
                        .unwrap_or(&Value::Bool(false))
                        .is_boolean()
                {
                    diagnose("get_effective_context refused: invalid arguments");
                    return Err(Ok(tool_error(
                        "include_documents and compact must be boolean",
                    )));
                }
                let mut params = json!({"include_documents":args.get("include_documents").unwrap_or(&Value::Bool(false)),"compact":args.get("compact").unwrap_or(&Value::Bool(false))});
                if let Some(value) = args.get("conversation_id") {
                    let Some(id) = value.as_str().filter(|id| {
                        !id.trim().is_empty()
                            && id.chars().count() <= 128
                            && !id.chars().any(char::is_control)
                    }) else {
                        return Err(Ok(tool_error("Invalid conversation_id")));
                    };
                    params["conversation"] = json!(id.trim());
                }
                if let Some(selector) = args.get("selector") {
                    let valid = serde_json::from_value::<precept_core::contracts::SelectorQuery>(
                        selector.clone(),
                    )
                    .is_ok_and(|q| q.validate().is_ok());
                    if !valid {
                        diagnose("get_effective_context refused: invalid selector");
                        return Err(Ok(tool_error("Invalid selector")));
                    }
                    params["selector"] = selector.clone();
                }
                ("context.get", params)
            }
            Some("explain_rule") => {
                let key_ok = args
                    .get("key")
                    .and_then(Value::as_str)
                    .is_some_and(|k| !k.is_empty() && k.chars().count() <= 120);
                if !key_ok || args.keys().any(|k| k != "key" && k != "selector") {
                    diagnose("explain_rule refused: invalid arguments");
                    return Err(Ok(tool_error(
                        "key (a rule key) is required; selector is optional",
                    )));
                }
                let mut params = json!({"key":args["key"]});
                if let Some(selector) = args.get("selector") {
                    let valid = serde_json::from_value::<precept_core::contracts::SelectorQuery>(
                        selector.clone(),
                    )
                    .is_ok_and(|q| q.validate().is_ok());
                    if !valid {
                        diagnose("explain_rule refused: invalid selector");
                        return Err(Ok(tool_error("Invalid selector")));
                    }
                    params["selector"] = selector.clone();
                }
                ("context.explain", params)
            }
            Some("suggest_rule") => {
                const KEYS: [&str; 7] = [
                    "scope",
                    "key",
                    "value",
                    "tags",
                    "applies_to",
                    "enforcement",
                    "replaces",
                ];
                let replaces = args.get("replaces");
                let required: &[&str] = if replaces.is_some() {
                    &["scope", "value"]
                } else {
                    &["scope", "key", "value"]
                };
                if args.keys().any(|k| !KEYS.contains(&k.as_str()))
                    || !required
                        .iter()
                        .all(|k| args.get(*k).is_some_and(Value::is_string))
                    || args.get("key").is_some_and(|k| !k.is_string())
                    || replaces.is_some_and(|r| r.as_i64().is_none_or(|n| n <= 0))
                {
                    diagnose("suggest_rule refused: invalid arguments");
                    return Err(Ok(tool_error(
                        "scope and value are required strings, and key unless replaces names the rule to update; only tags, applies_to, enforcement and replaces may be added",
                    )));
                }
                ("preference.suggest", Value::Object(args.clone()))
            }
            Some(tool @ ("remember" | "recall" | "reaffirm" | "dispute" | "forget")) => {
                let (allowed, required): (&[&str], &[&str]) = match tool {
                    "remember" => (
                        &["kind", "title", "body", "resolves", "replaces"],
                        &["kind", "title", "body"],
                    ),
                    "recall" => (
                        &[
                            "query", "kind", "limit", "index", "mine", "since_ms", "upkeep", "id",
                        ],
                        &[],
                    ),
                    "reaffirm" => (
                        &["id", "basis", "revision", "use_only", "scope"],
                        &["id", "revision", "use_only"],
                    ),
                    "dispute" => (
                        &["id", "reason", "revision", "scope"],
                        &["id", "reason", "revision"],
                    ),
                    _ => (&["id"], &["id"]),
                };
                let upkeep = args.get("upkeep").and_then(Value::as_bool).unwrap_or(false);
                let max_limit = if upkeep { 50 } else { 20 };
                if tool == "recall"
                    && args
                        .get("limit")
                        .is_some_and(|v| !v.as_u64().is_some_and(|n| (1..=max_limit).contains(&n)))
                {
                    diagnose("recall refused: invalid limit");
                    return Err(Ok(tool_error(
                        "Use limit 1-20 for search or index, 1-50 for upkeep. Omit limit for the default.",
                    )));
                }
                let typed = args.iter().all(|(k, v)| match k.as_str() {
                    "limit" => true, // Range checked above for recall.
                    "revision" => v.as_u64().is_some_and(|r| r > 0),
                    "scope" => v.is_object(),
                    "index" | "mine" | "upkeep" | "use_only" => v.is_boolean(),
                    "since_ms" => v.as_u64().is_some(),
                    _ => v.is_string(),
                });
                // Fetching by id takes no search arguments; upkeep cannot combine
                // with query or index.
                let exclusive = (tool != "recall" || !args.contains_key("id") || args.len() == 1)
                    && (!upkeep
                        || (!args.contains_key("query")
                            && !args.get("index").and_then(Value::as_bool).unwrap_or(false)));
                if args.keys().any(|k| !allowed.contains(&k.as_str()))
                    || required.iter().any(|k| !args.contains_key(*k))
                    || !typed
                    || !exclusive
                    || args
                        .get("query")
                        .and_then(Value::as_str)
                        .is_some_and(|q| q.chars().count() > 200)
                {
                    diagnose("memory tool refused: invalid arguments");
                    return Err(Ok(tool_error(if tool == "recall" {
                        "Use id alone, search with query (up to 200 characters), or upkeep=true without query or index. Check field names and types."
                    } else {
                        "Invalid arguments: see the tool's schema"
                    })));
                }
                (
                    match tool {
                        "remember" => "memory.remember",
                        "recall" if args.contains_key("id") => "memory.get",
                        "recall" => "memory.recall",
                        "reaffirm" => "memory.reaffirm",
                        "dispute" => "memory.dispute",
                        _ => "memory.forget",
                    },
                    Value::Object(args.clone()),
                )
            }
            Some(
                tool @ ("start_session" | "update_work_state" | "close_session"
                | "get_work_session"),
            ) => match work_session::request(tool, args) {
                Ok(request) => request,
                Err(message) => {
                    diagnose("session tool refused: invalid arguments");
                    return Err(Ok(tool_error(&message)));
                }
            },
            _ => {
                diagnose("unknown tool requested");
                return Err(Err(error(Value::Null, -32602, "Unknown tool")));
            }
        };
        let mut params = params;
        if matches!(method, "session.start" | "context.get")
            && params
                .get("conversation")
                .and_then(Value::as_str)
                .is_none_or(|s| s.trim().is_empty())
        {
            params["conversation"] = json!(self.conversation);
        }
        if let Some(client) = &self.client {
            params["client"] = json!(client);
        }
        if let Some(session) = &self.session
            && method != "session.start"
            && !(method == "context.get" && args.contains_key("conversation_id"))
            && (!method.starts_with("session.") || params["id"] == *session)
        {
            params["session"] = json!(session);
        }
        Ok((method, params))
    }

    async fn tool(&mut self, name: &Value, args: &Value) -> Result<Value, Value> {
        let (method, mut params) = match self.build_request(name, args) {
            Ok(request) => request,
            Err(response) => return response,
        };
        let Some(bound) = &self.bound else {
            return Ok(tool_error(UNBOUND));
        };
        let project = bound.project.clone();
        let has_worktree = bound.worktree.is_some();
        if let Some(worktree) = &bound.worktree {
            params["worktree"] = json!(worktree);
        }
        let result = match self.connect(&project).await {
            Ok(mut client) => client.request(method, params).await,
            Err(e) => Err(e),
        };
        if self.trace
            && let Ok(data) = &result
        {
            if method == "memory.recall" {
                let count = data["entries"].as_array().map_or(0, Vec::len);
                let mode = if data["upkeep"] == true {
                    "upkeep"
                } else if data["index"] == true {
                    "index"
                } else {
                    "body"
                };
                diagnose(&format!("memory.recall response: {mode}, {count} entries"));
            } else {
                diagnose(&format!("{method} succeeded"));
            }
        }
        if has_worktree && matches!(result, Err(Error::ScopeMismatch)) {
            self.session = None;
            diagnose("linked worktree is no longer registered; serving nothing");
            return Ok(tool_error(UNBOUND));
        }
        if let Err(e) = &result {
            let code = match e {
                Error::InvalidWorkState { .. } => "InvalidWorkState".to_owned(),
                _ => e.to_string(),
            };
            diagnose(&format!("{method} failed: {code}"));
        }
        if method == "preference.suggest" {
            return Ok(suggestion_reply(result));
        }
        if method.starts_with("memory.") {
            return Ok(memory_reply(method, result));
        }
        if method.starts_with("session.") {
            match (&result, method) {
                (Ok(v), "session.start") => {
                    self.session = v["id"].as_str().map(str::to_owned);
                }
                (Ok(v), "session.close") if v["id"].as_str() == self.session.as_deref() => {
                    self.session = None;
                }
                _ => {}
            }
            return Ok(work_session::session_reply(method, result));
        }
        Ok(match result {
            Ok(data) => {
                json!({"content":[{"type":"text","text":data.to_string()}],"isError":false})
            }
            Err(_) => tool_error("IPC unavailable or request denied"),
        })
    }

    async fn connect(&self, project: &str) -> precept_ipc::Result<Client> {
        let path = self.location.credential_path(Some(project))?;
        let credential = load_credential(&self.location, &path)?;
        if !matches!(&credential.access, Access::Agent { project: name } if name == project) {
            return Err(Error::Unauthorized);
        }
        Client::connect(&self.location, &credential).await
    }

    pub(super) async fn bind(&mut self) {
        if self.bound.is_some() {
            return;
        }
        if let Some(dir) = &self.launch {
            self.bound = resolve(&self.location, dir).await;
        }
        if self.bound.is_some() {
            diagnose("serving the project of the launch directory");
            if self.ready || self.initialized {
                self.record_started().await;
            }
        } else {
            diagnose("launch directory has no unique registered project");
        }
    }

    /// The project's "started" evidence, with the client's own name, once
    /// per binding.
    async fn record_started(&mut self) {
        let Some(bound) = &self.bound else {
            return;
        };
        if self.started {
            return;
        }

        let mut params = json!({"binding_source": self.binding_source});
        if let Some(client) = &self.client {
            params["client"] = json!(client);
        }
        if let Some(worktree) = &bound.worktree {
            params["worktree"] = json!(worktree);
        }
        if let Ok(mut c) = self.connect(&bound.project).await {
            self.started = c.request("daemon.health", params).await.is_ok();
        }
    }

    /// Discovery metadata is not a tool grant; daemon-side tool calls remain authoritative.
    async fn may_propose(&mut self) -> bool {
        self.bind().await;
        let Some(bound) = &self.bound else {
            return false;
        };
        let Ok(mut client) = self.connect(&bound.project).await else {
            return false;
        };
        client
            .request("project.capabilities", json!({}))
            .await
            .ok()
            .and_then(|reply| reply["propose"].as_bool())
            .unwrap_or(false)
    }

    pub(super) async fn handle(&mut self, message: Value) -> Option<Value> {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        if !message.is_object() || message.get("jsonrpc") != Some(&json!("2.0")) {
            return Some(error(id, -32600, "Invalid JSON-RPC request"));
        }
        // This server sends no requests. Unsolicited replies cannot change scope.
        if message.get("method").is_none()
            && (message.get("result").is_some() || message.get("error").is_some())
        {
            return None;
        }
        if message.get("id").is_none() {
            let method = message.get("method").and_then(Value::as_str);
            if method == Some("notifications/initialized") {
                self.ready = self.initialized;
            }
            return None;
        }
        if !(id.is_string() || id.as_i64().is_some() || id.as_u64().is_some()) {
            return Some(error(Value::Null, -32600, "Invalid id"));
        }
        let params = message.get("params").cloned().unwrap_or(json!({}));
        if !params.is_object() {
            return Some(error(id, -32602, "params must be object"));
        }
        let method = message.get("method").and_then(Value::as_str);
        let meta = &params["_meta"];
        if params.get("_meta").is_some() && !meta.is_object() {
            return Some(error(id, -32602, "_meta must be an object"));
        }
        let version = meta.get("io.modelcontextprotocol/protocolVersion");
        let stateless = version.is_some();
        let client_info = &meta["io.modelcontextprotocol/clientInfo"];
        if let Some(version) = version {
            if !version.is_string() {
                return Some(error(id, -32602, "Invalid protocol version"));
            }
            if version != STATELESS {
                let mut response = error(id, -32022, "Unsupported protocol version");
                response["error"]["data"] =
                    json!({"supported":[STATELESS, LEGACY],"requested":version});
                return Some(response);
            }
            if !meta["io.modelcontextprotocol/clientCapabilities"].is_object()
                || (meta.get("io.modelcontextprotocol/clientInfo").is_some()
                    && !(client_info["name"].is_string() && client_info["version"].is_string()))
            {
                return Some(error(
                    id,
                    -32602,
                    "Expected clientCapabilities and optional clientInfo with name and version",
                ));
            }
        }
        if !stateless
            && (method == Some("server/discover")
                || meta
                    .get("io.modelcontextprotocol/clientCapabilities")
                    .is_some()
                || meta.get("io.modelcontextprotocol/clientInfo").is_some())
        {
            return Some(error(id, -32602, "Missing protocolVersion in _meta"));
        }
        if self.trace
            && let Some(
                stage @ ("initialize" | "server/discover" | "tools/list" | "tools/call"
                | "prompts/list" | "prompts/get"),
            ) = method
        {
            diagnose(&format!("{stage} received"));
        }
        let mut result = match method {
            Some("server/discover") if stateless => json!({
                "supportedVersions":[STATELESS,LEGACY], "capabilities":{"tools":{},"prompts":{}},
                "instructions":INSTRUCTIONS,"ttlMs":3600000,"cacheScope":"private"
            }),
            Some("initialize") if !stateless => {
                if !params.get("protocolVersion").is_some_and(Value::is_string) {
                    return Some(error(id, -32602, "protocolVersion required"));
                }
                self.initialized = true;
                self.ready = false;
                self.client = format_client_label(
                    self.agent.map(|a| a.name),
                    client_label(&params).as_deref(),
                );
                self.record_started().await;
                json!({"protocolVersion":LEGACY,"serverInfo":info(),"capabilities":{"tools":{},"prompts":{}},"instructions":INSTRUCTIONS})
            }
            Some("ping") if !stateless => json!({}),
            _ if !(stateless || self.ready) => {
                diagnose("missing MCP metadata or handshake");
                return Some(error(
                    id,
                    -32602,
                    "Supply protocolVersion and clientCapabilities in _meta or initialize the legacy connection",
                ));
            }
            Some("tools/list") => {
                let may_propose = self.may_propose().await;
                let tools = tools_for(may_propose);
                if self.trace {
                    diagnose(&format!(
                        "tools/list response: {} tools",
                        tools.as_array().unwrap().len()
                    ));
                }
                json!({"tools":tools})
            }
            Some("prompts/list") => {
                json!({"prompts":if self.may_propose().await { prompts() } else { json!([]) }})
            }
            Some("prompts/get") => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(error(id, -32602, "prompt name required"));
                };
                if let Some(args) = params.get("arguments")
                    && !args.as_object().is_some_and(|o| o.is_empty())
                {
                    return Some(error(id, -32602, "unexpected prompt arguments"));
                }
                let available = self.may_propose().await;
                match prompt_get(name).filter(|_| available) {
                    Some(prompt) => prompt,
                    None => {
                        return Some(error(id, -32602, "Unknown or unavailable prompt"));
                    }
                }
            }
            Some("tools/call") => {
                let previous = self.client.clone();
                if stateless {
                    self.client = format_client_label(
                        self.agent.map(|a| a.name),
                        client_label(&json!({"clientInfo":client_info})).as_deref(),
                    );
                }
                self.bind().await;
                self.record_started().await;
                let response = self
                    .tool(
                        &params["name"],
                        params.get("arguments").unwrap_or(&json!({})),
                    )
                    .await;
                self.client = previous;
                match response {
                    Ok(v) => v,
                    Err(mut v) => {
                        v["id"] = id;
                        return Some(v);
                    }
                }
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        if stateless {
            if matches!(method, Some("tools/list" | "prompts/list")) {
                result["ttlMs"] = json!(0);
                result["cacheScope"] = json!("private");
            }
            result["resultType"] = json!("complete");
            result["_meta"] = json!({"io.modelcontextprotocol/serverInfo":info()});
        }
        Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
    }
}

/// One sanitized diagnostic line on stderr (never stdout, never arguments,
/// values or paths): MCP clients show a server's stderr in their own logs.
fn diagnose(what: &str) {
    eprintln!("precept-mcp: {what}");
}
