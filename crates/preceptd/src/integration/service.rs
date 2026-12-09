//! The daemon's integration requests: hook entries, MCP entries and the
//! refresh of entries an older installation left, for any agent in the
//! catalog. Operator-only; every write names the digest the operator previewed.
use super::{HookEvent, HookLaunch, command, config_file, hook_apply, hook_refresh, hook_status};
use crate::{Service, decode, mcp_config, scope};
use precept_core::agents::{AGENTS, Agent};
use precept_ipc::Error;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::PathBuf;

impl Service {
    /// How an MCP client starts `precept-mcp` for one project of this daemon: the
    /// executable (the configured context bridge, else the `precept-mcp` beside
    /// this daemon) and its exact arguments. Paths only, never a token.
    /// The `precept-mcp` MCP clients run: the configured one, else beside this daemon.
    pub(crate) fn mcp_path(&self) -> Option<PathBuf> {
        self.mcp_executable.clone().or_else(|| {
            let beside = std::env::current_exe()
                .ok()?
                .with_file_name(format!("precept-mcp{}", std::env::consts::EXE_SUFFIX));
            beside.is_file().then_some(beside)
        })
    }
    /// The session-start hook, which ships beside `precept-mcp`.
    pub(crate) fn hook_path(&self) -> Option<PathBuf> {
        let hook = self
            .mcp_path()?
            .with_file_name(format!("precept-hook{}", std::env::consts::EXE_SUFFIX));
        hook.is_file().then_some(hook)
    }
    /// The hook entries of a served project in the agents' user configuration:
    /// status per harness, or one explicit add/remove guarded by the digest.
    pub(crate) fn hooks(&self, method: &str, params: Value) -> precept_ipc::Result<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            project: String,
            #[serde(default)]
            vendor: Option<&'static Agent>,
            #[serde(default)]
            event: HookEvent,
            #[serde(default)]
            enabled: Option<bool>,
            #[serde(default)]
            expected_sha256: Option<String>,
        }
        let p: P = decode(params)?;
        if !self.profiles.allowed(&p.project) {
            return Err(Error::NotFound);
        }
        let (_, roots) = self.profiles.read()?;
        let root = roots.get(&p.project).ok_or(Error::NotFound)?.clone();
        let home = scope::home().ok_or(Error::Unavailable)?;
        let location = self.profiles.location();
        let Some(hook) = self.hook_path() else {
            return Ok(json!({"available": false, "hooks": []}));
        };
        let launch = HookLaunch {
            hook,
            runtime_dir: location.runtime_dir.clone(),
            endpoint: location.endpoint.clone(),
            capability: location.credential_path(Some(&p.project))?,
            root,
        };
        match (method, p.vendor, p.enabled) {
            ("integration.hooks", None, None) if p.expected_sha256.is_none() => {
                // Each event's entries for every agent that accepts it.
                let status = |event: HookEvent| {
                    AGENTS
                        .iter()
                        .filter(|agent| event.supported(agent))
                        .map(|agent| {
                            let cmd = command(&launch, agent, &p.project, event);
                            hook_status(&home, agent, &p.project, &cmd, event)
                        })
                        .collect::<precept_ipc::Result<Vec<_>>>()
                };
                Ok(json!({
                    "available": true,
                    "hooks": status(HookEvent::SessionStart)?,
                    "gate_hooks": status(HookEvent::PreTool)?,
                    // The stale-document warning after a read.
                    "read_hooks": status(HookEvent::PostRead)?,
                    // The work-state reminder before compaction.
                    "compact_hooks": status(HookEvent::PreCompact)?,
                    "prompt_hooks": status(HookEvent::Prompt)?,
                    // One-shot work-session reminder when the agent stops.
                    "end_hooks": status(HookEvent::SessionEnd)?,
                    "gate": self.profiles.gated(&p.project),
                }))
            }
            ("integration.hooks.apply", Some(vendor), Some(enabled)) => {
                if p.expected_sha256
                    .as_ref()
                    .is_some_and(|d| d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    return Err(Error::InvalidRequest);
                }
                if !p.event.supported(vendor) {
                    return Err(Error::Unsupported);
                }
                let cmd = command(&launch, vendor, &p.project, p.event);
                hook_apply(
                    &home,
                    vendor,
                    &p.project,
                    &cmd,
                    enabled,
                    p.expected_sha256.as_deref(),
                    p.event,
                )
            }
            _ => Err(Error::InvalidRequest),
        }
    }
    /// The project's `precept-mcp` entry in each client's user configuration in
    /// the daemon user's home: status, or one explicit add/remove guarded by
    /// the reported digest.
    /// Every Precept hook and MCP entry in the agents' user configuration
    /// that is not what this installation writes now (typically after the
    /// programs moved): `integration.refresh` previews them with the old and
    /// new commands and each file's digest; `integration.refresh.apply`
    /// rewrites exactly those, one write per file, if no file changed since.
    pub(crate) fn refresh(&self, method: &str, params: Value) -> precept_ipc::Result<Value> {
        #[derive(Deserialize, Default)]
        #[serde(deny_unknown_fields)]
        struct P {
            /// Apply: each changed file's previewed digest, by vendor.
            #[serde(default)]
            hooks: std::collections::BTreeMap<String, Option<String>>,
            #[serde(default)]
            mcp: Vec<McpExpected>,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct McpExpected {
            client: &'static Agent,
            #[serde(default)]
            project: Option<String>,
            sha256: Option<String>,
            #[serde(default)]
            legacy_user_sha256: std::collections::BTreeMap<String, Option<String>>,
        }
        let p: P = decode(params)?;
        let home = scope::home().ok_or(Error::Unavailable)?;
        let location = self.profiles.location();
        // Hook entries: every served project, vendor and event.
        let mut hook_entries: Vec<(&'static Agent, String, HookEvent, Value)> = vec![];
        let mut hook_files: std::collections::BTreeMap<String, Value> = Default::default();
        if let Some(hook) = self.hook_path() {
            let (_, roots) = self.profiles.read()?;
            for (project, root) in roots.iter().filter(|(n, _)| self.profiles.allowed(n)) {
                let launch = HookLaunch {
                    hook: hook.clone(),
                    runtime_dir: location.runtime_dir.clone(),
                    endpoint: location.endpoint.clone(),
                    capability: location.credential_path(Some(project))?,
                    root: root.clone(),
                };
                for vendor in AGENTS {
                    for event in HookEvent::ALL {
                        if !event.supported(vendor) {
                            continue;
                        }
                        let cmd = command(&launch, vendor, project, event);
                        let st = hook_status(&home, vendor, project, &cmd, event)?;
                        hook_files.insert(vendor.name.into(), st["sha256"].clone());
                        if st["installed"] == true
                            && st["current"] != true
                            && st["malformed"] != true
                        {
                            hook_entries.push((vendor, project.clone(), event, st));
                        }
                    }
                }
            }
        }
        // MCP entries: user-level, except Qoder's shared project-local file.
        let mut mcp_entries: Vec<(&'static Agent, Option<String>, Value)> = vec![];
        let mcp_launch = self.mcp_path().map(|command| {
            let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
            mcp_config::Launch {
                command: path(&command),
                args: vec![
                    "--runtime-dir".into(),
                    path(&location.runtime_dir),
                    "--endpoint".into(),
                    location.endpoint.clone(),
                ],
                cwd: None,
            }
        });
        if let Some(launch) = &mcp_launch {
            self.profiles.read()?;
            for client in AGENTS {
                if mcp_config::project_local(client) {
                    for project in self.profiles.shared_names() {
                        let repository = self.profiles.project_repository(&project)?;
                        let launch = mcp_config::Launch {
                            cwd: Some(repository.path().to_string_lossy().into_owned()),
                            ..launch.clone()
                        };
                        let st = mcp_config::project_status(
                            &home,
                            &repository,
                            mcp_config::ProjectTarget {
                                client,
                                project: &project,
                            },
                            &launch,
                        )?;
                        if st["installed"] == true
                            && st["malformed"] != true
                            && (st["current"] != true || st["migration"] == "pending")
                        {
                            mcp_entries.push((client, Some(project.clone()), st));
                        }
                    }
                } else {
                    let st = mcp_config::status(&home, client, launch)?;
                    if st["installed"] == true && st["current"] != true && st["malformed"] != true {
                        mcp_entries.push((client, None, st));
                    }
                }
            }
        }
        if method == "integration.refresh" {
            let _ = p;
            let hooks: Vec<Value> = hook_entries
                .iter()
                .map(|(_, project, _, st)| {
                    json!({"vendor":st["vendor"],"project":project,"event":st["event"],
                        "file":st["file"],"from":st["installed_command"],"to":st["command"],
                        "broken":st["broken"]})
                })
                .collect();
            let files: std::collections::BTreeMap<_, _> = hook_entries
                .iter()
                .map(|(v, ..)| (v.name.to_owned(), hook_files[v.name].clone()))
                .collect();
            let mcp: Vec<Value> = mcp_entries
                .iter()
                .map(|(_, project, st)| {
                    let mut value = json!({"client":st["client"],"project":project,"file":st["file"],
                        "broken":st["broken"],"sha256":st["sha256"]});
                    if let Some(users) = st["legacy_users"].as_object() {
                        let digests: serde_json::Map<_, _> = users
                            .iter()
                            .map(|(name, user)| (name.clone(), user["sha256"].clone()))
                            .collect();
                        value["legacy_user_sha256"] = json!(digests);
                    }
                    value
                })
                .collect();
            return Ok(json!({"hooks": hooks, "hook_files": files, "mcp": mcp}));
        }
        // Apply: each physical file once, as previewed. When the batch moves
        // Qoder's MCP entry to its project-local file, a Qoder user settings
        // file that also gets a hook rewrite drops its old MCP entry in that
        // same write; the migration then finds nothing left there. The shared
        // project file is written once even when both Qoder clients appear.
        // `updated` counts previewed entries that changed, each once.
        let migrating = mcp_launch.is_some()
            && mcp_entries
                .iter()
                .any(|(client, ..)| mcp_config::project_local(client));
        let mut changed = 0;
        let mut written: std::collections::BTreeMap<std::path::PathBuf, String> =
            Default::default();
        for vendor in AGENTS {
            let entries: Vec<(String, HookEvent, String)> = hook_entries
                .iter()
                .filter(|(v, ..)| *v == vendor)
                .map(|(_, project, event, st)| {
                    (
                        project.clone(),
                        *event,
                        st["command"].as_str().unwrap_or("").to_owned(),
                    )
                })
                .collect();
            if entries.is_empty() {
                continue;
            }
            let expected = p.hooks.get(vendor.name).ok_or(Error::Conflict)?;
            // The same agent's old user-level MCP entry, when the batch moves
            // it to Qoder's project file.
            let strip = (migrating && mcp_config::project_local(vendor)).then_some(vendor);
            let (n, digest) = hook_refresh(&home, vendor, &entries, expected.as_deref(), strip)?;
            changed += n;
            if let Some(d) = digest {
                written.insert(config_file(&home, vendor), d);
            }
        }
        if let Some(launch) = &mcp_launch {
            for (client, project, _st) in &mcp_entries {
                let wanted = p
                    .mcp
                    .iter()
                    .find(|entry| entry.client == *client && entry.project == *project)
                    .ok_or(Error::Conflict)?;
                let path = if mcp_config::project_local(client) {
                    let project = project.as_deref().ok_or(Error::Conflict)?;
                    self.profiles
                        .project_repository(project)?
                        .path()
                        .join(mcp_config::PROJECT_FILE)
                } else {
                    mcp_config::config_path(&home, client)
                };
                if written.contains_key(&path) {
                    continue;
                }
                let expected = wanted.sha256.clone();
                if mcp_config::project_local(client) {
                    let project = project.as_deref().ok_or(Error::Conflict)?;
                    let repository = self.profiles.project_repository(project)?;
                    let launch = mcp_config::Launch {
                        cwd: Some(repository.path().to_string_lossy().into_owned()),
                        ..launch.clone()
                    };
                    let mut legacy_expected = wanted.legacy_user_sha256.clone();
                    for legacy_client in mcp_config::qoder_users() {
                        if let Some(digest) =
                            written.get(&mcp_config::config_path(&home, legacy_client))
                        {
                            legacy_expected.insert(legacy_client.name.into(), Some(digest.clone()));
                        }
                    }
                    let out = mcp_config::project_apply(
                        &home,
                        &repository,
                        mcp_config::ProjectTarget { client, project },
                        &launch,
                        true,
                        expected.as_deref(),
                        &legacy_expected,
                        &|old: &str| {
                            self.profiles
                                .write_backup(&mcp_config::backup_name(project), old)
                        },
                    )?;
                    // One previewed row: its project file, its user cleanup or both.
                    if out["action"] != "unchanged" || out.get("migration_written").is_some() {
                        changed += 1;
                    }
                    if let Some(digest) = out["sha256"].as_str() {
                        written.insert(path, digest.to_owned());
                    }
                    for legacy_client in mcp_config::qoder_users() {
                        if let Some(digest) = out["migration_written"][legacy_client.name].as_str()
                        {
                            written.insert(
                                mcp_config::config_path(&home, legacy_client),
                                digest.to_owned(),
                            );
                        }
                    }
                } else {
                    let out = mcp_config::apply(&home, client, launch, true, expected.as_deref())?;
                    changed += 1;
                    if let Some(digest) = out["sha256"].as_str() {
                        written.insert(path, digest.to_owned());
                    }
                }
            }
        }
        Ok(json!({"updated": changed}))
    }
    pub(crate) fn mcp_entries(&self, method: &str, params: Value) -> precept_ipc::Result<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            #[serde(default)]
            client: Option<&'static Agent>,
            #[serde(default)]
            project: Option<String>,
            #[serde(default)]
            enabled: Option<bool>,
            #[serde(default)]
            expected_sha256: Option<String>,
            #[serde(default)]
            legacy_expected_sha256: std::collections::BTreeMap<String, Option<String>>,
        }
        let p: P = decode(params)?;
        let home = scope::home().ok_or(Error::Unavailable)?;
        let Some(command) = self.mcp_path() else {
            return Ok(json!({"available": false, "clients": []}));
        };
        let location = self.profiles.location();
        let path = |p: &std::path::Path| p.to_string_lossy().into_owned();
        let launch = mcp_config::Launch {
            command: path(&command),
            args: vec![
                "--runtime-dir".into(),
                path(&location.runtime_dir),
                "--endpoint".into(),
                location.endpoint.clone(),
            ],
            cwd: None,
        };
        match (method, p.client, p.enabled) {
            ("integration.mcp", None, None) if p.expected_sha256.is_none() => {
                let mut clients = Vec::new();
                for client in AGENTS {
                    if mcp_config::project_local(client) {
                        if let Some(project) = p.project.as_deref() {
                            let repository = self.profiles.project_repository(project)?;
                            let launch = mcp_config::Launch {
                                cwd: Some(repository.path().to_string_lossy().into_owned()),
                                ..launch.clone()
                            };
                            clients.push(mcp_config::project_status(
                                &home,
                                &repository,
                                mcp_config::ProjectTarget { client, project },
                                &launch,
                            )?);
                        } else {
                            clients.push(json!({
                                "client": client,
                                "project": null,
                                "file": mcp_config::PROJECT_FILE,
                                "server": mcp_config::SERVER,
                                "exists": false,
                                "sha256": null,
                                "malformed": false,
                                "installed": false,
                                "current": false,
                                "broken": false,
                                "legacy": 0,
                                "needs_project": true,
                                "legacy_users": {},
                            }));
                        }
                    } else {
                        clients.push(mcp_config::status(&home, client, &launch)?);
                    }
                }
                Ok(json!({"available": true, "clients": clients}))
            }
            ("integration.mcp.apply", Some(client), Some(enabled)) => {
                if p.expected_sha256
                    .as_ref()
                    .is_some_and(|d| d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()))
                {
                    return Err(Error::InvalidRequest);
                }
                if p.legacy_expected_sha256.iter().any(|(name, digest)| {
                    !matches!(name.as_str(), "qoder" | "qoder_cn")
                        || digest.as_ref().is_some_and(|d| {
                            d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit())
                        })
                }) {
                    return Err(Error::InvalidRequest);
                }
                if mcp_config::project_local(client) {
                    let project = p.project.as_deref().ok_or(Error::InvalidRequest)?;
                    let repository = self.profiles.project_repository(project)?;
                    let launch = mcp_config::Launch {
                        cwd: Some(repository.path().to_string_lossy().into_owned()),
                        ..launch
                    };
                    mcp_config::project_apply(
                        &home,
                        &repository,
                        mcp_config::ProjectTarget { client, project },
                        &launch,
                        enabled,
                        p.expected_sha256.as_deref(),
                        &p.legacy_expected_sha256,
                        &|old: &str| {
                            self.profiles
                                .write_backup(&mcp_config::backup_name(project), old)
                        },
                    )
                } else {
                    mcp_config::apply(
                        &home,
                        client,
                        &launch,
                        enabled,
                        p.expected_sha256.as_deref(),
                    )
                }
            }
            _ => Err(Error::InvalidRequest),
        }
    }
    pub(crate) fn mcp_launch(
        &self,
        params: serde_json::Value,
    ) -> precept_ipc::Result<serde_json::Value> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct P {
            name: String,
        }
        let p: P = decode(params)?;
        if !self.profiles.allowed(&p.name) {
            return Err(Error::NotFound);
        }
        let location = self.profiles.location();
        let capability = location.credential_path(Some(&p.name))?;
        let executable = self.mcp_path();
        let hook = self.hook_path();
        let shared = self.profiles.shared_names().contains(&p.name);
        let repository = self.profiles.project_repository(&p.name)?;
        Ok(serde_json::json!({
            "name": p.name,
            "shared": shared,
            "executable": executable,
            "hook": hook,
            "cwd": repository.path(),
            // The one `precept` server, for every project.
            "args": [
                "--runtime-dir", location.runtime_dir,
                "--endpoint", location.endpoint,
            ],
            // What a project's hook command adds.
            "project_args": [
                "--project", p.name,
                "--capability-file", capability,
            ],
        }))
    }
}
