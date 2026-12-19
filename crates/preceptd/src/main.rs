use clap::Parser;
use precept_core::{ContextResolver, documents::FileDocuments, operator::Scope};
use precept_ipc::{
    Access, Error, Location, MAX_PEERS, MAX_REQUESTS, Request, Response, RuntimeLease, Stream,
    read_frame, write_frame,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::Duration,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
mod activity;
mod assess;
mod diagnostics;
mod evidence;
mod importer;
mod integration;
mod mcp_config;
mod memory;
mod ojson;
#[cfg(test)]
mod ownership_tests;
mod personal_sync;
#[cfg(test)]
mod process_tests;
mod profiles;
mod rpc;
mod rule_export;
mod rule_lint;
mod scope;
mod sessions;
mod stamp;
mod state;
mod worktree;
#[derive(Parser)]
struct Args {
    #[command(flatten)]
    location: Location,
    /// The daemon's private state directory: the project set and, unless
    /// `--profile` names another file, the Profile live here.
    #[arg(long)]
    state_dir: PathBuf,
    /// The Profile this daemon serves (default: `profile.sqlite3` in the state
    /// directory); created when absent, never replaced.
    #[arg(long)]
    profile: Option<PathBuf>,
    /// The `precept-mcp` executable MCP clients are told to run (the Agents
    /// page's launch line); default: the one beside this daemon.
    #[arg(long)]
    mcp_executable: Option<PathBuf>,
}
/// Gate denials of one rule within this window count as repeats.
const REPEAT_WINDOW_MS: u64 = 24 * 3_600_000;
/// The window of gate denials a context carries.
const DENIALS_WINDOW_MS: u64 = 7 * 24 * 3_600_000;

#[derive(Clone)]
struct Service {
    profiles: Arc<profiles::Profiles>,
    lease: Arc<Mutex<RuntimeLease>>,
    credentials: Arc<RwLock<Vec<precept_ipc::Credential>>>,
    mcp_executable: Option<PathBuf>,
    grants: precept_ipc::peer::Peers,
    activity: activity::Activity,
    sessions: Arc<sessions::Sessions>,
    memory: Arc<memory::Memory>,
    evidence: Arc<evidence::Evidence>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperatorContext {
    project: String,
    #[serde(default)]
    include_documents: bool,
    #[serde(default)]
    compact: bool,
    /// `context.explain`: the key whose rules to explain.
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    selector: precept_core::contracts::SelectorQuery,
}
/// `context.resolve`: the operator's project; nothing narrows it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OperatorResolve {
    project: String,
}
/// An agent's rule suggestion (`preference.suggest`). The scope is relative to
/// the agent's own project; there is no way to name another one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentSuggest {
    /// `project` (this project) or `personal` (every project).
    scope: String,
    #[serde(default)]
    key: String,
    value: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    applies_to: precept_core::operator::AppliesTo,
    #[serde(default)]
    enforcement: Option<String>,
    /// A confirmed rule of this scope the suggestion would update: it takes
    /// that rule's key and, when not given, its tags and rule options.
    #[serde(default)]
    replaces: Option<i64>,
    #[serde(default)]
    #[allow(dead_code)]
    client: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AgentContext {
    #[serde(default)]
    include_documents: bool,
    #[serde(default)]
    compact: bool,
    /// `context.explain`: the key whose rules to explain.
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    selector: precept_core::contracts::SelectorQuery,
    /// The MCP client's self-reported name, for the activity log only.
    #[serde(default)]
    #[allow(dead_code)]
    client: Option<String>,
    /// The harness's conversation id (the session-start hook passes it), so
    /// the context can say whether this conversation records its work.
    #[serde(default)]
    conversation: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActivityList {
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    before: Option<u64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActivityStats {
    project: String,
    #[serde(default, deserialize_with = "sessions::model::present")]
    since_ms: Option<u64>,
}
fn decode<T: serde::de::DeserializeOwned>(v: Value) -> precept_ipc::Result<T> {
    serde_json::from_value(v).map_err(|_| Error::InvalidRequest)
}
impl Service {
    /// A note that held in [`memory::PROPOSE_AFTER`] more sessions is filed
    /// once as a suggested project rule (the agent-suggestion path: only
    /// where agents may suggest and writes are on; never confirmed). Best
    /// effort: a refusal leaves the note as it is, to try at its next
    /// confirmation.
    fn promote(&self, project: &str, entry: memory::Entry) -> memory::Entry {
        if !memory::Memory::ripe(&entry) {
            return entry;
        }
        let mut key = String::new();
        for c in entry.title.chars().flat_map(char::to_lowercase) {
            if c.is_ascii_alphanumeric() {
                key.push(c);
            } else if !key.is_empty() && !key.ends_with('-') {
                key.push('-');
            }
        }
        let mut key: String = key.trim_end_matches('-').chars().take(60).collect();
        if key.is_empty() {
            key = format!("memory-{}", &entry.id[..8]);
        }
        let tags = vec![entry.kind.as_str().to_owned(), "memory".to_owned()];
        let filed = self.profiles.agent_suggest(
            project,
            Scope::Project {
                name: project.to_owned(),
            },
            key,
            entry.body.clone(),
            tags,
            Default::default(),
            false,
            "memory-promotion".to_owned(),
            None,
            false,
        );
        let rule = match filed {
            Ok(v) => v["id"].as_str().map(str::to_owned).unwrap_or_default(),
            // Already suggested or confirmed with this exact text.
            Err(Error::Conflict) => "existing".to_owned(),
            Err(_) => return entry,
        };
        self.memory
            .mark_proposed(self.profiles.state_dir(), project, &entry.id, &rule)
            .unwrap_or(entry)
    }
}
impl profiles::Hooks for Service {
    fn added(&self, name: &str) -> precept_ipc::Result<()> {
        let credential = self.lease.lock().unwrap().issue_agent(name)?;
        self.credentials.write().unwrap().push(credential);
        Ok(())
    }
    fn withheld(&self, name: &str) {
        let _ = self.lease.lock().unwrap().revoke_agent(name);
        self.credentials
            .write()
            .unwrap()
            .retain(|c| !matches!(&c.access, Access::Agent { project } if project == name));
    }
    fn removed(&self, name: &str) {
        let _ = self.lease.lock().unwrap().revoke_agent(name);
        self.credentials
            .write()
            .unwrap()
            .retain(|c| !matches!(&c.access, Access::Agent { project } if project == name));
    }
}
async fn peer(mut stream: Stream, service: Service, permit: Arc<OwnedSemaphorePermit>) {
    // A snapshot: credentials added or revoked later apply to new connections.
    let credentials = service.credentials.read().unwrap().clone();
    let authority = match service.grants.accept(&mut stream, &credentials).await {
        Ok(a) => a,
        Err(e) => {
            service.activity.record(activity::Record {
                kind: activity::Kind::Refused,
                via: activity::Via::Unknown,
                project: None,
                client: None,
                outcome: e.to_string(),
                duration_ms: 0,
                counts: None,
                binding_source: None,
                method: None,
                response_bytes: None,
                task_id: None,
                rules_full: None,
                rules_omitted: None,
            });
            let _ = write_frame(&mut stream, &Response::error(None, e)).await;
            return;
        }
    };
    let access = authority.access();
    let mut ids = HashSet::new();
    for _ in 0..MAX_REQUESTS {
        let value = match read_frame(&mut stream).await {
            Ok(v) => v,
            Err(e) => {
                let _ = write_frame(&mut stream, &Response::error(None, e)).await;
                return;
            }
        };
        let mut request: Request = match serde_json::from_value(value) {
            Ok(r) => r,
            Err(_) => {
                let _ =
                    write_frame(&mut stream, &Response::error(None, Error::InvalidRequest)).await;
                return;
            }
        };
        let id = request.id.clone();
        let error = if request.api_version != precept_ipc::API_VERSION {
            Some(Error::Version)
        } else if id.is_empty() || id.len() > 64 || !ids.insert(id.clone()) {
            Some(Error::InvalidRequest)
        } else {
            None
        };
        if let Some(e) = error {
            let _ = write_frame(&mut stream, &Response::error(Some(id), e)).await;
            return;
        }
        let method = request.method.clone();
        let request_bytes = serde_json::to_vec(&request.params)
            .ok()
            .map(|raw| raw.len() as u64);
        let began = std::time::Instant::now();
        let client = request
            .params
            .get("client")
            .and_then(Value::as_str)
            .and_then(activity::client_label);
        let binding_source = request
            .params
            .get("binding_source")
            .cloned()
            .and_then(|value| {
                serde_json::from_value::<precept_core::agents::BindingSource>(value).ok()
            });
        // The work session the request belongs to (precept-mcp remembers it):
        // evidence and memory attribution, removed before method decoding.
        let session = request
            .params
            .as_object_mut()
            .and_then(|o| o.remove("session"))
            .and_then(|v| v.as_str().map(str::to_owned))
            .filter(|s| s.len() <= 32 && s.bytes().all(|b| b.is_ascii_hexdigit()));
        let request_task_id = request
            .params
            .get("task_id")
            .and_then(Value::as_str)
            .and_then(activity::task_id);
        let request_session_id = request
            .params
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| session.clone());
        // Optional linked worktree path for agent requests: daemon-verified
        // on every request against the project's `.git/worktrees` registry.
        let worktree_raw =
            if matches!(&access, Access::Agent { .. }) && method != "project.worktree" {
                request
                    .params
                    .as_object_mut()
                    .and_then(|o| o.remove("worktree"))
            } else {
                None
            };
        let (result, checkout, diagnostics) = {
            let service = service.clone();
            let held = permit.clone();
            let auth = authority.clone();
            let session_for_query = session.clone();
            // A timed-out blocking job retains its admission slot.
            let job = tokio::task::spawn_blocking(move || {
                let _held = held;
                let mut diagnostics = diagnostics::Diagnostics::default();
                let checkout = match (worktree_raw, auth.access()) {
                    (None, _) => None,
                    (Some(Value::String(path)), Access::Agent { project }) => match service
                        .profiles
                        .resolve_worktree(&project, std::path::Path::new(&path))
                    {
                        Ok(Some(wt)) => Some(wt),
                        Ok(None) => return (Err(Error::ScopeMismatch), None, diagnostics),
                        Err(e) => return (Err(e), None, diagnostics),
                    },
                    _ => return (Err(Error::InvalidRequest), None, diagnostics),
                };
                let res = service.query(
                    &auth,
                    request,
                    session_for_query.as_deref(),
                    checkout.as_ref(),
                    &mut diagnostics,
                );
                (res, checkout, diagnostics)
            });
            let limit = if matches!(
                method.as_str(),
                "profile.sync.export" | "profile.sync.preview" | "profile.sync.apply"
            ) {
                Duration::from_secs(25)
            } else {
                Duration::from_secs(5)
            };
            match tokio::time::timeout(limit, job).await {
                Ok(Ok(pair)) => pair,
                Ok(Err(_)) => (
                    Err(Error::Unavailable),
                    None,
                    diagnostics::Diagnostics::default(),
                ),
                Err(_) => (
                    Err(if uncertain_mutation(&method) {
                        Error::OutcomeUnknown
                    } else {
                        Error::Timeout
                    }),
                    None,
                    diagnostics::Diagnostics::default(),
                ),
            }
        };
        let close = matches!(result, Err(Error::Timeout | Error::OutcomeUnknown));
        let response = match &result {
            Ok(v) => Response::ok(id.clone(), v.clone()),
            Err(e) => Response::error(Some(id.clone()), e.clone()),
        };
        let response_bytes = response
            .error
            .is_none()
            .then(|| {
                serde_json::to_vec(&response)
                    .ok()
                    .map(|raw| raw.len() as u64)
            })
            .flatten();
        if let Access::Agent { project } = &access {
            let kind = match method.as_str() {
                "daemon.health" => Some(activity::Kind::Started),
                "context.get" | "context.explain" => Some(activity::Kind::Context),
                "preference.suggest" => Some(activity::Kind::Suggested),
                "session.start" | "session.update" | "session.close" | "session.get" => {
                    Some(activity::Kind::Session)
                }
                "gate.check" => Some(activity::Kind::Gate),
                "memory.remember" | "memory.reaffirm" | "memory.forget" | "memory.recall"
                | "memory.get" | "memory.dispute" | "memory.index" => Some(activity::Kind::Memory),
                _ => None,
            };
            if let Some(kind) = kind {
                let counts = match (&result, kind) {
                    (Ok(v), activity::Kind::Context) => Some(activity::context_counts(v)),
                    _ => None,
                };
                // A gate answer records its decision (a fixed word), not "ok".
                let outcome = match (&result, kind) {
                    (Ok(v), activity::Kind::Gate) => {
                        match (v["decision"].as_str(), v["gate"].as_str()) {
                            (Some("deny"), _) => "deny".into(),
                            (_, Some("off")) => "off".into(),
                            _ => "allow".into(),
                        }
                    }
                    _ => activity::outcome(&result),
                };
                let duration_ms = began.elapsed().as_millis() as u64;
                let task_id = if kind == activity::Kind::Memory {
                    diagnostics
                        .memory_origin
                        .as_ref()
                        .and_then(|o| o.task_id.clone())
                } else {
                    response
                        .result
                        .as_ref()
                        .and_then(|v| v.get("task_id"))
                        .and_then(Value::as_str)
                        .and_then(activity::task_id)
                        .or(request_task_id.clone())
                        .or_else(|| {
                            let id = request_session_id.as_deref()?;
                            service
                                .sessions
                                .get(service.profiles.state_dir(), project, id)
                                .ok()
                                .map(|session| session.task_id)
                        })
                };
                let (rules_full, rules_omitted) = response
                    .result
                    .as_ref()
                    .and_then(|v| activity::rule_counts(&method, v))
                    .map_or((None, None), |(full, omitted)| (Some(full), Some(omitted)));
                // A connection can switch sessions. Only a successful response
                // establishes the target, never an unvalidated request id.
                let session = match (&result, kind) {
                    (_, activity::Kind::Memory) => diagnostics
                        .memory_origin
                        .as_ref()
                        .and_then(|o| o.session.clone()),
                    (Ok(v), activity::Kind::Session) => v["id"].as_str().map(str::to_owned),
                    _ => session.clone(),
                };
                // Persisted only for a served project (a stale credential's
                // project may be gone); best effort, never failing the call.
                // A gate answered while off mediated nothing: no evidence.
                if service.profiles.allowed(project) && outcome != "off" {
                    let _ = service.evidence.append(
                        service.profiles.state_dir(),
                        project,
                        evidence::Entry {
                            kind,
                            via: activity::Via::Mcp,
                            client: client.clone(),
                            session,
                            outcome: outcome.clone(),
                            duration_ms,
                            counts: counts.clone(),
                            at_ms: activity::now(),
                            rule: match (&result, kind) {
                                (Ok(v), activity::Kind::Gate) if v["decision"] == "deny" => v
                                    .pointer("/rule/key")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned),
                                _ => None,
                            },
                            stamp: stamp::Stamp::now_in(
                                &service.profiles,
                                project,
                                checkout.as_ref(),
                            ),
                            binding_source: (kind == activity::Kind::Started)
                                .then_some(binding_source)
                                .flatten(),
                            method: Some(method.clone()),
                            response_bytes,
                            task_id: task_id.clone(),
                            rules_full,
                            rules_omitted,
                            request_bytes,
                            diagnostics: diagnostics.finish(&result),
                        },
                    );
                }
                service.activity.record(activity::Record {
                    kind,
                    via: activity::Via::Mcp,
                    project: Some(project.clone()),
                    client: client.clone(),
                    outcome,
                    duration_ms,
                    counts,
                    binding_source: (kind == activity::Kind::Started)
                        .then_some(binding_source)
                        .flatten(),
                    method: Some(method.clone()),
                    response_bytes,
                    task_id,
                    rules_full,
                    rules_omitted,
                });
            }
        }
        if let Err(e) = write_frame(&mut stream, &response).await {
            if e == Error::TooLarge {
                let _ = write_frame(&mut stream, &Response::error(Some(id), e)).await;
            }
            return;
        }
        if close {
            return;
        }
    }
}
async fn stop() {
    #[cfg(unix)]
    {
        let Ok(mut terminate) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        else {
            return;
        };
        tokio::select! {_=tokio::signal::ctrl_c()=>(),_=terminate.recv()=>()}
    }
    #[cfg(windows)]
    {
        let Ok(mut interrupt) = tokio::signal::windows::ctrl_break() else {
            return;
        };
        tokio::select! {_=tokio::signal::ctrl_c()=>(),_=interrupt.recv()=>()}
    }
}
/// Names the startup step that failed (never a path or a value), so a refused
/// start says where it stopped.
fn at<T>(step: &str, result: precept_ipc::Result<T>) -> precept_ipc::Result<T> {
    if let Err(error) = &result {
        eprintln!("preceptd: {step} failed: {error}");
    }
    result
}

async fn run(args: Args) -> precept_ipc::Result<()> {
    let state_dir = at("state directory", state::StateDir::open(&args.state_dir))?;
    let grants = precept_ipc::peer::Peers;
    let profiles = Arc::new(at(
        "daemon state",
        profiles::Profiles::new(args.location.clone(), state_dir, args.profile.clone()),
    )?);
    #[cfg(test)]
    process_tests::install_checkpoint(&profiles);
    let mut lease = at("runtime lease", RuntimeLease::acquire(&args.location))?;
    let mut listener = at(
        "listener",
        precept_ipc::transport::Listener::bind(&args.location).await,
    )?;
    // Agent credentials only for projects shared with external agents.
    let credentials = Arc::new(RwLock::new(at(
        "agent credentials",
        lease.credentials(&profiles.shared_names()),
    )?));
    let service = Service {
        profiles,
        lease: Arc::new(Mutex::new(lease)),
        credentials,
        mcp_executable: args.mcp_executable,
        grants,
        activity: activity::Activity::default(),
        sessions: Arc::new(sessions::Sessions::new()),
        memory: Arc::new(memory::Memory::new()),
        evidence: Arc::new(evidence::Evidence::new()),
    };
    // The daemon's Profile, upgraded from the immediately previous release line
    // or created when absent.
    let upgrade_plan = service.profiles.detect_startup_upgrade();
    if upgrade_plan.is_none() {
        let service = service.clone();
        tokio::task::spawn_blocking(move || service.profiles.select_default())
            .await
            .map_err(|_| Error::Unavailable)?;
    } else if let Some(plan) = upgrade_plan {
        let service = service.clone();
        tokio::task::spawn_blocking(move || service.profiles.run_startup_upgrade(plan, &service));
    }
    let slots = Arc::new(Semaphore::new(MAX_PEERS));
    let mut tasks = tokio::task::JoinSet::new();
    let shutdown = stop();
    tokio::pin!(shutdown);
    eprintln!("preceptd ready");
    loop {
        tokio::select! {
            _=&mut shutdown=>break,
            Some(_)=tasks.join_next(),if !tasks.is_empty()=>(),
            accepted=listener.accept()=>{
                match accepted {
                    Ok(stream)=>{if let Ok(slot)=slots.clone().try_acquire_owned(){tasks.spawn(peer(stream,service.clone(),Arc::new(slot)));}},
                    Err(Error::Unauthorized)=>(),
                    Err(_)=>tokio::time::sleep(Duration::from_millis(10)).await,
                }
            }
        }
    }
    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
    let profiles = service.profiles.clone();
    let _ = tokio::task::spawn_blocking(move || profiles.release_for_stop()).await;
    drop(listener);
    let Service { lease, .. } = service;
    drop(lease);
    Ok(())
}
fn main() {
    let args = Args::parse();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .max_blocking_threads(MAX_PEERS)
        .enable_all()
        .build()
        .unwrap();
    let result = runtime.block_on(run(args));
    runtime.shutdown_timeout(Duration::from_secs(2));
    if let Err(error) = result {
        eprintln!("preceptd: {error}");
        std::process::exit(2);
    }
}

fn uncertain_mutation(method: &str) -> bool {
    matches!(
        method,
        "profile.mutate"
            | "profile.sync.apply"
            | "memories.forgotten.restore"
            | "memories.forgotten.delete"
    )
}

/// Test state: writes the project set into a new private state directory, as
/// the daemon would after operator actions.
#[cfg(test)]
pub(crate) fn test_state(dir: &std::path::Path, projects: &[(&str, &std::path::Path)]) -> PathBuf {
    let state = state::StateDir::open(dir).unwrap();
    let set: std::collections::BTreeMap<String, std::path::PathBuf> = projects
        .iter()
        .map(|(n, r)| ((*n).to_owned(), r.canonicalize().unwrap()))
        .collect();
    let identities = set
        .iter()
        .map(|(name, root)| {
            (
                name.clone(),
                precept_core::repo_fs::Repository::identity(root).unwrap(),
            )
        })
        .collect();
    state
        .save_projects(&set, &identities, &Default::default())
        .unwrap();
    dir.to_path_buf()
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_writes_share_mutation_timeout_and_admission_semantics() {
        assert!(uncertain_mutation("profile.mutate"));
        assert!(uncertain_mutation("profile.sync.apply"));
        assert!(!uncertain_mutation("session.update"));
        assert!(!uncertain_mutation("context.get"));
    }

    #[tokio::test]
    async fn case_insensitive_capability_filename_collisions_fail_before_storage_open() {
        let temp = precept_test_support::tempdir().unwrap();
        let state = temp.path().join("state");
        precept_ipc::transport::private_dir(&state, true).unwrap();
        let mut file = precept_ipc::transport::new_private(&state.join(state::PROJECTS)).unwrap();
        std::io::Write::write_all(
            &mut file,
            br#"{"format":1,"projects":[{"name":"alpha","root":"/a"},{"name":"ALPHA","root":"/b"}]}"#,
        )
        .unwrap();
        let args = Args {
            location: Location {
                runtime_dir: temp.path().join("runtime"),
                endpoint: temp
                    .path()
                    .join("runtime/control.sock")
                    .to_string_lossy()
                    .into(),
            },
            state_dir: state,
            profile: None,
            mcp_executable: None,
        };
        assert_eq!(run(args).await, Err(Error::InvalidRequest));
        assert!(
            !temp.path().join("runtime").exists(),
            "refused before the runtime"
        );
    }
}
