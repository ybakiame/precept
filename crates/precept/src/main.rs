mod doctor;
mod init;
mod operator;
mod skill;
mod sync;
mod transfer;
use clap::{Parser, Subcommand};
use precept_ipc::{Access, Client, Error, Location, load_credential};
use serde_json::json;
#[derive(Parser)]
struct Args {
    #[command(flatten)]
    location: Location,
    #[command(subcommand)]
    command: Query,
}
#[derive(Subcommand)]
enum Query {
    Profile {
        #[command(subcommand)]
        command: operator::Profile,
    },
    /// Manual encrypted personal preference synchronization.
    Sync {
        #[command(subcommand)]
        command: sync::Command,
    },
    Preferences {
        #[command(subcommand)]
        command: operator::Preferences,
    },
    Project {
        #[command(subcommand)]
        command: operator::Project,
    },
    Builtins {
        #[command(subcommand)]
        command: operator::Builtins,
    },
    /// Daemon-held operator trust settings and work-session caps.
    Settings {
        #[command(subcommand)]
        command: operator::Settings,
    },
    /// Inspect or close agent work sessions.
    Session {
        #[command(subcommand)]
        command: operator::Session,
    },
    /// Pending suggested preferences only, with a commit-sequence watermark.
    ReviewQueue(operator::ReviewQueueArgs),
    /// Exact record, bounded decision history and projected peer demotions.
    ReviewInspect(operator::ReviewInspectArgs),
    ProjectRegister(operator::Register),
    /// Save a rule you wrote, confirmed in one write.
    PreferenceAdd(operator::Add),
    PreferenceSuggest(operator::Suggest),
    PreferenceConfirm(operator::Review),
    PreferenceReject(operator::Review),
    PreferenceDeprecate(operator::Review),
    PreferenceDelete(operator::Review),
    /// Switch a confirmed rule back on.
    PreferenceEnable(operator::Switch),
    /// Switch a confirmed rule off: it stays reviewed but agents stop receiving it.
    PreferenceDisable(operator::Switch),
    /// The precept-connect skill for agents in other harnesses, filled with
    /// this installation's MCP command and each shared project's hook
    /// commands. Printed as Markdown, or written once to <out>/SKILL.md.
    Skill {
        /// Only this project's hook commands.
        #[arg(long)]
        project: Option<String>,
        /// A directory to write SKILL.md into (created; never overwritten).
        #[arg(long)]
        out: Option<std::path::PathBuf>,
    },
    /// Redacted, read-only diagnostics for one project's repository rules.
    LintRules {
        /// Exact registered project name.
        project: String,
    },
    /// Redacted, read-only installation and project diagnostics.
    Doctor {
        /// Emit the versioned machine-readable report.
        #[arg(long)]
        json: bool,
        /// Diagnose one exact registered project binding.
        #[arg(long)]
        project: Option<String>,
    },
    /// Set up this checkout from one previewed plan: register it, share it
    /// with agents, import its instruction files as confirmed project rules,
    /// turn on the recommended built-in rules and connect the harnesses found
    /// here.
    Init(init::Options),
    /// Precept's entries in the agents' configuration that name an older
    /// installation: previewed, or with --update rewritten exactly as
    /// previewed (one write per file, with a backup).
    AgentEntries {
        #[arg(long)]
        update: bool,
    },
    Health,
    Projects,
    /// Recent agent activity (in memory since the daemon started; newest
    /// first): MCP starts, reads and refusals, by count only.
    Activity {
        /// Only this project (refused handshakes, which carry none, included).
        #[arg(long)]
        project: Option<String>,
        /// Only events older than this id.
        #[arg(long)]
        before: Option<u64>,
    },
    /// Aggregated local delivery and client-reported usage telemetry.
    Stats {
        #[arg(long)]
        project: String,
        #[arg(long)]
        since_hours: Option<u64>,
        #[arg(long)]
        json: bool,
    },
    /// Why each rule of KEY reaches a request (narrowed like an agent's
    /// selector) or not, with the reason.
    Explain {
        project: String,
        key: String,
        #[arg(long)]
        agent: Option<String>,
        #[arg(long)]
        path: Option<String>,
        #[arg(long)]
        language: Option<String>,
        #[arg(long = "task-tag")]
        task_tags: Vec<String>,
    },
    Context {
        project: String,
        #[arg(long)]
        include_documents: bool,
    },
}
async fn run(args: Args) -> precept_ipc::Result<serde_json::Value> {
    match args.command {
        Query::Init(options) => return init::run(&args.location, &options).await,
        Query::Profile { command } => return operator::profile(&args.location, command).await,
        Query::Sync { command } => return sync::run(&args.location, command).await,
        Query::Project { command } => return operator::project(&args.location, command).await,
        Query::Builtins { command } => return operator::builtins(&args.location, command).await,
        Query::Settings { command } => return operator::settings(&args.location, command).await,
        Query::Session { command } => return operator::session(&args.location, command).await,
        Query::Preferences { command } => {
            return operator::preferences(&args.location, command).await;
        }
        Query::ProjectRegister(p) => return operator::register(&args.location, p).await,
        Query::ReviewQueue(p) => return operator::review_queue(&args.location, p).await,
        Query::ReviewInspect(p) => return operator::review_inspect(&args.location, p).await,
        Query::PreferenceAdd(p) => return operator::add(&args.location, p).await,
        Query::PreferenceSuggest(p) => return operator::suggest(&args.location, p).await,
        Query::PreferenceConfirm(p) => return operator::review(&args.location, p, "confirm").await,
        Query::PreferenceReject(p) => return operator::review(&args.location, p, "reject").await,
        Query::PreferenceDeprecate(p) => {
            return operator::review(&args.location, p, "deprecate").await;
        }
        Query::PreferenceDelete(p) => return operator::review(&args.location, p, "delete").await,
        Query::PreferenceEnable(p) => return operator::switch(&args.location, p, true).await,
        Query::PreferenceDisable(p) => return operator::switch(&args.location, p, false).await,
        _ => (),
    }
    let cap = load_credential(&args.location, &args.location.credential_path(None)?)?;
    if cap.access != Access::Operator {
        return Err(Error::Unauthorized);
    }
    let mut client = Client::connect(&args.location, &cap).await?;
    let (method, params) = match args.command {
        Query::AgentEntries { update } => {
            let preview = client.request("integration.refresh", json!({})).await?;
            if !update {
                return Ok(preview);
            }
            let mcp: Vec<serde_json::Value> = preview["mcp"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|entry| {
                    let mut value = json!({
                        "client": entry["client"],
                        "project": entry["project"],
                        "sha256": entry["sha256"],
                    });
                    if let Some(legacy) = entry.get("legacy_user_sha256") {
                        value["legacy_user_sha256"] = legacy.clone();
                    }
                    value
                })
                .collect();
            (
                "integration.refresh.apply",
                json!({"hooks":preview["hook_files"],"mcp":mcp}),
            )
        }
        Query::Health => ("daemon.health", json!({})),
        Query::Projects => ("project.list", json!({})),
        Query::LintRules { project } => ("rules.lint", json!({"project":project})),
        Query::Activity { project, before } => {
            let mut p = json!({});
            if let Some(project) = project {
                p["project"] = project.into();
            }
            if let Some(before) = before {
                p["before"] = before.into();
            }
            ("activity.list", p)
        }
        Query::Context {
            project,
            include_documents,
        } => (
            "context.get",
            json!({"project":project,"include_documents":include_documents}),
        ),
        Query::Explain {
            project,
            key,
            agent,
            path,
            language,
            task_tags,
        } => {
            let mut selector = json!({});
            for (k, v) in [("agent_id", agent), ("path", path), ("language", language)] {
                if let Some(v) = v {
                    selector[k] = v.into();
                }
            }
            if !task_tags.is_empty() {
                selector["task_tags"] = task_tags.into();
            }
            (
                "context.explain",
                json!({"project":project,"key":key,"selector":selector}),
            )
        }
        _ => unreachable!("operator commands returned above"),
    };
    client.request(method, params).await
}
async fn upgrading_message(location: &Location) -> Option<String> {
    let cap_path = location.credential_path(None).ok()?;
    let cap = load_credential(location, &cap_path).ok()?;
    if cap.access != Access::Operator {
        return None;
    }
    let mut client = Client::connect(location, &cap).await.ok()?;
    let health = client.request("daemon.health", json!({})).await.ok()?;
    if health
        .pointer("/upgrade/state")
        .and_then(serde_json::Value::as_str)
        == Some("upgrading")
    {
        let from = health
            .pointer("/upgrade/from_release")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("0.6");
        return Some(format!("Upgrading Precept data from {from}…"));
    }
    None
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args = Args::parse();
    if let Query::Doctor { json, project } = &args.command {
        let report = doctor::run(&args.location, project.as_deref(), *json).await;
        let status = if *json {
            serde_json::from_str::<serde_json::Value>(&report)
                .ok()
                .and_then(|value| value["summary"]["status"].as_str().map(str::to_owned))
        } else {
            None
        };
        print!("{report}");
        std::process::exit(match status.as_deref() {
            Some("problem") => 2,
            Some("incomplete") => 3,
            Some("attention") => 1,
            _ => 0,
        });
    }
    if let Query::Skill { project, out } = &args.command {
        let result = match skill::render(&args.location, project.as_deref()).await {
            Ok(text) => match out {
                Some(dir) => skill::write_new(dir, &text)
                    .map(|file| json!({"written": file}).to_string() + "\n"),
                None => Ok(text),
            },
            Err(e) => Err(e),
        };
        match result {
            Ok(text) => print!("{text}"),
            Err(error) => {
                println!("{}", json!({"error":error}));
                std::process::exit(3);
            }
        }
        return;
    }
    let operation_id = match &args.command {
        Query::ProjectRegister(p) => Some(&p.authority.operation_id),
        Query::PreferenceSuggest(p) => Some(&p.authority.operation_id),
        Query::PreferenceAdd(p) => Some(&p.authority.operation_id),
        Query::PreferenceConfirm(p)
        | Query::PreferenceReject(p)
        | Query::PreferenceDeprecate(p)
        | Query::PreferenceDelete(p) => Some(&p.authority.operation_id),
        Query::PreferenceEnable(p) | Query::PreferenceDisable(p) => Some(&p.authority.operation_id),
        Query::Sync { command } => command.operation_id(),
        _ => None,
    }
    .filter(|id| {
        !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    })
    .cloned();
    if !matches!(
        &args.command,
        Query::Health
            | Query::Profile {
                command: operator::Profile::Info
            }
    ) && let Some(message) = upgrading_message(&args.location).await
    {
        println!("{message}");
        return;
    }
    if let Query::Stats {
        project,
        since_hours,
        json,
    } = &args.command
    {
        match operator::stats(&args.location, project, *since_hours, *json).await {
            Ok(output) => print!("{output}"),
            Err(error) => {
                println!("{}", json!({"error":error}));
                std::process::exit(3);
            }
        }
        return;
    }
    match run(args).await {
        Ok(value) => println!("{}", value),
        Err(error) => {
            let mut value = json!({"error":error});
            if let Some(id) = operation_id {
                value["operation_id"] = id.into();
                value["outcome_unknown"] = (error == Error::OutcomeUnknown).into();
            }
            println!("{}", value);
            std::process::exit(3);
        }
    }
}
