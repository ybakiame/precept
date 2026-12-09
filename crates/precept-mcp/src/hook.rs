//! `precept-hook`: the command an agent harness runs at session start (and
//! when it resumes after compacting its conversation), and, with
//! `--event pre-tool`, before a tool call. At session start it prints a short
//! briefing of the project's effective context; before a tool call it asks
//! the daemon's gate whether the call breaks a committed hard rule and, if
//! so, denies it in the harness's own output shape. Fail-open: any problem
//! prints nothing the harness would act on, exits 0 and leaves one sanitized
//! line on stderr. Hooks are cooperative compliance, not a sandbox.
use clap::{Parser, ValueEnum};
use precept_core::{
    agents::{self, Agent, HookOutput},
    briefing::{Moment, render},
};
use precept_ipc::{Access, Client, Location, load_credential};
use serde_json::{Value, json};
use std::io::Read;

mod checkout;
mod hook_prompt;

/// The agent named by `--vendor`: any harness in the catalog.
fn vendor(name: &str) -> Result<&'static Agent, String> {
    agents::agent(name).ok_or_else(|| {
        let names: Vec<&str> = agents::AGENTS.iter().map(|a| a.name).collect();
        format!("expected one of {}", names.join(", "))
    })
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Event {
    SessionStart,
    PreTool,
    /// After the agent read a file: warn when committed rules' claims about
    /// it fail (the document may be stale).
    PostRead,
    /// Before the conversation is compacted: remind the agent to keep its
    /// work session current so the work survives compaction.
    PreCompact,
    Prompt,
    /// When the agent tries to stop: give it one chance to update or close its
    /// open work session before allowing the stop.
    SessionEnd,
}

#[derive(Parser)]
struct Args {
    #[command(flatten)]
    location: Location,
    #[arg(long)]
    project: String,
    #[arg(long)]
    capability_file: std::path::PathBuf,
    /// The harness, by its catalog name (`claude`, `codex`, `kimi`, ...); its
    /// own output shape and events follow.
    #[arg(long, value_parser = vendor)]
    vendor: &'static Agent,
    /// The project's root. A user-level hook runs in every session; outside
    /// this root it prints nothing at all.
    #[arg(long)]
    root: Option<std::path::PathBuf>,
    /// Which hook this run answers.
    #[arg(long, value_enum, default_value = "session-start")]
    event: Event,
    /// The harness's name in Precept's activity log, for a harness that reads
    /// Claude Code's hook shape (default: the vendor's own name).
    #[arg(long)]
    client: Option<String>,
}
impl Args {
    /// What the activity log records as the caller.
    fn label(&self) -> String {
        match &self.client {
            Some(c) => format!("{} hook", c.chars().take(48).collect::<String>()),
            None => format!("{} hook", self.vendor.activity),
        }
    }
}

/// What the gate is asked about: a shell command, or written paths as the
/// harness named them (absolute, or relative to `cwd`).
#[derive(Debug, PartialEq, Eq)]
enum Call {
    Shell(String),
    Write(Vec<String>),
}

/// The tool call in a PreToolUse input (`tool_name` / `tool_input`, or
/// Antigravity's `toolCall.name` / `toolCall.args`). Tools the gate does not
/// judge are `None`.
fn tool_call(vendor: &Agent, stdin: &[u8]) -> Option<Call> {
    let v: Value = serde_json::from_slice(stdin).ok()?;
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    if let Some(call) = v.get("toolCall") {
        let args = call.get("args")?;
        return match call.get("name")?.as_str()? {
            "run_command" => s(args, "CommandLine").map(Call::Shell),
            "write_file" | "edit_file" => s(args, "Path").map(|p| Call::Write(vec![p])),
            "write_to_file" | "replace_file_content" | "multi_replace_file_content" => {
                s(args, "TargetFile")
                    .or_else(|| s(args, "Path"))
                    .map(|p| Call::Write(vec![p]))
            }
            _ => None,
        };
    }
    let input = v.get("tool_input")?;
    match v.get("tool_name")?.as_str()? {
        "Write" | "Edit" if vendor.name == "kimi" => s(input, "path").map(|p| Call::Write(vec![p])),
        "Bash" | "shell" | "exec_command" => s(input, "command").map(Call::Shell),
        "Write" | "Edit" | "MultiEdit" => s(input, "file_path").map(|p| Call::Write(vec![p])),
        "NotebookEdit" => s(input, "notebook_path").map(|p| Call::Write(vec![p])),
        // Codex's file edits: the patch names its files.
        "apply_patch" => {
            let patch = s(input, "command")?;
            let paths: Vec<String> = patch
                .lines()
                .filter_map(|l| {
                    [
                        "*** Add File: ",
                        "*** Update File: ",
                        "*** Delete File: ",
                        "*** Move to: ",
                    ]
                    .iter()
                    .find_map(|p| l.strip_prefix(p))
                })
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect();
            (!paths.is_empty()).then_some(Call::Write(paths))
        }
        _ => None,
    }
}

/// The file a read tool call read (Claude Code's `Read`), as named.
fn read_path(stdin: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(stdin).ok()?;
    if v.get("tool_name")?.as_str()? != "Read" {
        return None;
    }
    v.get("tool_input")?
        .get("file_path")?
        .as_str()
        .map(str::to_owned)
}

/// The warning shown to the agent after it read a file whose claims fail.
fn stale_warning(path: &str, stale: &[Value]) -> Option<String> {
    if stale.is_empty() {
        return None;
    }
    let mut out = format!(
        "Precept: committed rules make claims about `{path}` that do not hold in the repository now, so this file may be out of date. Check it against the code before relying on it:\n"
    );
    for s in stale.iter().take(5) {
        let f = &s["failure"];
        let what = match f["kind"].as_str() {
            Some("exists") => "the file is missing".to_owned(),
            Some("contains") => format!(
                "expected to contain \"{}\"",
                f["expected"].as_str().unwrap_or("")
            ),
            Some("absent") => format!(
                "expected not to contain \"{}\"",
                f["expected"].as_str().unwrap_or("")
            ),
            Some("equals") => format!(
                "`{}` expected {} but is {}",
                f["path"].as_str().unwrap_or("?"),
                f["expected"].as_str().unwrap_or("?"),
                f["found"].as_str().unwrap_or("absent")
            ),
            _ => "a check fails".to_owned(),
        };
        out.push_str(&format!(
            "- rule `{}` ({}): {what}\n",
            s["key"].as_str().unwrap_or("?"),
            s["file"].as_str().unwrap_or("?")
        ));
    }
    Some(out)
}

/// Daemon-verified checkout for a hook run.
struct HookCheckout {
    client: Client,
    /// Canonical root of the checkout (main root or linked worktree root),
    /// used to make written/read paths repository-relative.
    root: Option<std::path::PathBuf>,
    /// Canonical linked worktree root to attach as `worktree` on subsequent
    /// daemon requests (`None` for the main checkout).
    worktree: Option<std::path::PathBuf>,
}

/// Connects to the daemon and asks `project.worktree` whether any session
/// directory lies in this project's main checkout or a verified linked
/// worktree. Returns `Ok(None)` when outside the project (print nothing).
async fn resolve_checkout(args: &Args, stdin: &[u8]) -> precept_ipc::Result<Option<HookCheckout>> {
    let mut client = connect(args).await?;
    let Some(_) = &args.root else {
        return Ok(Some(HookCheckout {
            client,
            root: None,
            worktree: None,
        }));
    };
    let dirs = session_dirs(stdin);
    for dir in dirs {
        if !dir.is_absolute() {
            continue;
        }
        if let Some(checkout) = checkout::resolve(&mut client, &dir).await? {
            let worktree = checkout.linked.then(|| checkout.root.clone());
            return Ok(Some(HookCheckout {
                client,
                root: Some(checkout.root),
                worktree,
            }));
        }
    }
    Ok(None)
}

/// Asks which committed claims about the file in `stdin` fail.
async fn read_check(
    args: &Args,
    stdin: &[u8],
    checkout: &mut HookCheckout,
) -> precept_ipc::Result<Option<String>> {
    let Some(path) = read_path(stdin) else {
        return Ok(None);
    };
    let Some(root) = checkout
        .root
        .as_ref()
        .or(args.root.as_ref())
        .and_then(|r| r.canonicalize().ok())
    else {
        return Ok(None);
    };
    let cwd = session_dirs(stdin)
        .into_iter()
        .next()
        .and_then(|d| d.canonicalize().ok())
        .unwrap_or_else(|| root.clone());
    let Some(relative) = repo_relative(&root, &cwd, &path) else {
        return Ok(None);
    };
    let mut params = json!({"paths":[relative],"client":args.label()});
    if let Some(wt) = &checkout.worktree {
        params["worktree"] = json!(wt);
    }
    let answer = checkout.client.request("doc.check", params).await?;
    let stale = answer["stale"].as_array().cloned().unwrap_or_default();
    Ok(stale_warning(&relative, &stale))
}

/// The post-read warning in `vendor`'s shape (`None`: say nothing).
fn read_output(vendor: &Agent, warning: &str) -> Option<Value> {
    if vendor.full_events {
        Some(json!({
            "hookSpecificOutput": {"hookEventName": "PostToolUse", "additionalContext": warning}
        }))
    } else {
        None
    }
}

/// The reminder shown before compaction: keep the work state in the
/// project's sessions (the agent's own records), naming the open session
/// when there is one.
async fn compact_note(
    args: &Args,
    stdin: &[u8],
    checkout: &mut HookCheckout,
) -> precept_ipc::Result<String> {
    let context = checkout
        .client
        .request(
            "context.get",
            context_params(args, stdin, checkout.worktree.as_deref()),
        )
        .await?;
    // This conversation's own session when the harness named it; otherwise
    // the newest open one.
    let mine = context
        .pointer("/work_hint/conversation_session/id")
        .cloned();
    let open = context["work_sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| match &mine {
            Some(id) => &s["id"] == id,
            None => s["status"] == "open",
        });
    Ok(match open {
        Some(s) => format!(
            "Precept: this conversation is about to be compacted. Keep your work state in the project's sessions so it survives: read session `{}` with get_work_session, then bring it current with update_work_state (single-item operations, expected_rev={}); otherwise record your own with start_session (goal, items). After compaction, call get_effective_context again.",
            s["id"].as_str().unwrap_or("?"),
            s["rev"].as_u64().unwrap_or(0)
        ),
        None => "Precept: this conversation is about to be compacted. If you are mid-task, record it with start_session (goal, structured items) so the work survives compaction and moves between agents. After compaction, call get_effective_context again.".to_owned(),
    })
}

/// The pre-compaction reminder in `vendor`'s shape (`None`: say nothing).
fn compact_output(vendor: &Agent, note: &str) -> Option<Value> {
    if vendor.full_events {
        Some(json!({
            "hookSpecificOutput": {"hookEventName": "PreCompact", "additionalContext": note}
        }))
    } else {
        None
    }
}

#[derive(Debug, PartialEq)]
enum Effect {
    Json(Value),
    AgentMessage(String),
}

fn stop_hook_active(stdin: &[u8]) -> bool {
    serde_json::from_slice::<Value>(stdin)
        .ok()
        .and_then(|v| v.get("stop_hook_active").and_then(Value::as_bool))
        .unwrap_or(false)
}

/// A session updated within this long is current: keeping it open across
/// turns is the intended workflow, so it earns no reminder.
const SESSION_END_STALE_MS: u64 = 30 * 60 * 1000;

/// Reads, never writes: this conversation's own open session, when it has not
/// been updated for [`SESSION_END_STALE_MS`], earns one stop continuation with
/// a reminder to bring it current or close it. Continuations are not repeated;
/// another agent's session is never named.
async fn session_end(
    args: &Args,
    stdin: &[u8],
    checkout: &mut HookCheckout,
) -> precept_ipc::Result<Option<Effect>> {
    if stop_hook_active(stdin) {
        return Ok(None);
    }
    let context = checkout
        .client
        .request(
            "context.get",
            context_params(args, stdin, checkout.worktree.as_deref()),
        )
        .await?;
    let Some(mine) = context
        .pointer("/work_hint/conversation_session/id")
        .cloned()
    else {
        return Ok(None);
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let open = context["work_sessions"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|s| s["id"] == mine && s["status"] == "open")
        .filter(|s| stale(s["updated_ms"].as_u64(), now));
    let Some(session) = open else {
        return Ok(None);
    };
    let note = format!(
        "Precept: this turn is ending with an open work session. Read session `{}` with get_work_session, then update it with update_work_state (single-item operations, expected_rev={}), or close it with close_session (done or handover).",
        session["id"].as_str().unwrap_or("?"),
        session["rev"].as_u64().unwrap_or(0)
    );
    Ok(session_end_output(args.vendor, note))
}

/// True when a session's last update is older than the reminder threshold;
/// an unknown update time is treated as current.
fn stale(updated_ms: Option<u64>, now: u64) -> bool {
    updated_ms.is_some_and(|at| now.saturating_sub(at) >= SESSION_END_STALE_MS)
}

fn session_end_output(vendor: &Agent, note: String) -> Option<Effect> {
    match vendor.name {
        "claude" | "codex" => Some(Effect::Json(json!({"decision":"block","reason":note}))),
        "antigravity" => Some(Effect::Json(json!({"decision":"continue","reason":note}))),
        "kimi" | "qoder" | "qoder_cn" | "codebuddy" => Some(Effect::AgentMessage(note)),
        _ => None,
    }
}

/// `path` relative to `root` (lexically: `.` and `..` resolved), or `None`
/// when it is outside. A relative path is taken from `cwd`. A path that is
/// lexically outside but names an existing file is compared again by its
/// canonical form: another spelling of a path inside (a Windows short name or
/// different case, a link to the checkout) is still inside. This only ever
/// adds paths, so the gate never stops guarding one it guarded before.
fn repo_relative(root: &std::path::Path, cwd: &std::path::Path, path: &str) -> Option<String> {
    lexical_relative(root, cwd, path).or_else(|| {
        let canonical = cwd.join(path).canonicalize().ok()?;
        // Windows canonicalize yields a \\?\ verbatim prefix, which the
        // lexical comparison drops from the root only.
        let canonical = canonical.to_str()?;
        let canonical = canonical.strip_prefix(r"\\?\").unwrap_or(canonical);
        lexical_relative(root, std::path::Path::new(""), canonical)
    })
}

fn lexical_relative(root: &std::path::Path, cwd: &std::path::Path, path: &str) -> Option<String> {
    use std::path::Component;
    // Windows canonicalize yields a \\?\ verbatim prefix; joining an absolute
    // input path drops it, so compare without it on both sides.
    let plain = |p: &std::path::Path| -> std::path::PathBuf {
        let s = p.to_string_lossy();
        match s.strip_prefix(r"\\?\") {
            Some(rest) => std::path::PathBuf::from(rest.to_owned()),
            None => p.to_path_buf(),
        }
    };
    let root = plain(root);
    let joined = plain(cwd).join(path);
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    let mut prefix = std::path::PathBuf::new();
    for c in joined.components() {
        match c {
            Component::Prefix(_) | Component::RootDir => prefix.push(c.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(p) => parts.push(p.to_owned()),
        }
    }
    let mut full = prefix;
    full.extend(&parts);
    let rest = full.strip_prefix(&root).ok()?;
    let text: Vec<&str> = rest
        .components()
        .map(|c| c.as_os_str().to_str())
        .collect::<Option<_>>()?;
    (!text.is_empty()).then(|| text.join("/"))
}

/// The gate's denial in `vendor`'s PreToolUse shape.
fn deny_output(vendor: &Agent, reason: &str) -> Value {
    if vendor.output == HookOutput::Antigravity {
        json!({"decision": "deny", "reason": reason})
    } else {
        json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason
            }
        })
    }
}

/// Asks the gate about the call in `stdin`; `Some(reason)` to deny.
async fn gate(
    args: &Args,
    stdin: &[u8],
    checkout: &mut HookCheckout,
) -> precept_ipc::Result<Option<String>> {
    let Some(call) = tool_call(args.vendor, stdin) else {
        return Ok(None);
    };
    let mut params = match call {
        Call::Shell(command) => {
            json!({"tool":"shell","command":command,"client":args.label()})
        }
        Call::Write(paths) => {
            // Only paths inside the project (or its linked worktree) are judged.
            let Some(root) = checkout
                .root
                .as_ref()
                .or(args.root.as_ref())
                .and_then(|r| r.canonicalize().ok())
            else {
                return Ok(None);
            };
            let cwd = session_dirs(stdin)
                .into_iter()
                .next()
                .and_then(|d| d.canonicalize().ok())
                .unwrap_or_else(|| root.clone());
            let paths: Vec<String> = paths
                .iter()
                .filter_map(|p| repo_relative(&root, &cwd, p))
                .take(32)
                .collect();
            if paths.is_empty() {
                return Ok(None);
            }
            json!({"tool":"write","paths":paths,"client":args.label()})
        }
    };
    if let Some(wt) = &checkout.worktree {
        params["worktree"] = json!(wt);
    }
    let answer = checkout.client.request("gate.check", params).await?;
    Ok((answer["decision"] == "deny").then(|| {
        answer["reason"]
            .as_str()
            .unwrap_or("Blocked by a repository rule.")
            .to_owned()
    }))
}

/// The session's directories from the hook input: `cwd` (a leading `~/` is
/// the home) or `workspacePaths` (Antigravity), else this process's working
/// directory.
fn session_dirs(stdin: &[u8]) -> Vec<std::path::PathBuf> {
    let input = serde_json::from_slice::<Value>(stdin).ok();
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let home = std::env::var_os(home_var).map(std::path::PathBuf::from);
    let path = |s: &str| match (s.strip_prefix("~/"), &home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => std::path::PathBuf::from(s),
    };
    let mut dirs = Vec::new();
    if let Some(cwd) = input
        .as_ref()
        .and_then(|v| v.get("cwd"))
        .and_then(Value::as_str)
    {
        dirs.push(path(cwd));
    }
    if let Some(paths) = input
        .as_ref()
        .and_then(|v| v.get("workspacePaths"))
        .and_then(Value::as_array)
    {
        for p in paths.iter().filter_map(Value::as_str) {
            let pb = path(p);
            if !dirs.contains(&pb) {
                dirs.push(pb);
            }
        }
    }
    if !dirs.is_empty() {
        return dirs;
    }
    std::env::current_dir().into_iter().collect()
}

/// Whether any of the session's directories is inside `root`. Unresolvable
/// paths are outside.
fn inside(root: &std::path::Path, stdin: &[u8]) -> bool {
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    session_dirs(stdin)
        .iter()
        .filter_map(|d| d.canonicalize().ok())
        .any(|d| d.starts_with(&root))
}

/// The harness's hook input: only `source` is read (`compact` after the
/// conversation was compacted). Anything unreadable is a plain start.
fn moment(stdin: &[u8]) -> Moment {
    let source = serde_json::from_slice::<Value>(stdin)
        .ok()
        .and_then(|v| v.get("source").and_then(Value::as_str).map(str::to_owned));
    if source.as_deref() == Some("compact") {
        Moment::Compact
    } else {
        Moment::Start
    }
}

/// The briefing in `vendor`'s SessionStart shape.
fn output(vendor: &Agent, briefing: &str) -> Value {
    if vendor.output == HookOutput::Antigravity {
        json!({
            "injectSteps": [{"systemMessage": {"systemMessage": briefing}}]
        })
    } else {
        json!({
            "hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": briefing}
        })
    }
}

async fn connect(args: &Args) -> precept_ipc::Result<Client> {
    if !precept_ipc::valid_project(&args.project) {
        return Err(precept_ipc::Error::InvalidRequest);
    }
    let credential = load_credential(&args.location, &args.capability_file)?;
    if credential.access
        != (Access::Agent {
            project: args.project.clone(),
        })
    {
        return Err(precept_ipc::Error::Unauthorized);
    }
    Client::connect(&args.location, &credential).await
}

/// The harness's conversation id (`session_id` in Claude Code/Codex,
/// `conversationId` in Antigravity), when it is a short printable string.
fn conversation(stdin: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(stdin).ok()?;
    v.get("session_id")
        .or_else(|| v.get("conversationId"))?
        .as_str()
        .filter(|id| {
            !id.is_empty() && id.chars().count() <= 128 && !id.chars().any(char::is_control)
        })
        .map(str::to_owned)
}

/// What the hook asks for: the context, with this conversation and linked
/// worktree when known.
fn context_params(args: &Args, stdin: &[u8], worktree: Option<&std::path::Path>) -> Value {
    let mut params = json!({"include_documents":false,"client":args.label()});
    if let Some(id) = conversation(stdin) {
        params["conversation"] = json!(id);
    }
    if let Some(wt) = worktree {
        params["worktree"] = json!(wt);
    }
    params
}

async fn briefing(
    args: &Args,
    moment: Moment,
    stdin: &[u8],
    checkout: &mut HookCheckout,
) -> precept_ipc::Result<String> {
    let context = checkout
        .client
        .request(
            "context.get",
            context_params(args, stdin, checkout.worktree.as_deref()),
        )
        .await?;
    Ok(render(&args.project, &context, moment))
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = Args::parse();
    let mut stdin = Vec::new();
    let _ = std::io::stdin().take(1024 * 1024).read_to_end(&mut stdin);
    if args.event == Event::Prompt {
        if let Some(output) = hook_prompt::reminder(&args, &stdin).await {
            println!("{output}");
        }
        return;
    }
    // Skip daemon calls entirely for tool calls this hook does not judge.
    if args.event == Event::PreTool && tool_call(args.vendor, &stdin).is_none() {
        return;
    }
    if args.event == Event::PostRead && read_path(&stdin).is_none() {
        return;
    }
    if args.event == Event::SessionEnd && !args.vendor.session_end {
        return;
    }
    let in_main_root = args.root.as_ref().is_none_or(|root| inside(root, &stdin));
    let timeout = std::time::Duration::from_secs(4);
    let run = tokio::time::timeout(timeout, async {
        let Some(mut checkout) = resolve_checkout(&args, &stdin).await? else {
            return Ok::<Option<Effect>, precept_ipc::Error>(None);
        };
        match args.event {
            Event::PreTool => Ok(gate(&args, &stdin, &mut checkout)
                .await?
                .map(|reason| Effect::Json(deny_output(args.vendor, &reason)))),
            Event::PreCompact => {
                let note = compact_note(&args, &stdin, &mut checkout).await?;
                Ok(compact_output(args.vendor, &note).map(Effect::Json))
            }
            Event::PostRead => Ok(read_check(&args, &stdin, &mut checkout)
                .await?
                .and_then(|warning| read_output(args.vendor, &warning))
                .map(Effect::Json)),
            Event::SessionStart => {
                let text = briefing(&args, moment(&stdin), &stdin, &mut checkout).await?;
                Ok(Some(Effect::Json(output(args.vendor, &text))))
            }
            Event::SessionEnd => session_end(&args, &stdin, &mut checkout).await,
            Event::Prompt => Ok(None),
        }
    })
    .await;
    let label = match args.event {
        Event::PreTool => "gate not asked",
        Event::PreCompact => "compact note skipped",
        Event::PostRead => "read not checked",
        Event::SessionStart => "no briefing",
        Event::SessionEnd => "session-end reminder skipped",
        Event::Prompt => "",
    };
    match run {
        Ok(Ok(Some(Effect::Json(out)))) => println!("{out}"),
        Ok(Ok(Some(Effect::AgentMessage(note)))) => {
            eprintln!("{note}");
            std::process::exit(2);
        }
        Ok(Ok(None)) => {}
        Ok(Err(e)) if in_main_root => eprintln!("precept-hook: {label} ({e})"),
        Err(_) if in_main_root => eprintln!("precept-hook: {label} (timeout)"),
        Ok(Err(_)) | Err(_) => {}
    }
}

#[cfg(test)]
#[path = "hook_tests.rs"]
mod tests;
