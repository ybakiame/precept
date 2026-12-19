use crate::{
    binding::{Binding, UNBOUND, client_label, format_client_label, resolve, root_dirs},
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

/// The id of the one request this server sends: `roots/list`.
const ROOTS_REQUEST: &str = "precept-roots";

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
    location: Location,
    /// The harness named by `--agent`, when configured.
    agent: Option<&'static Agent>,
    /// Per-process conversation key used when a tool call omits `conversation_id`.
    conversation: String,
    /// The served project, credential and optional linked worktree; `None`
    /// serves nothing. Tool calls reload the project's current capability.
    bound: Option<Binding>,
    /// How the current binding was established, never its folder.
    binding_source: BindingSource,
    /// The client offered MCP roots in `initialize`.
    roots: bool,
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
    /// The folders the binding was last resolved from: an unbound server
    /// resolves them again at a tool call, so a project registered or moved
    /// after the server started is served without restarting the client.
    dirs: Vec<PathBuf>,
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
            location,
            agent,
            conversation: conversation_key()?,
            bound: None,
            binding_source,
            roots: false,
            started: false,
            initialized: false,
            ready: false,
            client: format_client_label(agent.map(|a| a.name), None),
            session: None,
            dirs: Vec::new(),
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
                -32700,
                "Malformed input: ValueError",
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
                let typed = args.iter().all(|(k, v)| match k.as_str() {
                    "limit" => v.as_u64().is_some_and(|n| (1..=max_limit).contains(&n)),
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
                {
                    diagnose("memory tool refused: invalid arguments");
                    return Err(Ok(tool_error("Invalid arguments: see the tool's schema")));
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
                return Err(Err(error(
                    Value::Null,
                    -32602,
                    &format!("Unknown tool: {}", name.as_str().unwrap_or("None")),
                )));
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
        if self.bound.is_none() && !self.dirs.is_empty() {
            let dirs = self.dirs.clone();
            self.bind(&dirs, self.binding_source).await;
        }
        let Some(bound) = &self.bound else {
            return Ok(tool_error(UNBOUND));
        };
        let project = bound.project.clone();
        let has_worktree = bound.worktree.is_some();
        if let Some(worktree) = &bound.worktree {
            params["worktree"] = json!(worktree);
        }
        let credential = self
            .location
            .credential_path(Some(&project))
            .and_then(|path| load_credential(&self.location, &path));
        let result = match credential {
            Ok(credential)
                if credential.access
                    == (Access::Agent {
                        project: project.clone(),
                    }) =>
            {
                match Client::connect(&self.location, &credential).await {
                    Ok(mut client) => client.request(method, params).await,
                    Err(e) => Err(e),
                }
            }
            Ok(_) => Err(Error::Unauthorized),
            Err(e) => Err(e),
        };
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

    /// Binds to the project of `dirs`; a change of project or worktree is logged.
    pub(super) async fn bind(&mut self, dirs: &[PathBuf], source: BindingSource) {
        self.dirs = dirs.to_vec();
        let next = resolve(&self.location, dirs).await;
        let before = self
            .bound
            .as_ref()
            .map(|b| (b.project.clone(), b.worktree.clone(), self.binding_source));
        let after = next
            .as_ref()
            .map(|b| (b.project.clone(), b.worktree.clone(), source));
        self.bound = next;
        self.binding_source = source;
        if before != after {
            self.session = None;
            match &self.bound {
                Some(_) => {
                    diagnose("serving the project of this session's folder");
                    // Before `initialize` the client is unknown: "started" is
                    // recorded once it has named itself, or at the first
                    // tool call of a client that never initializes.
                    self.started = false;
                    if self.initialized {
                        self.record_started().await;
                    }
                }
                None => diagnose("this folder is not a registered project; serving nothing"),
            }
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
        self.started = true;
        let mut params = json!({"binding_source": self.binding_source});
        if let Some(client) = &self.client {
            params["client"] = json!(client);
        }
        if let Some(worktree) = &bound.worktree {
            params["worktree"] = json!(worktree);
        }
        if let Ok(mut c) = Client::connect(&self.location, &bound.credential).await {
            let _ = c.request("daemon.health", params).await;
        }
    }

    /// Discovery metadata is not a tool grant; daemon-side tool calls remain authoritative.
    async fn may_propose(&self) -> bool {
        let Some(bound) = &self.bound else {
            return true;
        };
        let Ok(mut client) = Client::connect(&self.location, &bound.credential).await else {
            return true;
        };
        client
            .request("project.capabilities", json!({}))
            .await
            .ok()
            .and_then(|reply| reply["propose"].as_bool())
            .unwrap_or(true)
    }

    pub(super) async fn handle(&mut self, message: Value) -> Option<Value> {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        if !message.is_object() || message.get("jsonrpc") != Some(&json!("2.0")) {
            return Some(error(id, -32600, "Invalid JSON-RPC request"));
        }
        // The client's answer to our roots/list: its workspace folders.
        if id == json!(ROOTS_REQUEST) && message.get("method").is_none() {
            if let Some(result) = message.get("result") {
                let dirs = root_dirs(result);
                if !dirs.is_empty() {
                    self.bind(&dirs, BindingSource::Roots).await;
                }
            }
            return None;
        }
        if message.get("id").is_none() {
            let method = message.get("method").and_then(Value::as_str);
            if method == Some("notifications/initialized") {
                self.ready = self.initialized;
            }
            // Ask for the workspace folders once ready, and again when they change.
            if self.roots
                && matches!(
                    method,
                    Some("notifications/initialized" | "notifications/roots/list_changed")
                )
            {
                return Some(json!({"jsonrpc":"2.0","id":ROOTS_REQUEST,"method":"roots/list"}));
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
        let stateless = params
            .get("_meta")
            .and_then(|v| v.get("io.modelcontextprotocol/protocolVersion"))
            == Some(&json!(STATELESS));
        let method = message.get("method").and_then(Value::as_str);
        if method == Some("tools/call") && (stateless || self.ready) {
            // A client that never initializes starts with its first call.
            self.record_started().await;
        }
        let mut result = match method {
            Some("initialize") => {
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
                self.roots = params
                    .pointer("/capabilities/roots")
                    .is_some_and(Value::is_object);
                json!({"protocolVersion":LEGACY,"serverInfo":info(),"capabilities":{"tools":{},"prompts":{}},"instructions":INSTRUCTIONS})
            }
            Some("ping") => json!({}),
            _ if !(stateless || self.ready) => {
                diagnose("request before MCP initialization");
                return Some(error(id, -32000, "MCP initialization required"));
            }
            Some("tools/list") => {
                let may_propose = self.may_propose().await;
                json!({"tools":tools_for(may_propose)})
            }
            Some("prompts/list") => json!({"prompts":prompts()}),
            Some("prompts/get") => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(error(id, -32602, "prompt name required"));
                };
                if let Some(args) = params.get("arguments")
                    && !args.as_object().is_some_and(|o| o.is_empty())
                {
                    return Some(error(id, -32602, "unexpected prompt arguments"));
                }
                match prompt_get(name) {
                    Some(prompt) => prompt,
                    None => {
                        return Some(error(id, -32602, &format!("Unknown prompt: {name}")));
                    }
                }
            }
            Some("tools/call") => match self
                .tool(
                    params.get("name").unwrap_or(&Value::Null),
                    params.get("arguments").unwrap_or(&json!({})),
                )
                .await
            {
                Ok(v) => v,
                Err(mut v) => {
                    if v["error"]["code"] != json!(-32700) {
                        v["id"] = id;
                    }
                    return Some(v);
                }
            },
            _ => return Some(error(id, -32601, "Method not found")),
        };
        if stateless {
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
