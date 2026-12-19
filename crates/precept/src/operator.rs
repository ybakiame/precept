use clap::{Args, Subcommand};
use precept_ipc::{Error, Location, Result, operator::*};
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Args)]
pub struct Authority {
    #[arg(long)]
    pub profile_id: String,
    #[arg(long)]
    pub generation: String,
    #[arg(long)]
    pub owner_epoch: i64,
    /// Preserve this ID and all inputs for an explicit same-epoch retry.
    #[arg(long)]
    pub operation_id: String,
}
#[derive(Args)]
pub struct ScopeArgs {
    #[arg(long, value_parser=["global","project"])]
    pub scope: String,
    #[arg(long)]
    pub project: Option<String>,
}
impl ScopeArgs {
    fn scope(&self) -> Result<Scope> {
        match (self.scope.as_str(), &self.project) {
            ("global", None) => Ok(Scope::Global),
            ("project", Some(name)) if precept_ipc::valid_project(name) => {
                Ok(Scope::Project { name: name.clone() })
            }
            _ => Err(Error::InvalidRequest),
        }
    }
}
#[derive(Subcommand)]
pub enum Profile {
    /// The daemon's Profile: its file, binding, or why none is served.
    Info,
    /// Write every preference of the selected Profile to a new private file
    /// (versioned JSON; never overwrites).
    Export {
        #[arg(long)]
        out: PathBuf,
        /// Also carry the served projects' memory (cautions, lessons,
        /// attempts).
        #[arg(long)]
        with_memory: bool,
        /// With --with-memory, carry this machine's environment notes too.
        #[arg(long, requires = "with_memory")]
        with_environment: bool,
    },
    /// Import confirmed and pending preferences of an export into the
    /// selected Profile. Confirmed rules arrive confirmed in one step; pending
    /// ones arrive as suggestions; a repeat with the same prefix replays,
    /// adding nothing.
    Import {
        file: PathBuf,
        /// Print the redacted read-only plan; do not import.
        #[arg(long)]
        preflight: bool,
        /// Operation-id prefix (letters, digits, - and _); keep it to retry.
        #[arg(long, required_unless_present = "preflight")]
        operation_prefix: Option<String>,
    },
}
#[derive(Subcommand)]
pub enum Preferences {
    List {
        #[command(flatten)]
        scope: ScopeArgs,
        #[arg(long, default_value = "0")]
        after_id: i64,
    },
    Get {
        id: i64,
        #[command(flatten)]
        scope: ScopeArgs,
    },
}
#[derive(Args)]
pub struct Review {
    pub id: i64,
    #[command(flatten)]
    pub scope: ScopeArgs,
    #[command(flatten)]
    pub authority: Authority,
    #[arg(long)]
    pub expected_revision: i64,
    /// Lowercase hex digest of the exact proposal the operator inspected.
    #[arg(long)]
    pub proposal_digest: String,
    #[arg(long)]
    pub confirm: bool,
    /// A note kept with the decision (confirm, reject, deprecate; at most 500
    /// characters).
    #[arg(long)]
    pub note: Option<String>,
}
#[derive(Args)]
pub struct ReviewQueueArgs {
    #[command(flatten)]
    pub scope: ScopeArgs,
    #[arg(long, default_value = "0")]
    pub after_id: i64,
}
#[derive(Args)]
pub struct ReviewInspectArgs {
    pub id: i64,
    #[command(flatten)]
    pub scope: ScopeArgs,
    #[arg(long)]
    pub revision: i64,
}
#[derive(Args)]
pub struct Suggest {
    #[command(flatten)]
    pub scope: ScopeArgs,
    #[command(flatten)]
    pub authority: Authority,
    #[arg(long)]
    pub key: String,
    #[arg(long)]
    pub value: String,
    /// One to ten tags (repeat the flag); normalized to lowercase.
    #[arg(long = "tag", required = true)]
    pub tags: Vec<String>,
    /// Who the proposal comes from: the operator, or an agent's suggestion the
    /// operator records. An asserted label; it verifies nothing by itself.
    #[arg(long, default_value = "operator", value_parser = ["operator", "agent"])]
    pub origin: String,
    #[command(flatten)]
    pub rule: RuleArgs,
}
/// A rule the operator writes, saved confirmed in one write.
#[derive(Args)]
pub struct Add {
    #[command(flatten)]
    pub scope: ScopeArgs,
    #[command(flatten)]
    pub authority: Authority,
    #[arg(long)]
    pub key: String,
    #[arg(long)]
    pub value: String,
    /// One to ten tags (repeat the flag); normalized to lowercase.
    #[arg(long = "tag", required = true)]
    pub tags: Vec<String>,
    /// A note kept with the confirm decision.
    #[arg(long)]
    pub note: Option<String>,
    #[command(flatten)]
    pub rule: RuleArgs,
}
/// Where a rule applies, its priority and its declared enforcement.
#[derive(Args)]
pub struct RuleArgs {
    /// Only for these agents (repeat); empty applies to every agent.
    #[arg(long = "agent")]
    pub agents: Vec<String>,
    /// Only for these languages (repeat).
    #[arg(long = "language")]
    pub languages: Vec<String>,
    /// Only for these repository paths (repeat; a trailing / covers a directory).
    #[arg(long = "path")]
    pub paths: Vec<String>,
    /// Only for tasks tagged with one of these (repeat).
    #[arg(long = "task-tag")]
    pub task_tags: Vec<String>,
    /// -100..100; higher wins among rules of one key and scope.
    #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
    pub priority: i64,
    #[arg(long, default_value = "advisory", value_parser = ["advisory", "verify", "hard"])]
    pub enforcement: String,
}
/// Switch a confirmed rule on or off (no new review; revision-checked).
#[derive(Args)]
pub struct Switch {
    pub id: i64,
    #[command(flatten)]
    pub scope: ScopeArgs,
    #[command(flatten)]
    pub authority: Authority,
    #[arg(long)]
    pub expected_revision: i64,
}
#[derive(Args)]
pub struct Register {
    pub name: String,
    pub root: String,
    #[command(flatten)]
    pub authority: Authority,
}
pub async fn profile(location: &Location, command: Profile) -> Result<Value> {
    let (method, params) = match command {
        Profile::Export {
            out,
            with_memory,
            with_environment,
        } => {
            use crate::transfer::MemoryChoice;
            let memory = match (with_memory, with_environment) {
                (false, _) => MemoryChoice::None,
                (true, false) => MemoryChoice::Notes,
                (true, true) => MemoryChoice::WithEnvironment,
            };
            let export = crate::transfer::collect(location, memory).await?;
            crate::transfer::write_new(&out, &export)?;
            return Ok(
                json!({"exported":export.preferences.len(),"memory":export.memory.len(),"format":crate::transfer::FORMAT,"version":crate::transfer::VERSION}),
            );
        }
        Profile::Import {
            file,
            preflight,
            operation_prefix,
        } => {
            let export = crate::transfer::read(&file)?;
            if preflight {
                return crate::transfer::preflight(location, &export).await;
            }
            let operation_prefix = operation_prefix.ok_or(Error::InvalidRequest)?;
            return crate::transfer::import(location, &export, &operation_prefix).await;
        }
        Profile::Info => ("profile.info", json!({})),
    };
    precept_ipc::operator::control(location, method, params).await
}
#[derive(Subcommand)]
pub enum Session {
    /// Show retained and summary-only Task evidence without session text.
    History { project: String },
    /// Browse reported decisions in retained closed sessions, five per page.
    Decisions {
        project: String,
        /// Match part of a goal, decision or reason, ignoring case.
        #[arg(long)]
        query: Option<String>,
        /// Include decisions recorded on other or unknown commits.
        #[arg(long)]
        all_revisions: bool,
        /// Continue with next_cursor and the same project and options.
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Close a stale open work session as abandoned, keeping its full record.
    CloseAsAbandoned {
        project: String,
        id: String,
        /// Revision shown by sessions.list when the operator chose this session.
        #[arg(long)]
        expected_rev: u64,
        /// Why the operator is closing it (kept in the session record).
        #[arg(long)]
        reason: String,
    },
}

fn stat_number(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

fn delivered_kb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1000.0)
}

fn client_usage_line(reported: u64, sessions: u64, usage: &Value) -> String {
    if reported == 0 {
        return format!("client usage: unknown (0/{sessions} sessions reported)");
    }
    format!(
        "client usage: {} input, {} cached input, {} output tokens; cost {} USD micros",
        usage["input_tokens"]
            .as_u64()
            .map_or_else(|| "unknown".to_owned(), |n| n.to_string()),
        usage["cached_input_tokens"]
            .as_u64()
            .map_or_else(|| "unknown".to_owned(), |n| n.to_string()),
        usage["output_tokens"]
            .as_u64()
            .map_or_else(|| "unknown".to_owned(), |n| n.to_string()),
        usage["cost_usd_micros"]
            .as_u64()
            .map_or_else(|| "unknown".to_owned(), |n| n.to_string()),
    )
}

fn overall_client_usage(value: &Value) -> Value {
    let mut totals = serde_json::Map::new();
    for field in [
        "input_tokens",
        "cached_input_tokens",
        "output_tokens",
        "cost_usd_micros",
    ] {
        let total = ["short_single_session", "multi_session_relay"]
            .into_iter()
            .filter_map(|key| value["workloads"][key]["client_usage_totals"][field].as_u64())
            .reduce(u64::saturating_add);
        totals.insert(field.into(), total.into());
    }
    Value::Object(totals)
}

fn render_stats(value: &Value) -> String {
    let totals = &value["totals"];
    let coverage = &value["coverage"];
    let mut out = format!(
        "Project: {}\nSince: {}\nCalls: {} ({} ok, {} errors, {} bps error rate)\nDelivered: {} KB total; received {} KB; context {} KB, sessions {} KB, memory {} KB\nRules: {} full, {} omitted\n",
        value["project"].as_str().unwrap_or("?"),
        value["since_ms"].as_u64().map_or_else(
            || "all retained records".into(),
            |ms| format!("Unix ms {ms}")
        ),
        stat_number(totals, "/calls"),
        stat_number(totals, "/ok"),
        stat_number(totals, "/errors"),
        stat_number(totals, "/error_rate_bps"),
        delivered_kb(stat_number(totals, "/response_bytes")),
        delivered_kb(stat_number(totals, "/request_bytes")),
        delivered_kb(stat_number(totals, "/context_bytes")),
        delivered_kb(stat_number(totals, "/session_bytes")),
        delivered_kb(stat_number(totals, "/memory_bytes")),
        stat_number(totals, "/rules_full"),
        stat_number(totals, "/rules_omitted"),
    );
    out.push_str(&format!(
        "Coverage: usage reported: {}/{} sessions, bytes recorded: {}/{} events\n",
        stat_number(coverage, "/sessions_with_client_usage"),
        stat_number(coverage, "/total_sessions"),
        stat_number(coverage, "/events_with_response_bytes"),
        stat_number(coverage, "/total_events"),
    ));
    out.push_str(&format!(
        "Starts with context: {} ({} KB including session data)\n",
        stat_number(value, "/starts_with_context/calls"),
        delivered_kb(stat_number(value, "/starts_with_context/response_bytes")),
    ));
    if let Some(builds) = value["by_build"].as_object() {
        for (build, totals) in builds {
            out.push_str(&format!(
                "Build {build}: {} calls, {} errors\n",
                stat_number(totals, "/calls"),
                stat_number(totals, "/errors")
            ));
        }
    }
    let diagnostics = &value["diagnostics"];
    if stat_number(diagnostics, "/contexts") > 0 {
        let kb = |field| delivered_kb(stat_number(diagnostics, field));
        out.push_str(&format!(
            "Scoped contexts: {}/{} measured, {} KB total\nContext sections (KB): preferences {}, built-ins {}, repository rules {}, memory {}, work {}\n",
            stat_number(diagnostics, "/scoped"),
            stat_number(diagnostics, "/contexts"),
            kb("/context_bytes"),
            kb("/preferences_bytes"),
            kb("/builtin_bytes"),
            kb("/repository_rules_bytes"),
            kb("/memory_bytes"),
            kb("/work_bytes"),
        ));
    }
    if let Some(phases) = diagnostics["phases"].as_object() {
        for (phase, values) in phases {
            let samples = stat_number(values, "/samples");
            if samples > 0 {
                let mean = stat_number(values, "/total_us") as f64 / samples as f64 / 1000.0;
                out.push_str(&format!(
                    "Session {phase}: mean {mean:.2} ms ({samples} samples)\n"
                ));
            }
        }
    }
    if let Some(errors) = diagnostics["work_errors"].as_object() {
        for (category, count) in errors {
            out.push_str(&format!("InvalidWorkState ({category}): {count}\n"));
        }
    }
    for method in [
        "context.get",
        "session.start",
        "session.update",
        "session.close",
    ] {
        let group = &value["by_method"][method];
        if let (Some(p50), Some(p90)) = (
            group["duration_ms_p50"].as_u64(),
            group["duration_ms_p90"].as_u64(),
        ) {
            out.push_str(&format!("{method} duration (ms): p50 {p50}, p90 {p90}\n"));
        }
    }
    out.push_str(&format!(
        "Patterns to review: {} possible duplicate context reads, {} update-before-close, {} retries after errors\n",
        stat_number(value, "/avoidable_calls/duplicate_context_reads"),
        stat_number(value, "/avoidable_calls/update_before_close"),
        stat_number(value, "/avoidable_calls/retry_after_error"),
    ));
    let patterns = &value["avoidable_calls"];
    if let Some(gap) = patterns["update_close_gap_ms_p50"].as_u64() {
        let pairs = stat_number(patterns, "/successful_update_close_pairs");
        out.push_str(&format!(
            "Update to close: median {gap} ms across {pairs} successful pairs\n"
        ));
    }
    out.push_str(&format!(
        "Work history: {} delegated sessions, {} sessions with model, {} reported switches, {}/{} decisions with reasons\n\
         Tasks with multiple models: {}, multiple client labels: {}\n\
         Usage coverage: {} sessions with input and output, {} with cost, {} inclusive reports excluded\n",
        stat_number(coverage, "/delegated_sessions"),
        stat_number(coverage, "/sessions_with_model"),
        stat_number(coverage, "/model_switches"),
        stat_number(coverage, "/decisions_with_reason"),
        stat_number(coverage, "/decisions"),
        stat_number(coverage, "/multi_model_tasks"),
        stat_number(coverage, "/multi_client_tasks"),
        stat_number(coverage, "/sessions_with_token_pair"),
        stat_number(coverage, "/sessions_with_cost"),
        stat_number(coverage, "/inclusive_reports")
    ));
    let overall_usage = overall_client_usage(value);
    out.push_str(&format!(
        "Overall {}\n\n",
        client_usage_line(
            stat_number(coverage, "/sessions_with_client_usage"),
            stat_number(coverage, "/total_sessions"),
            &overall_usage,
        )
    ));
    let history = &value["task_history"];
    if history.is_object() {
        out.push_str(&format!(
            "Tasks created in window: {} retained, {} summary-only ({} archived constraints)\nRetained constraints: {} recorded, {} acknowledged, {} supported by evidence\n",
            stat_number(history, "/retained_tasks"), stat_number(history, "/archived_tasks"),
            stat_number(history, "/archived_constraints"), stat_number(history, "/recorded_constraints"),
            stat_number(history, "/acknowledged_constraints"), stat_number(history, "/supported_constraints")
        ));
    }
    let reads = &value["memory_reads"];
    if reads.is_object() {
        out.push_str(&format!(
            "Memory results in window: {} bodies by ID, {} bodies by search, {} index entries, {} upkeep entries\n",
            stat_number(reads, "/by_id"), stat_number(reads, "/search_bodies"),
            stat_number(reads, "/index_entries"), stat_number(reads, "/upkeep_entries")
        ));
        let unknown = stat_number(reads, "/unclassified_calls");
        if unknown > 0 {
            out.push_str(&format!("Recall calls without result counts: {unknown}\n"));
        }
    }
    let reuse = &value["memory_reuse"];
    if reuse.is_object() {
        out.push_str(&format!(
            "Current notes created in window: {} ({} lessons), {} matched by search, {} reaffirmed, {} neither\n",
            stat_number(reuse, "/notes"), stat_number(reuse, "/lessons"), stat_number(reuse, "/recalled"),
            stat_number(reuse, "/reaffirmed"), stat_number(reuse, "/neither")
        ));
        if let Some(events) = reuse.get("retained").filter(|v| v.is_object()) {
            out.push_str(&format!("Retained memory events in window: {} total, {} linked to tasks, {} linked to sessions, {} reported uses, {} reaffirmations\n",
                stat_number(events,"/total"),stat_number(events,"/with_task"),stat_number(events,"/with_session"),stat_number(events,"/used"),stat_number(events,"/reaffirmed")));
        }
    } else {
        out.push_str("Memory reuse unavailable\n");
    }
    out.push_str(
        "Workload                 Tasks  Sessions  Avg rev  Claims  Constraints  Delivered KB\n",
    );
    for (key, label) in [
        ("short_single_session", "Short single-session"),
        ("multi_session_relay", "Multi-session relay"),
    ] {
        let workload = &value["workloads"][key];
        out.push_str(&format!(
            "{label:<24} {:>5}  {:>8}  {:>7}  {:>6}  {:>12}  {:>12}\n",
            stat_number(workload, "/tasks"),
            stat_number(workload, "/sessions"),
            format!(
                "{:.1}",
                stat_number(workload, "/avg_rev_tenths") as f64 / 10.0
            ),
            stat_number(workload, "/total_claims"),
            stat_number(workload, "/total_constraints"),
            delivered_kb(stat_number(workload, "/delivered_bytes")),
        ));
        out.push_str(&format!(
            "  Task calls p50/p90: {}/{}; delivered KB p50/p90: {}/{}\n",
            stat_number(workload, "/calls_p50"),
            stat_number(workload, "/calls_p90"),
            delivered_kb(stat_number(workload, "/delivered_bytes_p50")),
            delivered_kb(stat_number(workload, "/delivered_bytes_p90")),
        ));
        out.push_str(&format!(
            "  {}\n",
            client_usage_line(
                stat_number(workload, "/sessions_with_client_usage"),
                stat_number(workload, "/sessions"),
                &workload["client_usage_totals"],
            )
        ));
    }
    out.push_str("\nClient                   Calls  Errors  Delivered KB  Received KB\n");
    if let Some(clients) = value["by_client"].as_object() {
        for (client, stats) in clients {
            out.push_str(&format!(
                "{client:<24} {:>5}  {:>6}  {:>12}  {:>11}\n",
                stat_number(stats, "/calls"),
                stat_number(stats, "/errors"),
                delivered_kb(stat_number(stats, "/response_bytes")),
                delivered_kb(stat_number(stats, "/request_bytes")),
            ));
        }
    }
    out
}

pub async fn stats(
    location: &Location,
    project: &str,
    since_hours: Option<u64>,
    json: bool,
) -> Result<String> {
    let since_ms = since_hours.map(|hours| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        now.saturating_sub(hours.saturating_mul(3_600_000))
    });
    let mut params = json!({"project":project});
    if let Some(since_ms) = since_ms {
        params["since_ms"] = since_ms.into();
    }
    let value = control(location, "activity.stats", params).await?;
    if json {
        Ok(format!("{value}\n"))
    } else {
        Ok(render_stats(&value))
    }
}

pub async fn session(location: &Location, command: Session) -> Result<Value> {
    match command {
        Session::Decisions {
            project,
            query,
            all_revisions,
            cursor,
        } => {
            let mut params = json!({"project":project,"all_revisions":all_revisions});
            if let Some(q) = query {
                params["query"] = q.into();
            }
            if let Some(token) = cursor {
                params["cursor"] = token.into();
            }
            control(location, "sessions.decisions", params).await
        }
        Session::History { project } => {
            control(location, "sessions.history", json!({"project":project})).await
        }
        Session::CloseAsAbandoned {
            project,
            id,
            expected_rev,
            reason,
        } => {
            control(
                location,
                "sessions.abandon",
                json!({"project":project,"id":id,"expected_rev":expected_rev,"reason":reason}),
            )
            .await
        }
    }
}

#[derive(Subcommand)]
pub enum Settings {
    /// Show daemon-held trust settings, active counts and work-session caps.
    Show,
    /// Let agents confirm new advisory personal preferences directly (off by
    /// default; not recommended).
    AgentMaintainPersonal {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Read or configure daemon work-session caps (omitted fields keep current
    /// values; pass `--reset` to restore defaults).
    SessionCaps {
        #[arg(long)]
        sessions: Option<usize>,
        #[arg(long)]
        items: Option<usize>,
        #[arg(long)]
        claims: Option<usize>,
        #[arg(long)]
        constraints: Option<usize>,
        #[arg(long)]
        takeovers: Option<usize>,
        #[arg(long)]
        decisions: Option<usize>,
        #[arg(long)]
        inactive_decisions: Option<usize>,
        #[arg(long)]
        reset: bool,
    },
}

pub async fn settings(location: &Location, command: Settings) -> Result<Value> {
    match command {
        Settings::Show => control(location, "settings.get", json!({})).await,
        Settings::AgentMaintainPersonal { state } => {
            control(
                location,
                "settings.agent_maintain_personal",
                json!({"enabled": state == "on"}),
            )
            .await
        }
        Settings::SessionCaps {
            sessions,
            items,
            claims,
            constraints,
            takeovers,
            decisions,
            inactive_decisions,
            reset,
        } => {
            let mut body = serde_json::Map::new();
            if reset {
                body.insert("reset".into(), Value::Bool(true));
            }
            for (k, v) in [
                ("max_sessions", sessions),
                ("max_items", items),
                ("max_claims", claims),
                ("max_constraints", constraints),
                ("max_takeovers", takeovers),
                ("max_decisions", decisions),
                ("max_inactive_decisions", inactive_decisions),
            ] {
                if let Some(n) = v {
                    body.insert(k.into(), json!(n));
                }
            }
            if body.is_empty() {
                let res = control(location, "settings.get", json!({})).await?;
                return Ok(json!({ "session_caps": res["session_caps"] }));
            }
            control(location, "settings.session_caps", Value::Object(body)).await
        }
    }
}

#[derive(Subcommand)]
pub enum Builtins {
    /// Read or change the built-in rules inherited by all projects.
    Defaults {
        #[arg(long)]
        enable: Vec<String>,
        #[arg(long)]
        disable: Vec<String>,
        /// Add the recommended built-in rules to the defaults.
        #[arg(long)]
        recommended: bool,
    },
}

pub async fn builtins(location: &Location, command: Builtins) -> Result<Value> {
    let Builtins::Defaults {
        mut enable,
        disable,
        recommended,
    } = command;
    if recommended {
        add_recommended(&mut enable, &disable, &[]);
    }
    project_write(
        location,
        "builtins.defaults",
        json!({"enable": enable, "disable": disable}),
    )
    .await
}

fn add_recommended(enable: &mut Vec<String>, disable: &[String], inherit: &[String]) {
    for id in precept_core::builtins::recommended_ids() {
        if !disable
            .iter()
            .chain(inherit)
            .chain(enable.iter())
            .any(|other| other == id)
        {
            enable.push(id.to_owned());
        }
    }
}

/// The daemon's project set. `check` is a read; `add` and `remove` need a
/// selected Profile.
#[derive(Subcommand)]
pub enum Project {
    /// Whether a directory may become a project, and its suggested name.
    Check { root: PathBuf },
    /// Add a project (a Git repository root inside your home).
    Add { name: String, root: PathBuf },
    /// Record a listed project in the selected Profile at its current folder:
    /// one listed as unregistered (e.g. after creating a new Profile) or as
    /// moved (this Profile still has the folder it had before a relocate).
    Register { name: String },
    /// Remove a project from the set; its Profile records are kept.
    Remove { name: String },
    /// Let external agents (MCP) read this project's context again.
    Share { name: String },
    /// Stop external agents (MCP) from reading this project's context.
    Unshare { name: String },
    /// Whether this project's agents may suggest rules (`suggest_rule`); each
    /// suggestion still waits for your review. Off by default.
    Suggestions {
        name: String,
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Let this project's agents confirm new advisory conventions directly
    /// (add-only; off by default; not recommended).
    AgentMaintain {
        name: String,
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// How an MCP client starts precept-mcp for this project (paths, no token).
    Mcp { name: String },
    /// List built-in rules or set overrides for a project.
    Builtins {
        name: String,
        #[arg(long = "enable")]
        enable: Vec<String>,
        #[arg(long = "disable")]
        disable: Vec<String>,
        /// Clear a project override so the rule follows the default.
        #[arg(long)]
        inherit: Vec<String>,
        /// Explicitly enable the recommended rules for this project.
        #[arg(long)]
        recommended: bool,
    },
    /// The project's AGENTS.md pointer: its status and the exact block, or with
    /// --add / --remove a write guarded by the digest the status reported.
    Pointer {
        name: String,
        #[arg(long, conflicts_with = "remove")]
        add: bool,
        #[arg(long)]
        remove: bool,
        /// `sha256` from the status (omit when the file does not exist).
        #[arg(long)]
        expected_sha256: Option<String>,
    },
    /// Precept's lines in this clone's `.git/info/exclude` that keep Qoder's
    /// project MCP file (it names this machine's paths) out of commits: the
    /// status, how Git treats the file and the exact lines, or with --add /
    /// --remove a write guarded by the digest the status reported.
    GitExclude {
        name: String,
        #[arg(long, conflicts_with = "remove")]
        add: bool,
        #[arg(long)]
        remove: bool,
        /// `sha256` from the status (omit when the file does not exist).
        #[arg(long)]
        expected_sha256: Option<String>,
    },
}
pub async fn project(location: &Location, command: Project) -> Result<Value> {
    match command {
        Project::Check { root } => {
            precept_ipc::operator::control(location, "project.check", json!({"root":root})).await
        }
        Project::Add { name, root } => {
            precept_ipc::operator::project_write(
                location,
                "project.add",
                json!({"name":name,"root":root}),
            )
            .await
        }
        Project::Register { name } => {
            precept_ipc::operator::project_write(location, "project.register", json!({"name":name}))
                .await
        }
        Project::Remove { name } => {
            precept_ipc::operator::project_write(location, "project.remove", json!({"name":name}))
                .await
        }
        Project::Share { name } => {
            precept_ipc::operator::control(
                location,
                "project.agents",
                json!({"name":name,"enabled":true}),
            )
            .await
        }
        Project::Suggestions { name, state } => {
            precept_ipc::operator::control(
                location,
                "project.propose",
                json!({"name":name,"enabled":state == "on"}),
            )
            .await
        }
        Project::AgentMaintain { name, state } => {
            precept_ipc::operator::control(
                location,
                "project.agent_maintain",
                json!({"name":name,"enabled":state == "on"}),
            )
            .await
        }
        Project::Unshare { name } => {
            precept_ipc::operator::control(
                location,
                "project.agents",
                json!({"name":name,"enabled":false}),
            )
            .await
        }
        Project::Pointer {
            name,
            add,
            remove,
            expected_sha256,
        } => {
            if !add && !remove {
                return precept_ipc::operator::control(
                    location,
                    "integration.pointer",
                    json!({"project":name}),
                )
                .await;
            }
            precept_ipc::operator::control(
                location,
                "integration.pointer.apply",
                json!({"project":name,"enabled":add,"expected_sha256":expected_sha256}),
            )
            .await
        }
        Project::GitExclude {
            name,
            add,
            remove,
            expected_sha256,
        } => {
            if !add && !remove {
                return precept_ipc::operator::control(
                    location,
                    "integration.exclude",
                    json!({"project":name}),
                )
                .await;
            }
            precept_ipc::operator::control(
                location,
                "integration.exclude.apply",
                json!({"project":name,"enabled":add,"expected_sha256":expected_sha256}),
            )
            .await
        }
        Project::Mcp { name } => {
            precept_ipc::operator::control(location, "project.mcp", json!({"name":name})).await
        }
        Project::Builtins {
            name,
            mut enable,
            disable,
            inherit,
            recommended,
        } => {
            if enable.is_empty() && disable.is_empty() && inherit.is_empty() && !recommended {
                let list = control(location, "project.list", json!({})).await?;
                let entry = list
                    .as_array()
                    .and_then(|arr| arr.iter().find(|p| p["name"].as_str() == Some(&name)))
                    .ok_or(Error::NotFound)?;
                let active: std::collections::BTreeSet<&str> = entry["builtins"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect();
                let entries: Vec<Value> = precept_core::builtins::ALL
                    .iter()
                    .map(|b| {
                        json!({
                            "id": b.id,
                            "key": b.key,
                            "title": b.title,
                            "category": b.category.as_str(),
                            "enforcement": b.enforcement,
                            "recommended": b.recommended,
                            "guards": b.guards.len(),
                            "enabled": active.contains(b.id),
                        })
                    })
                    .collect();
                return Ok(json!({
                    "name": name, "builtins": entries, "overrides": entry["overrides"],
                    "defaults": entry["defaults"],
                }));
            }
            if recommended {
                add_recommended(&mut enable, &disable, &inherit);
            }
            project_write(
                location,
                "project.builtins",
                json!({"name": name, "enable": enable, "disable": disable, "inherit": inherit}),
            )
            .await
        }
    }
}
pub async fn preferences(location: &Location, command: Preferences) -> Result<Value> {
    let (method, params) = match command {
        Preferences::List { scope, after_id } => (
            "profile.preferences.list",
            json!({"scope":scope.scope()?,"after_id":after_id}),
        ),
        Preferences::Get { id, scope } => (
            "profile.preferences.get",
            json!({"scope":scope.scope()?,"id":id}),
        ),
    };
    precept_ipc::operator::control(location, method, params).await
}
pub async fn review_queue(location: &Location, p: ReviewQueueArgs) -> Result<Value> {
    let params = json!({"scope":p.scope.scope()?,"after_id":p.after_id});
    precept_ipc::operator::control(location, "profile.review.queue", params).await
}
pub async fn review_inspect(location: &Location, p: ReviewInspectArgs) -> Result<Value> {
    let params = json!({"scope":p.scope.scope()?,"id":p.id,"revision":p.revision});
    precept_ipc::operator::control(location, "profile.review.inspect", params).await
}
async fn submit(location: &Location, a: Authority, command: Command) -> Result<Value> {
    precept_ipc::operator::mutate(
        location,
        &Mutation {
            version: 2,
            binding: Binding {
                profile_id: a.profile_id,
                generation: a.generation,
                owner_epoch: a.owner_epoch,
            },
            operation_id: a.operation_id,
            command,
        },
    )
    .await
}
pub async fn register(location: &Location, p: Register) -> Result<Value> {
    submit(
        location,
        p.authority,
        Command::RegisterProject {
            name: p.name,
            root: p.root,
            expected: Expected::Absent,
        },
    )
    .await
}
impl RuleArgs {
    fn options(self) -> Result<RuleOptions> {
        let rule = RuleOptions {
            applies_to: AppliesTo {
                agents: self.agents,
                languages: self.languages,
                paths: self.paths,
                task_tags: self.task_tags,
            }
            .canonical()
            .ok_or(Error::InvalidRequest)?,
            priority: self.priority,
            enforcement: Enforcement::parse(&self.enforcement).ok_or(Error::InvalidRequest)?,
        };
        if !rule.valid() {
            return Err(Error::InvalidRequest);
        }
        Ok(rule)
    }
}
pub async fn add(location: &Location, p: Add) -> Result<Value> {
    let scope = p.scope.scope()?;
    let tags = precept_ipc::operator::canonical_tags(&p.tags).ok_or(Error::InvalidRequest)?;
    let note = canonical_note(p.note.as_deref()).ok_or(Error::InvalidRequest)?;
    let rule = p.rule.options()?;
    submit(
        location,
        p.authority,
        Command::AuthorPreference {
            scope,
            key: p.key,
            value: p.value,
            tags,
            rule,
            channel: Channel::Cli,
            note,
        },
    )
    .await
}
pub async fn suggest(location: &Location, p: Suggest) -> Result<Value> {
    let scope = p.scope.scope()?;
    let origin = Origin::parse(&p.origin).ok_or(Error::InvalidRequest)?;
    let tags = precept_ipc::operator::canonical_tags(&p.tags).ok_or(Error::InvalidRequest)?;
    let rule = p.rule.options()?;
    submit(
        location,
        p.authority,
        Command::SuggestPreference {
            rule,
            scope,
            key: p.key,
            value: p.value,
            tags,
            origin,
            expected: Expected::Absent,
        },
    )
    .await
}
pub async fn switch(location: &Location, p: Switch, enabled: bool) -> Result<Value> {
    if p.id <= 0 || p.expected_revision <= 0 {
        return Err(Error::InvalidRequest);
    }
    let command = Command::SetPreferenceEnabled {
        id: p.id,
        scope: p.scope.scope()?,
        enabled,
        channel: Channel::Cli,
        expected: Expected::Revision(p.expected_revision),
    };
    submit(location, p.authority, command).await
}
pub async fn review(location: &Location, p: Review, action: &str) -> Result<Value> {
    if !p.confirm || p.id <= 0 || p.expected_revision <= 0 {
        return Err(Error::InvalidRequest);
    }
    let scope = p.scope.scope()?;
    let expected = Expected::Revision(p.expected_revision);
    let id = p.id;
    let proposal_digest = p.proposal_digest;
    let channel = Channel::Cli;
    let note = canonical_note(p.note.as_deref()).ok_or(Error::InvalidRequest)?;
    let command = match action {
        "confirm" => Command::ConfirmPreference {
            id,
            scope,
            proposal_digest,
            channel,
            expected,
            note: note.clone(),
        },
        "reject" => Command::RejectPreference {
            id,
            scope,
            proposal_digest,
            channel,
            expected,
            note: note.clone(),
        },
        "deprecate" => Command::DeprecatePreference {
            id,
            scope,
            proposal_digest,
            channel,
            expected,
            note: note.clone(),
        },
        "delete" if note.is_some() => return Err(Error::InvalidRequest),
        "delete" => Command::DeletePreference {
            id,
            scope,
            proposal_digest,
            channel,
            expected,
        },
        _ => return Err(Error::InvalidRequest),
    };
    submit(location, p.authority, command).await
}

#[cfg(test)]
mod stats_tests {
    use super::*;

    #[test]
    fn human_stats_summarize_workloads_clients_and_rule_delivery() {
        let output = render_stats(&json!({
            "project":"alpha","since_ms":null,
            "totals":{"calls":3,"ok":2,"errors":1,"error_rate_bps":3333,
                "response_bytes":2500,"request_bytes":700,"context_bytes":1000,
                "session_bytes":1200,"memory_bytes":300,"rules_full":4,"rules_omitted":2},
            "coverage":{"total_sessions":3,"sessions_with_client_usage":0,
                "total_events":3,"events_with_response_bytes":2},
            "diagnostics":{"scoped":1,"contexts":2,"phases":{"save":{"samples":2,"total_us":3000}},"work_errors":{"items":1}},
        "starts_with_context":{"calls":1,"response_bytes":1200},
        "by_method":{"session.start":{"duration_ms_p50":4,"duration_ms_p90":7}},
        "avoidable_calls":{"update_close_gap_ms_p50":123,"successful_update_close_pairs":2,"duplicate_context_reads":2,"update_before_close":1,
                "retry_after_error":1},
            "task_history":{"retained_tasks":2,"archived_tasks":4,"archived_constraints":9},
            "memory_reuse":{"notes":5,"lessons":2,"recalled":3,"reaffirmed":1,"neither":2},
            "memory_reads":{"by_id":4,"search_bodies":6,"index_entries":2,"upkeep_entries":1,"unclassified_calls":3},
            "workloads":{
                "short_single_session":{"tasks":1,"sessions":1,"sessions_with_client_usage":0,
                    "avg_rev_tenths":20,"total_claims":1,"total_constraints":2,
                    "calls_p50":2,"calls_p90":2,"delivered_bytes":1000,
                    "delivered_bytes_p50":1000,"delivered_bytes_p90":1000},
                "multi_session_relay":{"tasks":1,"sessions":2,"sessions_with_client_usage":0,
                    "avg_rev_tenths":25,"total_claims":3,"total_constraints":4,
                    "calls_p50":4,"calls_p90":4,"delivered_bytes":1500,
                    "delivered_bytes_p50":1500,"delivered_bytes_p90":1500}
            },
            "by_client":{"client-a":{"calls":3,"errors":1,"response_bytes":2500,"request_bytes":700}}
        }));
        assert!(output.contains("Calls: 3 (2 ok, 1 errors, 3333 bps error rate)"));
        assert!(output.contains("Rules: 4 full, 2 omitted"));
        assert!(output.contains("2 retained, 4 summary-only (9 archived constraints)"));
        assert!(output.contains("5 (2 lessons), 3 matched by search, 1 reaffirmed, 2 neither"));
        assert!(
            output
                .contains("4 bodies by ID, 6 bodies by search, 2 index entries, 1 upkeep entries")
        );
        assert!(output.contains("Recall calls without result counts: 3"));
        assert!(output.contains("Short single-session"));
        assert!(output.contains("Multi-session relay"));
        assert!(output.contains("client-a"));
        assert!(output.contains("2.5"));
        assert!(
            output.contains("Coverage: usage reported: 0/3 sessions, bytes recorded: 2/3 events")
        );
        assert!(output.contains("median 123 ms across 2 successful pairs"));
        assert!(output.contains("Scoped contexts: 1/2"));
        assert!(output.contains("mean 1.50 ms"));
        assert!(output.contains("InvalidWorkState (items): 1"));
        assert!(output.contains("Starts with context: 1"));
        assert!(output.contains("session.start duration (ms): p50 4, p90 7"));
        assert!(output.contains("2 possible duplicate context reads"));
        assert_eq!(output.matches("client usage: unknown (0/").count(), 3);
        assert!(output.contains("client usage: unknown (0/3 sessions reported)"));
        assert!(!output.contains("client usage: 0 input"));
    }
}
