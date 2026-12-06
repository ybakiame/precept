//! `precept init`: make one checkout useful to its agents from one previewed
//! plan. It registers the checkout as a project (asked first, because every
//! other step reads the registered project), then previews in one list: agent
//! sharing, the repository's instruction files to import and confirm, the
//! recommended built-in rules, and the MCP entry and session-start hook of
//! each harness found on this computer. One answer applies that list exactly as
//! shown; accepting the preview confirms the imported rules in one transaction,
//! and the briefing an agent then receives is printed with its size.
use clap::Args;
use precept_core::operator::{
    Binding, Channel, Command, ImportItem, MAX_BATCH, Mutation, Origin, RuleOptions, Scope,
};
use precept_ipc::{Access, Client, Error, Location, Result, load_credential, operator::control};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    io::{BufRead, Write},
    path::PathBuf,
};

#[derive(Args)]
pub struct Options {
    /// The checkout to set up [default: the current directory]; never scanned
    /// beyond it.
    #[arg(long)]
    pub root: Option<PathBuf>,
    /// The project name [default: the daemon's suggestion from the folder].
    #[arg(long)]
    pub name: Option<String>,
    /// Print the plan as JSON and change nothing.
    #[arg(long)]
    pub plan: bool,
    /// Apply the plan without asking (it is still printed).
    #[arg(long, conflicts_with = "plan")]
    pub yes: bool,
    /// Leave the repository's instruction files out.
    #[arg(long)]
    pub no_import: bool,
    /// Leave the recommended built-in rules out.
    #[arg(long)]
    pub no_builtins: bool,
    /// Leave the agents' permissions and configuration as they are: no
    /// sharing or suggestion changes, MCP entries or hooks.
    #[arg(long)]
    pub no_agents: bool,
    /// Share read access but do not let agents suggest rules or keep their
    /// own work sessions and memory.
    #[arg(long)]
    pub no_propose: bool,
    /// Also turn on the cooperative pre-tool gate and add its hooks (a
    /// check agents run before tools, not a sandbox).
    #[arg(long, conflicts_with = "no_agents")]
    pub gate: bool,
}

/// One candidate of `import.scan`.
#[derive(Deserialize)]
struct Candidate {
    source: String,
    title: String,
    key: String,
    value: String,
    tags: Vec<String>,
    #[serde(default)]
    rule: RuleOptions,
    #[serde(default)]
    exists: bool,
}

/// One harness configuration entry to write.
struct Entry {
    kind: &'static str,
    agent: String,
    file: String,
    preview: String,
    request: Value,
}

/// Everything step two would change.
#[derive(Default)]
struct Plan {
    share: bool,
    propose: bool,
    gate: bool,
    imports: Vec<Candidate>,
    import_more: usize,
    import_skipped: usize,
    builtins: Vec<String>,
    entries: Vec<Entry>,
}

impl Plan {
    fn is_empty(&self) -> bool {
        !self.share
            && !self.propose
            && !self.gate
            && self.imports.is_empty()
            && self.builtins.is_empty()
            && self.entries.is_empty()
    }
    fn json(&self) -> Value {
        json!({
            "agent_read": self.share,
            "agent_propose": self.propose,
            "cooperative_gate": self.gate,
            "import": {
                "rules": self.imports.iter().map(|c| json!({"source":c.source,"title":c.title,"key":c.key})).collect::<Vec<_>>(),
                "more": self.import_more,
                "skipped": self.import_skipped,
            },
            "builtins": self.builtins,
            "entries": self.entries.iter().map(|e| json!({"kind":e.kind,"agent":e.agent,"file":e.file})).collect::<Vec<_>>(),
        })
    }
    fn print(&self, name: &str) {
        eprintln!("Plan for project '{name}':");
        if self.is_empty() {
            eprintln!("  nothing to change");
            return;
        }
        if self.share {
            eprintln!("  - Share read access with this project's agents (MCP)");
        }
        if self.propose {
            eprintln!(
                "  - Let agents suggest rules (they wait for your review) and keep their own work sessions and memory"
            );
        }
        if self.gate {
            eprintln!(
                "  - Turn on the cooperative pre-tool gate (agents check before tools; not a sandbox)"
            );
        }
        if !self.imports.is_empty() {
            eprintln!(
                "  - Import and confirm {} rule(s) from the repository's instruction files:",
                self.imports.len()
            );
            for c in &self.imports {
                eprintln!("      {} · {} ({})", c.key, c.title, c.source);
            }
            if self.import_more > 0 {
                eprintln!(
                    "      and {} more: run init again, or import them in the Desktop",
                    self.import_more
                );
            }
        }
        if self.import_skipped > 0 {
            eprintln!(
                "    ({} section(s) cannot be imported; the Desktop's import lists why)",
                self.import_skipped
            );
        }
        if !self.builtins.is_empty() {
            eprintln!(
                "  - Turn on the recommended built-in rules for all projects: {}",
                self.builtins.join(", ")
            );
        }
        for e in &self.entries {
            eprintln!(
                "  - {} for {} in {}:\n      {}",
                e.kind, e.agent, e.file, e.preview
            );
        }
    }
}

pub async fn run(location: &Location, options: &Options) -> Result<Value> {
    // The daemon serves its own Profile; without one there is nothing to set up.
    let info = control(location, "profile.info", json!({})).await?;
    if info["selected"] != true {
        let failure = info["failure"].as_str().unwrap_or("profile_unavailable");
        eprintln!("init: the daemon serves no Profile ({failure}); see `precept doctor`");
        return Err(Error::Unavailable);
    }
    let binding: Binding =
        serde_json::from_value(info["binding"].clone()).map_err(|_| Error::Unavailable)?;

    let root = match &options.root {
        Some(root) => root.clone(),
        None => std::env::current_dir().map_err(|_| Error::Unavailable)?,
    };
    // A checkout already registered is found in the project set (the check
    // below refuses a folder that already is a project).
    let projects = control(location, "project.list", json!({})).await?;
    let canonical = std::fs::canonicalize(&root)
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned));
    let known = projects.as_array().and_then(|list| {
        list.iter()
            .find(|p| canonical.as_deref().is_some_and(|c| p["root"] == c))
    });
    let (root, suggested) = match known {
        Some(project) => (
            project["root"].as_str().unwrap_or_default().to_owned(),
            project["name"].as_str().unwrap_or_default().to_owned(),
        ),
        None => {
            let checked = control(location, "project.check", json!({"root":root})).await?;
            if checked["ok"] != true {
                let reason = checked["reason"].as_str().unwrap_or("refused");
                eprintln!(
                    "init: this folder cannot be a project ({reason}); run it in a Git checkout inside your home"
                );
                return Err(Error::UnsafeRuntime);
            }
            (
                checked["root"].as_str().unwrap_or_default().to_owned(),
                checked["name"].as_str().unwrap_or_default().to_owned(),
            )
        }
    };
    let name = options.name.clone().unwrap_or(suggested);
    if !precept_ipc::valid_project(&name) {
        eprintln!("init: choose a project name with --name");
        return Err(Error::InvalidRequest);
    }
    let action = project_action(&projects, &root, &name)?;

    // Step one: the project itself.
    if action != "keep" {
        let verb = if action == "add" {
            "Add"
        } else {
            "Register again"
        };
        if options.plan {
            return Ok(json!({
                "status":"planned",
                "project":{"name":name,"root":root,"action":action},
                "next":"the rest of the plan is previewed once the project is registered",
            }));
        }
        eprintln!("{verb} project '{name}' at {root}");
        if !options.yes && !confirm("Apply this?") {
            return Ok(json!({"status":"declined","project":name}));
        }
        let method = if action == "add" {
            "project.add"
        } else {
            "project.register"
        };
        let mut params = json!({"name":name});
        if action == "add" {
            params["root"] = json!(root);
        }
        precept_ipc::operator::project_write(location, method, params).await?;
    }

    // Step two: everything else, previewed together.
    let plan = plan(location, options, &name).await?;
    if options.plan {
        return Ok(json!({
            "status":"planned",
            "project":{"name":name,"root":root,"action":action},
            "plan":plan.json(),
        }));
    }
    plan.print(&name);
    let mut changes = Vec::new();
    if !plan.is_empty() {
        if !options.yes && !confirm("Apply this plan?") {
            return Ok(json!({"status":"declined","project":name}));
        }
        changes = apply(location, &binding, &name, &plan).await?;
    }

    // What an agent receives now.
    let context = operator_request(
        location,
        "context.get",
        json!({"project":name,"include_documents":false}),
    )
    .await?;
    let briefing =
        precept_core::briefing::render(&name, &context, precept_core::briefing::Moment::Start);
    eprintln!(
        "\nWhat an agent receives at session start ({} bytes of the {} KiB budget):\n\n{}",
        briefing.len(),
        precept_core::briefing::MAX_BYTES / 1024,
        briefing.trim_end()
    );
    Ok(json!({
        "status":"ready",
        "project":name,
        "changes":changes,
        "briefing_bytes":briefing.len(),
        "briefing_budget_bytes":precept_core::briefing::MAX_BYTES,
        "enforcement_claimed":false,
    }))
}

async fn plan(location: &Location, options: &Options, name: &str) -> Result<Plan> {
    let projects = control(location, "project.list", json!({})).await?;
    let project = projects
        .as_array()
        .and_then(|list| list.iter().find(|p| p["name"] == name))
        .ok_or(Error::NotFound)?
        .clone();
    if project["state"] != "ready" {
        return Err(Error::Unavailable);
    }
    let mut plan = Plan {
        share: !options.no_agents && project["agents"] != true,
        propose: !options.no_agents && !options.no_propose && project["propose"] != true,
        gate: options.gate && project["gate"] != true,
        ..Plan::default()
    };
    if !options.no_import {
        let scan = control(location, "import.scan", json!({"project":name})).await?;
        let fresh: Vec<Candidate> = scan["candidates"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| serde_json::from_value::<Candidate>(c.clone()).ok())
            .filter(|c| !c.exists)
            .collect();
        plan.import_more = fresh.len().saturating_sub(MAX_BATCH);
        plan.imports = fresh.into_iter().take(MAX_BATCH).collect();
        plan.import_skipped = scan["skipped"].as_array().map_or(0, Vec::len);
    }
    if !options.no_builtins {
        let on: BTreeSet<&str> = project["defaults"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        plan.builtins = precept_core::builtins::recommended_ids()
            .into_iter()
            .filter(|id| !on.contains(id))
            .map(str::to_owned)
            .collect();
    }
    if !options.no_agents {
        plan.entries = entries(location, name, options.gate).await?;
    }
    Ok(plan)
}

/// The MCP entry and session-start hook of each harness found on this
/// computer (its hook or MCP configuration file exists) that is not already
/// exactly as Precept would write it.
async fn entries(location: &Location, name: &str, gate: bool) -> Result<Vec<Entry>> {
    let mcp = control(location, "integration.mcp", json!({"project":name})).await?;
    let hooks = control(
        location,
        "integration.hooks",
        json!({"project":name,"event":"session_start"}),
    )
    .await?;
    let list = |v: &Value, field: &str| v[field].as_array().cloned().unwrap_or_default();
    let mut found = BTreeSet::new();
    for hook in list(&hooks, "hooks") {
        if hook["exists"] == true
            && let Some(vendor) = hook["vendor"].as_str()
        {
            found.insert(vendor.to_owned());
        }
    }
    for client in list(&mcp, "clients") {
        if client["exists"] == true
            && client["project"].is_null()
            && let Some(name) = client["client"].as_str()
        {
            found.insert(name.to_owned());
        }
    }
    let mut out = Vec::new();
    if mcp["available"] == true {
        let launch = control(location, "project.mcp", json!({"name":name})).await?;
        let mut seen = BTreeSet::new();
        for client in list(&mcp, "clients") {
            let agent = client["client"].as_str().unwrap_or_default().to_owned();
            if !found.contains(&agent)
                || (client["current"] == true && client["migration"] != "pending")
            {
                continue;
            }
            let file = client["file"].as_str().unwrap_or_default().to_owned();
            if !seen.insert((file.clone(), client["project"].to_string())) {
                continue;
            }
            let legacy: serde_json::Map<_, _> = client["legacy_users"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(name, user)| (name.clone(), user["sha256"].clone()))
                .collect();
            let mut request = json!({
                "client":agent,"enabled":true,"project":name,
                "expected_sha256":client["sha256"],
                "legacy_expected_sha256":legacy,
            });
            if client["project"].is_null() {
                request.as_object_mut().unwrap().remove("project");
            }
            out.push(Entry {
                kind: "MCP entry",
                agent,
                file,
                preview: format!("{} {}", launch["executable"], launch["args"]),
                request,
            });
        }
    } else {
        eprintln!("init: precept-mcp is not installed beside the daemon; no MCP entries");
    }
    if hooks["available"] == true {
        let gate_hooks = if gate {
            control(
                location,
                "integration.hooks",
                json!({"project":name,"event":"pre_tool"}),
            )
            .await?
        } else {
            Value::Null
        };
        for (kind, event, status, field) in [
            ("Session-start hook", "session_start", &hooks, "hooks"),
            ("Pre-tool gate hook", "pre_tool", &gate_hooks, "gate_hooks"),
        ] {
            for hook in list(status, field) {
                let agent = hook["vendor"].as_str().unwrap_or_default().to_owned();
                if !found.contains(&agent) || hook["current"] == true {
                    continue;
                }
                out.push(Entry {
                    kind,
                    file: hook["file"].as_str().unwrap_or_default().to_owned(),
                    preview: hook["command"].as_str().unwrap_or_default().to_owned(),
                    request: json!({
                        "project":name,"vendor":agent,"event":event,
                        "enabled":true,"expected_sha256":hook["sha256"],
                    }),
                    agent,
                });
            }
        }
    } else {
        eprintln!("init: precept-hook is not installed beside the daemon; no hooks");
    }
    Ok(out)
}

async fn apply(
    location: &Location,
    binding: &Binding,
    name: &str,
    plan: &Plan,
) -> Result<Vec<&'static str>> {
    let mut changes = Vec::new();
    if plan.share {
        control(
            location,
            "project.agents",
            json!({"name":name,"enabled":true}),
        )
        .await?;
        changes.push("agent_read");
    }
    if plan.propose {
        control(
            location,
            "project.propose",
            json!({"name":name,"enabled":true}),
        )
        .await?;
        changes.push("agent_propose");
    }
    if plan.gate {
        control(
            location,
            "project.gate",
            json!({"name":name,"enabled":true}),
        )
        .await?;
        changes.push("cooperative_gate");
    }
    if !plan.imports.is_empty() {
        let items = plan
            .imports
            .iter()
            .map(|c| ImportItem {
                scope: Scope::Project { name: name.into() },
                key: c.key.clone(),
                value: c.value.clone(),
                tags: c.tags.clone(),
                origin: Origin::Operator,
                rule: c.rule.clone(),
                enabled: true,
            })
            .collect();
        precept_ipc::operator::mutate(
            location,
            &Mutation {
                version: 2,
                binding: binding.clone(),
                operation_id: precept_ipc::operator::operation_id()?,
                command: Command::ImportBatch {
                    items,
                    channel: Channel::Cli,
                    note: None,
                },
            },
        )
        .await?;
        changes.push("imported_rules");
    }
    if !plan.builtins.is_empty() {
        precept_ipc::operator::project_write(
            location,
            "builtins.defaults",
            json!({"enable":plan.builtins,"disable":[]}),
        )
        .await?;
        changes.push("recommended_builtins");
    }
    let mut written = BTreeSet::new();
    for entry in &plan.entries {
        let mut request = entry.request.clone();
        // A file this run already wrote (both hook kinds share one settings
        // file) has a new digest: read it again, and apply only the entry
        // exactly as previewed.
        if written.contains(&entry.file) && entry.kind != "MCP entry" {
            request["expected_sha256"] = current_digest(location, name, entry).await?;
        }
        written.insert(entry.file.clone());
        if entry.kind == "MCP entry" {
            let out = control(location, "integration.mcp.apply", request).await?;
            // A project file names this machine's paths: say when a commit
            // could include it, and how to keep it out.
            match out["git"].as_str() {
                Some("not_ignored") => eprintln!(
                    "init: Git does not ignore {}; keep it out of commits with \
                     `precept project git-exclude {name} --add`",
                    out["file"].as_str().unwrap_or_default()
                ),
                Some("tracked") => eprintln!(
                    "init: {} is committed and names paths on this machine; remove it \
                     from Git (git rm --cached) and ignore it",
                    out["file"].as_str().unwrap_or_default()
                ),
                _ => {}
            }
            changes.push("mcp_entry");
        } else {
            control(location, "integration.hooks.apply", request).await?;
            changes.push("hook_entry");
        }
    }
    Ok(changes)
}

/// The digest of `entry`'s hook file now, if its entry is still the previewed
/// command; otherwise `Conflict`.
async fn current_digest(location: &Location, name: &str, entry: &Entry) -> Result<Value> {
    let event = entry.request["event"].clone();
    let status = control(
        location,
        "integration.hooks",
        json!({"project":name,"event":event}),
    )
    .await?;
    let field = if event == "pre_tool" {
        "gate_hooks"
    } else {
        "hooks"
    };
    status[field]
        .as_array()
        .into_iter()
        .flatten()
        .find(|h| h["vendor"] == entry.agent.as_str() && h["command"] == entry.preview.as_str())
        .map(|h| h["sha256"].clone())
        .ok_or(Error::Conflict)
}

async fn operator_request(location: &Location, method: &str, params: Value) -> Result<Value> {
    let credential = load_credential(location, &location.credential_path(None)?)?;
    if credential.access != Access::Operator {
        return Err(Error::Unauthorized);
    }
    let mut client = Client::connect(location, &credential).await?;
    client.request(method, params).await
}

fn project_action(projects: &Value, root: &str, name: &str) -> Result<&'static str> {
    let list = projects.as_array().ok_or(Error::Unavailable)?;
    if let Some(project) = list.iter().find(|project| project["root"] == root) {
        if project["name"] != name {
            eprintln!(
                "init: this checkout is registered as '{}'",
                project["name"].as_str().unwrap_or_default()
            );
            return Err(Error::Conflict);
        }
        return Ok(if project["state"] == "ready" {
            "keep"
        } else {
            "register"
        });
    }
    if list.iter().any(|project| project["name"] == name) {
        eprintln!("init: another checkout is registered as '{name}'; choose one with --name");
        return Err(Error::Conflict);
    }
    Ok("add")
}

/// Asks once; anything but yes (including end of input) is no.
fn confirm(label: &str) -> bool {
    eprint!("{label} [y/N]: ");
    if std::io::stderr().flush().is_err() {
        return false;
    }
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return false;
    }
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_actions_distinguish_add_register_keep_and_conflict() {
        let projects = json!([
            {"name":"alpha","root":"/home/u/a","state":"ready"},
            {"name":"beta","root":"/home/u/b","state":"unregistered"}
        ]);
        assert_eq!(project_action(&projects, "/home/u/a", "alpha"), Ok("keep"));
        assert_eq!(
            project_action(&projects, "/home/u/b", "beta"),
            Ok("register")
        );
        assert_eq!(project_action(&projects, "/home/u/c", "gamma"), Ok("add"));
        assert_eq!(
            project_action(&projects, "/home/u/a", "other"),
            Err(Error::Conflict)
        );
        assert_eq!(
            project_action(&projects, "/home/u/c", "alpha"),
            Err(Error::Conflict)
        );
    }
}
