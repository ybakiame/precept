use super::*;
use precept_core::git_head::LinkedWorktree;

impl Service {
    /// The committed rule checks of `project` evaluated now, from the same
    /// projection agents read: `(rule key, status, passed, total)` for every
    /// rule that has checks. `None` when the project could not be read.
    pub(crate) fn rule_checks_in(
        &self,
        project: &str,
        checkout: Option<&LinkedWorktree>,
    ) -> Option<Vec<(String, String, u64, u64)>> {
        let (store, roots) = self.profiles.read().ok()?;
        let root = match checkout {
            Some(wt) => &wt.root,
            None => roots.get(project)?,
        };
        let identity = match checkout {
            Some(wt) => wt.identity.clone(),
            None => self.profiles.root_identity(project).ok()?,
        };
        let git = worktree::GitInspector::default();
        let Ok(resolver) = ContextResolver::new(project, &store, &store, &git, &FileDocuments)
        else {
            return None;
        };
        let resolver = match checkout {
            Some(wt) => resolver.with_checkout_root(wt.root.clone(), wt.identity.clone()),
            None => resolver.with_root_identity(identity),
        };
        let rules = resolver
            .with_builtins(self.profiles.builtins(project))
            .repository_check_rules(root)
            .ok()?
            .iter()
            .filter_map(|r| {
                let checks = &r["checks"];
                let total = checks["total"].as_u64()?;
                (total > 0).then(|| {
                    (
                        r["key"].as_str().unwrap_or_default().to_owned(),
                        checks["status"]
                            .as_str()
                            .unwrap_or("unavailable")
                            .to_owned(),
                        checks["passed"].as_u64().unwrap_or(0),
                        total,
                    )
                })
            })
            .collect();
        Some(rules)
    }
    pub(super) fn query(
        &self,
        authority: &precept_ipc::peer::Peer,
        request: Request,
        session: Option<&str>,
        checkout: Option<&LinkedWorktree>,
        diagnostics: &mut crate::diagnostics::Diagnostics,
    ) -> precept_ipc::Result<Value> {
        let access = authority.access();
        let params = request.params;
        if request.method == "project.mcp" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            return self.mcp_launch(params);
        }
        if request.method.starts_with("profile.")
            || matches!(
                request.method.as_str(),
                "project.check"
                    | "project.add"
                    | "project.register"
                    | "project.relocate"
                    | "project.label"
                    | "project.remove"
                    | "project.agents"
                    | "project.propose"
                    | "project.agent_maintain"
                    | "project.gate"
                    | "project.builtins"
                    | "builtins.defaults"
                    | "settings.get"
                    | "settings.agent_maintain_personal"
                    | "settings.session_caps"
            )
        {
            return self
                .profiles
                .handle(authority, &request.method, params, self, &self.evidence);
        }
        if matches!(
            request.method.as_str(),
            "memories.forgotten.restore" | "memories.forgotten.delete"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct ForgottenWrite {
                project: String,
                id: String,
            }
            let p: ForgottenWrite = decode(params)?;
            return self.profiles.write_project_sidecar(&p.project, |state| {
                if request.method == "memories.forgotten.restore" {
                    let entry = self.memory.restore_forgotten(state, &p.project, &p.id)?;
                    Ok(json!({"entry": entry.view(memory::now_ms())}))
                } else {
                    self.memory.delete_forgotten(state, &p.project, &p.id)?;
                    Ok(json!({"deleted": p.id}))
                }
            });
        }
        if request.method == "memories.forgotten.list" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct ForgottenList {
                project: String,
            }
            let p: ForgottenList = decode(params)?;
            if !self.profiles.listed(&p.project) {
                return Err(Error::NotFound);
            }
            let entries = self
                .memory
                .list_forgotten(self.profiles.state_dir(), &p.project)?;
            let now = memory::now_ms();
            return Ok(json!({
                "entries": entries.iter().map(|f| f.view(now)).collect::<Vec<_>>(),
                "retention_days": memory::FORGOTTEN_RETENTION_DAYS,
            }));
        }
        if request.method == "daemon.health" {
            // An MCP server's first health check names its client for the
            // activity log ("started"); nothing else is accepted.
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Health {
                #[serde(default)]
                #[allow(dead_code)]
                client: Option<String>,
                #[serde(default)]
                #[allow(dead_code)]
                binding_source: Option<precept_core::agents::BindingSource>,
            }
            let _: Health = decode(params)?;
            let selected = self.profiles.selected();
            if !selected && access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            let upgrade = if access == Access::Operator {
                self.profiles.upgrade_status()
            } else {
                None
            };
            let schema = if selected {
                format!(
                    "{:?}",
                    self.profiles
                        .read()?
                        .0
                        .schema()
                        .map_err(|_| Error::Unavailable)?
                )
            } else if matches!(
                upgrade,
                Some(precept_core::operator::UpgradeStatus::Upgrading { .. })
            ) {
                "Upgrading".into()
            } else {
                "Unselected".into()
            };
            let mut reply = json!({
                "api_version":precept_ipc::API_VERSION,
                "service":"preceptd",
                "version":env!("CARGO_PKG_VERSION"),
                "build":precept_core::build_identity::Build::current(),
                "schema":schema,
                "ready":true,
                "profile_selected":selected,
                "worktree_fingerprint":"on-demand-acp-worktree-v1"
            });
            if let Some(status) = upgrade {
                reply["upgrade"] = serde_json::to_value(status).map_err(|_| Error::Unavailable)?;
            }
            return Ok(reply);
        }
        // The agent activity log is the daemon's own memory: no Profile needed.
        if request.method == "activity.list" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            let p: ActivityList = decode(params)?;
            if p.project
                .as_deref()
                .is_some_and(|n| !precept_ipc::valid_project(n))
            {
                return Err(Error::InvalidRequest);
            }
            let Some(project) = p.project else {
                return Ok(self.activity.list(None, p.before));
            };
            // A project's activity is its persisted evidence chain; refused
            // handshakes (no project known) stay in memory and are merged in.
            let state = self.profiles.state_dir();
            let (entries, more) = self
                .evidence
                .list(state, &project, p.before, activity::PAGE)?;
            let chain = self.evidence.status(state, &project)?;
            let memory = self.activity.list(Some(&project), None);
            let mut events: Vec<Value> = entries
                .into_iter()
                .map(|b| {
                    json!({"id":b.seq,"at_ms":b.at_ms,"kind":b.kind,"via":b.via,"project":project,
                        "client":b.client,"session":b.session,"outcome":b.outcome,
                        "duration_ms":b.duration_ms,"counts":b.counts,"rule":b.rule,"stamp":b.stamp,
                        "binding_source":b.binding_source,"method":b.method,"build":b.build,
                        "response_bytes":b.response_bytes,"request_bytes":b.request_bytes,
                        "task_id":b.task_id,"rules_full":b.rules_full,"rules_omitted":b.rules_omitted})
                })
                .collect();
            if p.before.is_none() {
                events.extend(
                    memory["events"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|e| e["project"].is_null())
                        .take(20)
                        .cloned(),
                );
                events.sort_by_key(|e| std::cmp::Reverse(e["at_ms"].as_u64().unwrap_or(0)));
            }
            return Ok(json!({
                "daemon_started_ms": memory["daemon_started_ms"],
                "events": events,
                "more": more,
                "chain": chain,
            }));
        }
        if request.method == "activity.stats" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            let p: ActivityStats = decode(params)?;
            if !precept_ipc::valid_project(&p.project) {
                return Err(Error::InvalidRequest);
            }
            let since_ms = p.since_ms.unwrap_or(0);
            let state = self.profiles.state_dir();
            let evidence = self.evidence.stats(state, &p.project, since_ms)?;
            let session_activity = self.sessions.activity_stats(
                state,
                &p.project,
                since_ms,
                &evidence.activity_by_task,
                &evidence.activity_by_session,
            )?;
            let error_rate_bps = if evidence.calls == 0 {
                0
            } else {
                ((u128::from(evidence.errors) * 10_000) / u128::from(evidence.calls)) as u64
            };
            return Ok(json!({
                "project": p.project,
                "since_ms": p.since_ms,
                "totals": {
                    "calls": evidence.calls,
                    "ok": evidence.ok,
                    "errors": evidence.errors,
                    "error_rate_bps": error_rate_bps,
                    "response_bytes": evidence.response_bytes,
                    "request_bytes": evidence.request_bytes,
                    "context_bytes": evidence.context_bytes,
                    "session_bytes": evidence.session_bytes,
                    "memory_bytes": evidence.memory_bytes,
                    "rules_full": evidence.rules_full,
                    "rules_omitted": evidence.rules_omitted,
                },
                "diagnostics": evidence.diagnostics,
                "starts_with_context": evidence.starts_with_context,
                "by_build": evidence.by_build,
                "by_method": evidence.by_method,
                "by_client": evidence.by_client,
                "avoidable_calls": evidence.avoidable_calls,
                "workloads": session_activity.workloads,
                "task_history": session_activity.history,
                "memory_reuse": self.memory.reuse_stats(state, &p.project, since_ms).ok(),
                "memory_reads": evidence.memory_reads,
                "coverage": {
                    "sessions_with_model": session_activity.coverage.sessions_with_model,
                    "multi_model_tasks": session_activity.coverage.multi_model_tasks,
                    "multi_client_tasks": session_activity.coverage.multi_client_tasks,
                    "model_switches": session_activity.coverage.model_switches,
                    "delegated_sessions": session_activity.coverage.delegated_sessions,
                    "inclusive_reports": session_activity.coverage.inclusive_reports,
                    "sessions_with_token_pair": session_activity.coverage.sessions_with_token_pair,
                    "sessions_with_cost": session_activity.coverage.sessions_with_cost,
                    "decisions": session_activity.coverage.decisions,
                    "decisions_with_reason": session_activity.coverage.decisions_with_reason,
                    "total_sessions": session_activity.coverage.total_sessions,
                    "sessions_with_client_usage": session_activity.coverage.sessions_with_client_usage,
                    "sessions_linked_to_task": session_activity.coverage.sessions_linked_to_task,
                    "total_events": evidence.calls,
                    "events_with_response_bytes": evidence.events_with_response_bytes,
                    "events_with_request_bytes": evidence.events_with_request_bytes,
                },
            }));
        }
        // The AGENTS.md pointer and the Git exclude block of a served project:
        // status, and an explicit add/remove guarded by the previewed digest.
        if matches!(
            request.method.as_str(),
            "integration.pointer"
                | "integration.pointer.apply"
                | "integration.exclude"
                | "integration.exclude.apply"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Pointer {
                project: String,
                #[serde(default)]
                enabled: Option<bool>,
                #[serde(default)]
                expected_sha256: Option<String>,
            }
            let p: Pointer = decode(params)?;
            if !self.profiles.allowed(&p.project) {
                return Err(Error::NotFound);
            }
            let repository = self.profiles.repository(&p.project)?;
            if p.expected_sha256
                .as_ref()
                .is_some_and(|d| d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(Error::InvalidRequest);
            }
            let expected = p.expected_sha256.as_deref();
            return match (request.method.as_str(), p.enabled) {
                ("integration.pointer", None) if expected.is_none() => {
                    integration::status(&repository)
                }
                ("integration.pointer.apply", Some(enabled)) => {
                    integration::apply(&repository, enabled, expected)
                }
                ("integration.exclude", None) if expected.is_none() => {
                    integration::exclude_status(&repository)
                }
                ("integration.exclude.apply", Some(enabled)) => {
                    integration::exclude_apply(&repository, enabled, expected)
                }
                _ => Err(Error::InvalidRequest),
            };
        }
        if request.method == "rules.lint" {
            return rule_lint::report(access, params, &self.profiles);
        }
        // A confirmed project convention written as a repository rule file:
        // a preview, then an explicit write guarded by the previewed digest.
        if matches!(
            request.method.as_str(),
            "rules.export" | "rules.export.apply"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Export {
                project: String,
                id: u64,
                #[serde(default)]
                enabled: Option<bool>,
                #[serde(default)]
                expected_sha256: Option<String>,
            }
            let p: Export = decode(params)?;
            if !self.profiles.allowed(&p.project) {
                return Err(Error::NotFound);
            }
            let (store, roots) = self.profiles.read()?;
            let repository = self.profiles.repository(&p.project)?;
            if roots.get(&p.project).map(|root| root.as_os_str())
                != Some(repository.path().as_os_str())
            {
                return Err(Error::UnsafeRuntime);
            }
            let prefs = precept_core::PreferenceRepository::preferences(&store, &p.project)
                .map_err(|_| Error::Unavailable)?;
            let convention = rule_export::convention(prefs, &p.project, p.id)?;
            if p.expected_sha256
                .as_ref()
                .is_some_and(|d| d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(Error::InvalidRequest);
            }
            return match (request.method.as_str(), p.enabled) {
                ("rules.export", None) if p.expected_sha256.is_none() => {
                    rule_export::preview(&repository, &convention)
                }
                ("rules.export.apply", Some(enabled)) => rule_export::apply(
                    &repository,
                    &convention,
                    enabled,
                    p.expected_sha256.as_deref(),
                ),
                _ => Err(Error::InvalidRequest),
            };
        }
        // A built-in rule written as a repository rule file: a preview, then
        // an explicit write guarded by the previewed digest.
        if matches!(
            request.method.as_str(),
            "rules.builtin.export" | "rules.builtin.export.apply"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct ExportBuiltin {
                project: String,
                id: String,
                #[serde(default)]
                enabled: Option<bool>,
                #[serde(default)]
                expected_sha256: Option<String>,
            }
            let p: ExportBuiltin = decode(params)?;
            if !self.profiles.allowed(&p.project) {
                return Err(Error::NotFound);
            }
            let builtin = precept_core::builtins::get(&p.id).ok_or(Error::NotFound)?;
            let (_, roots) = self.profiles.read()?;
            let repository = self.profiles.repository(&p.project)?;
            if roots.get(&p.project).map(|root| root.as_os_str())
                != Some(repository.path().as_os_str())
            {
                return Err(Error::UnsafeRuntime);
            }
            if p.expected_sha256
                .as_ref()
                .is_some_and(|d| d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(Error::InvalidRequest);
            }
            return match (request.method.as_str(), p.enabled) {
                ("rules.builtin.export", None) if p.expected_sha256.is_none() => {
                    rule_export::preview_builtin(&repository, builtin)
                }
                ("rules.builtin.export.apply", Some(enabled)) => rule_export::apply_builtin(
                    &repository,
                    builtin,
                    enabled,
                    p.expected_sha256.as_deref(),
                ),
                _ => Err(Error::InvalidRequest),
            };
        }
        // An operator-authored repository rule file: validate, preview, then
        // apply an explicit write guarded by the previewed digest.
        if matches!(
            request.method.as_str(),
            "rules.author.preview" | "rules.author.apply"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct AuthorParams {
                project: String,
                id: String,
                key: String,
                #[serde(default)]
                title: Option<String>,
                #[serde(default)]
                enforcement: precept_core::operator::Enforcement,
                #[serde(default)]
                priority: i64,
                #[serde(default)]
                tags: Vec<String>,
                #[serde(default)]
                applies_to: precept_core::operator::AppliesTo,
                #[serde(default)]
                shell_deny: Vec<String>,
                #[serde(default)]
                write_paths: Vec<String>,
                body: String,
                #[serde(default)]
                enabled: Option<bool>,
                #[serde(default)]
                expected_sha256: Option<String>,
            }
            let p: AuthorParams = decode(params)?;
            if !self.profiles.allowed(&p.project) {
                return Err(Error::NotFound);
            }
            let (_, roots) = self.profiles.read()?;
            let repository = self.profiles.repository(&p.project)?;
            if roots.get(&p.project).map(|root| root.as_os_str())
                != Some(repository.path().as_os_str())
            {
                return Err(Error::UnsafeRuntime);
            }
            if p.expected_sha256
                .as_ref()
                .is_some_and(|d| d.len() != 64 || !d.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                return Err(Error::InvalidRequest);
            }
            let draft = rule_export::AuthorDraft {
                id: p.id,
                key: p.key,
                title: p.title,
                enforcement: p.enforcement,
                priority: p.priority,
                tags: p.tags,
                applies_to: p.applies_to,
                shell_deny: p.shell_deny,
                write_paths: p.write_paths,
                body: p.body,
            };
            return match (request.method.as_str(), p.enabled) {
                ("rules.author.preview", None) if p.expected_sha256.is_none() => {
                    rule_export::preview_author(&repository, draft)
                }
                ("rules.author.apply", Some(enabled)) => rule_export::apply_author(
                    &repository,
                    draft,
                    enabled,
                    p.expected_sha256.as_deref(),
                ),
                _ => Err(Error::InvalidRequest),
            };
        }
        if matches!(
            request.method.as_str(),
            "integration.hooks" | "integration.hooks.apply"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            return self.hooks(&request.method, params);
        }
        // What the registered project's known agent rule files would suggest:
        // a bounded read in the served root; nothing is written here.
        if request.method == "import.scan" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                project: String,
            }
            let p: P = decode(params)?;
            if !self.profiles.allowed(&p.project) {
                return Err(Error::NotFound);
            }
            let (store, roots) = self.profiles.read()?;
            let root = roots.get(&p.project).ok_or(Error::NotFound)?;
            let identity = self.profiles.root_identity(&p.project)?;
            let (candidates, skipped) =
                importer::scan_expected(root, &identity).ok_or(Error::UnsafeRuntime)?;
            let candidates: Vec<Value> = candidates
                .into_iter()
                .map(|c| {
                    // AGENTS.md sections are this project's conventions.
                    let scope = Scope::Project {
                        name: p.project.clone(),
                    };
                    // Already in the Profile (suggested or confirmed) as is.
                    let exists = store
                        .agent_suggestion_state(&scope, &c.key, &c.value)
                        .map(|(duplicate, _)| duplicate)
                        .unwrap_or(false);
                    let mut v = serde_json::to_value(&c).unwrap_or(Value::Null);
                    v["scope"] = serde_json::to_value(&scope).unwrap_or(Value::Null);
                    v["exists"] = json!(exists);
                    v
                })
                .collect();
            let reply = json!({"candidates": candidates, "skipped": skipped});
            if !serde_json::to_vec(&reply)
                .is_ok_and(|bytes| bytes.len() <= precept_core::import::MAX_REPLY_BYTES)
            {
                return Err(Error::Unavailable);
            }
            return Ok(reply);
        }
        // Every outdated Precept entry (a moved installation), previewed,
        // then rewritten in one write per file.
        if matches!(
            request.method.as_str(),
            "integration.refresh" | "integration.refresh.apply"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            return self.refresh(&request.method, params);
        }
        if matches!(
            request.method.as_str(),
            "integration.mcp" | "integration.mcp.apply"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            return self.mcp_entries(&request.method, params);
        }
        // The daemon's own project set needs no Profile: an operator connecting
        // before creating or selecting one must still get a successful read.
        // Assess: the project's achieved levels by commit (operator, read).
        if request.method == "assess.get" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                project: String,
            }
            let p: P = decode(params)?;
            if !self.profiles.listed(&p.project) {
                return Err(Error::NotFound);
            }
            return crate::assess::build(self, &p.project);
        }
        if request.method == "project.list" {
            let _: Empty = decode(params)?;
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            return Ok(self.profiles.list());
        }
        // Work sessions: an agent records its own goal and work state (needs
        // the operator's permission for agent writes); the operator lists and
        // deletes them.
        if matches!(
            request.method.as_str(),
            "session.start" | "session.get" | "session.update" | "session.close"
        ) {
            return sessions::api::handle(
                self,
                authority,
                &request.method,
                params,
                checkout,
                diagnostics,
            );
        }
        // Project memory: agents write and recall their own notes (with the
        // operator's permission for agent writes); the operator reads, edits,
        // pins, deletes, restores and clears them.
        if request.method.starts_with("memory.") {
            let Access::Agent { project } = access else {
                return Err(Error::Unauthorized);
            };
            let state = self.profiles.state_dir();
            if request.method == "memory.index" {
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct Index {
                    #[serde(rename = "client")]
                    _client: Option<String>,
                }
                let _: Index = decode(params)?;
                self.profiles.repository(&project)?;
                return Ok(json!({"entries": self.memory.index(state, &project)?}));
            }
            if !self.profiles.can_propose(&project) {
                return Err(Error::Unauthorized);
            }
            let origin = session
                .and_then(|id| self.sessions.get(state, &project, id).ok())
                .map(|s| memory::Origin {
                    session: Some(s.id),
                    task_id: activity::task_id(&s.task_id),
                })
                .unwrap_or_default();
            diagnostics.memory_origin = Some(origin.clone());
            if request.method == "memory.reaffirm" {
                let mut report: memory::Report = decode(params)?;
                report.validate()?;
                let used = report.use_only;
                let stamp = if used {
                    crate::stamp::Stamp::default()
                } else {
                    let stamp = crate::stamp::Stamp::measured(
                        &self.profiles,
                        &project,
                        checkout,
                        diagnostics,
                    );
                    let branch = match checkout {
                        Some(wt) => wt.branch.clone().filter(|b| !b.is_empty()),
                        None => stamp.head.as_deref().and_then(|head| {
                            precept_core::git_head::branch_at(
                                &self.profiles.repository(&project).ok()?,
                                head,
                            )
                        }),
                    };
                    report.checkout = Some(memory::Checkout {
                        branch,
                        linked: checkout.is_some(),
                        revision_supplied: true,
                    });
                    stamp
                };
                let entry = self
                    .memory
                    .report(state, &project, report, &stamp, &origin)?;
                let entry = if used {
                    entry
                } else {
                    self.promote(&project, entry)
                };
                return Ok(json!({"entry":entry.agent_view(memory::now_ms()),"use_only":used}));
            }
            if request.method == "memory.dispute" {
                let p: memory::Challenge = decode(params)?;
                let by = p.client.as_deref().and_then(activity::client_label);
                let entry = self.memory.dispute(state, &project, p, by, &origin)?;
                return Ok(json!({"entry": entry.agent_view(memory::now_ms())}));
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                #[serde(default)]
                kind: Option<memory::Kind>,
                #[serde(default)]
                title: Option<String>,
                #[serde(default)]
                body: Option<String>,
                #[serde(default)]
                id: Option<String>,
                #[serde(default)]
                query: Option<String>,
                #[serde(default)]
                limit: Option<usize>,
                #[serde(default)]
                index: Option<bool>,
                #[serde(default)]
                mine: Option<bool>,
                #[serde(default)]
                since_ms: Option<u64>,
                #[serde(default)]
                upkeep: Option<bool>,
                #[serde(default)]
                client: Option<String>,
                #[serde(default)]
                resolves: Option<String>,
                #[serde(default)]
                replaces: Option<String>,
            }
            let p: P = decode(params)?;
            let now = memory::now_ms();
            if (p.resolves.is_some() || p.replaces.is_some()) && request.method != "memory.remember"
            {
                return Err(Error::InvalidRequest);
            }
            if (p.mine.is_some() || p.since_ms.is_some() || p.upkeep.is_some())
                && request.method != "memory.recall"
            {
                return Err(Error::InvalidRequest);
            }
            return match request.method.as_str() {
                "memory.remember" => {
                    let (kind, title, body) = match (p.kind, p.title, p.body) {
                        (Some(k), Some(t), Some(b)) => (k, t, b),
                        _ => return Err(Error::InvalidRequest),
                    };
                    let by = p.client.as_deref().and_then(activity::client_label);
                    let stamp = crate::stamp::Stamp::now_in(&self.profiles, &project, checkout);
                    let (entry, what) = self.memory.remember_linked(
                        state,
                        &project,
                        kind,
                        &title,
                        &body,
                        by,
                        &origin,
                        &stamp,
                        p.resolves.as_deref(),
                        p.replaces.as_deref(),
                    )?;
                    let entry = if what == memory::Remembered::Unchanged {
                        entry
                    } else {
                        self.promote(&project, entry)
                    };
                    Ok(json!({"status": what.as_str(), "entry": entry.agent_view(now)}))
                }
                "memory.forget" => {
                    let id = p.id.ok_or(Error::InvalidRequest)?;
                    let by = p.client.as_deref().and_then(activity::client_label);
                    self.memory.forget_by(state, &project, &id, true, by)?;
                    Ok(json!({
                        "forgotten": id,
                        "recoverable_days": memory::FORGOTTEN_RETENTION_DAYS,
                    }))
                }
                "memory.recall" => {
                    use crate::diagnostics::RecallResults;
                    let caller = p.client.as_deref().and_then(activity::client_label);
                    let mine = p.mine.unwrap_or(false).then_some(caller.as_deref());
                    if p.upkeep.unwrap_or(false) {
                        if p.query.is_some() || p.index.unwrap_or(false) {
                            return Err(Error::InvalidRequest);
                        }
                        let entries = self.memory.upkeep(
                            state,
                            &project,
                            session,
                            p.kind,
                            mine,
                            p.since_ms,
                            p.limit.unwrap_or(50),
                        )?;
                        diagnostics.recall = Some(RecallResults::Upkeep(entries.len()));
                        return Ok(json!({"entries": entries, "upkeep": true}));
                    }
                    let entries = self.memory.recall_filtered(
                        state,
                        &project,
                        p.query.as_deref(),
                        p.kind,
                        mine,
                        p.since_ms,
                        p.limit,
                        p.index.unwrap_or(false),
                        &origin,
                    )?;
                    if p.index.unwrap_or(false) {
                        diagnostics.recall = Some(RecallResults::Index(entries.len()));
                        let lines: Vec<_> = entries
                            .iter()
                            .map(|e| {
                                let mut line = json!({
                                    "id": e.id, "revision":e.revision,"kind": e.kind, "title": e.title,
                                    "weight": (e.weight(now) * 10.0).round() / 10.0,
                                    "confirmations": e.confirmations, "recalls": e.recalls,
                                });
                                if let Some(scope) = &e.scope { line["scope"] = json!(scope); }
                                if let Some(lesson) = &e.resolved_by {
                                    line["resolved_by"] = json!(lesson);
                                }
                                line
                            })
                            .collect();
                        Ok(json!({"entries": lines, "index": true}))
                    } else {
                        diagnostics.recall = Some(RecallResults::Bodies(entries.len()));
                        Ok(
                            json!({"entries": entries.iter().map(|e| e.agent_view(now)).collect::<Vec<_>>()}),
                        )
                    }
                }
                "memory.get" => {
                    let id = p.id.ok_or(Error::InvalidRequest)?;
                    let entry = self.memory.fetch(state, &project, &id, &origin)?;
                    Ok(json!({"entry": entry.agent_view(now)}))
                }
                _ => Err(Error::Unsupported),
            };
        }
        if request.method.starts_with("memories.") {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct P {
                project: String,
                #[serde(default)]
                id: Option<String>,
                #[serde(default)]
                title: Option<String>,
                #[serde(default)]
                body: Option<String>,
                #[serde(default)]
                pinned: Option<bool>,
                #[serde(default)]
                index: Option<usize>,
                #[serde(default)]
                ids: Option<Vec<String>>,
                #[serde(default)]
                entries: Option<Vec<ImportedNote>>,
            }
            /// A note carried by a Profile export.
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct ImportedNote {
                kind: memory::Kind,
                title: String,
                body: String,
                #[serde(default)]
                pinned: bool,
            }
            let p: P = decode(params)?;
            if !precept_ipc::valid_project(&p.project) || !self.profiles.listed(&p.project) {
                return Err(Error::NotFound);
            }
            let state = self.profiles.state_dir();
            let now = memory::now_ms();
            let id = || p.id.clone().ok_or(Error::InvalidRequest);
            let stamp = crate::stamp::Stamp::now(&self.profiles, &p.project);
            return match request.method.as_str() {
                "memories.list" => {
                    let entries = self.memory.list(state, &p.project)?;
                    Ok(json!({"entries": entries.iter().map(|e| e.view(now)).collect::<Vec<_>>()}))
                }
                "memories.edit" => Ok(json!({"entry": self
                    .memory
                    .edit(
                        state,
                        &p.project,
                        &id()?,
                        p.title.as_deref(),
                        p.body.as_deref(),
                        p.pinned,
                        &stamp
                    )?
                    .view(now)})),
                "memories.restore" => Ok(json!({"entry": self
                    .memory
                    .restore(
                        state,
                        &p.project,
                        &id()?,
                        p.index,
                        &stamp
                    )?
                    .view(now)})),
                "memories.delete" => {
                    let id = id()?;
                    self.memory.forget_by(state, &p.project, &id, false, None)?;
                    Ok(json!({"deleted": id}))
                }
                "memories.delete_batch" => {
                    let ids = p.ids.ok_or(Error::InvalidRequest)?;
                    let deleted = self.memory.forget_batch(state, &p.project, &ids)?;
                    Ok(json!({"deleted": deleted}))
                }
                "memories.clear" => Ok(json!({"cleared": self.memory.clear(state, &p.project)?})),
                // Notes from a Profile export: each kept as `remember` would
                // (the same kind and title updates that note), pins kept.
                "memories.import" => {
                    let entries = p.entries.ok_or(Error::InvalidRequest)?;
                    if entries.len() > memory::MAX_ENTRIES {
                        return Err(Error::InvalidRequest);
                    }
                    let mut counts = serde_json::Map::new();
                    for e in entries {
                        let (entry, what) = self.memory.remember(
                            state,
                            &p.project,
                            e.kind,
                            &e.title,
                            &e.body,
                            Some("import".into()),
                            None,
                            &stamp,
                        )?;
                        if e.pinned && !entry.pinned {
                            self.memory.edit(
                                state,
                                &p.project,
                                &entry.id,
                                None,
                                None,
                                Some(true),
                                &stamp,
                            )?;
                        }
                        let n = counts.entry(what.as_str()).or_insert(json!(0));
                        *n = json!(n.as_u64().unwrap_or(0) + 1);
                    }
                    Ok(Value::Object(counts))
                }
                _ => Err(Error::Unsupported),
            };
        }
        if matches!(
            request.method.as_str(),
            "sessions.list"
                | "sessions.decisions"
                | "sessions.history"
                | "sessions.abandon"
                | "sessions.delete"
        ) {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            return sessions::api::handle_operator(self, &request.method, params);
        }
        if request.method == "project.capabilities" {
            let Access::Agent { project } = access else {
                return Err(Error::Unauthorized);
            };
            let _: Empty = decode(params)?;
            return Ok(json!({"propose": self.profiles.can_propose(&project)}));
        }
        // Where an agent capability's own project lives: precept-mcp asks
        // each published capability to find the one for its session's folder.
        // Whether a path lies in this project's main checkout or a verified
        // linked Git worktree of it. Verified strictly from this project's own
        // `.git/worktrees` registry and bidirectional `.git` check.
        if request.method == "project.worktree" {
            let Access::Agent { project } = access else {
                return Err(Error::Unauthorized);
            };
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct WorktreeParams {
                path: PathBuf,
                #[serde(default)]
                #[allow(dead_code)]
                client: Option<String>,
            }
            let p: WorktreeParams = decode(params)?;
            let Some(candidate) = precept_core::git_head::canonical_candidate(&p.path) else {
                return Ok(json!({"served": false}));
            };
            let main = self.profiles.repository(&project)?;
            // Check linked worktrees first so worktrees nested inside the main
            // checkout (e.g. `.claude/worktrees/<name>`) resolve as worktrees.
            if let Some(wt) = self.profiles.resolve_worktree(&project, &candidate)?
                && let Some(depth) = precept_core::git_head::checkout_depth(&wt.root, &candidate)
            {
                return Ok(json!({
                    "served": true,
                    "kind": "worktree",
                    "project": project,
                    "root_depth": depth,
                    "worktree": {"folder": wt.folder, "branch": wt.branch},
                }));
            }
            if let Some(depth) = precept_core::git_head::checkout_depth(main.path(), &candidate) {
                return Ok(json!({
                    "served": true,
                    "kind": "main",
                    "project": project,
                    "root_depth": depth,
                }));
            }
            return Ok(json!({"served": false, "project": project}));
        }
        // The pre-tool gate: a harness hook asks whether a tool call breaks a
        // committed hard rule's guard. Off unless the operator turned it on.
        if request.method == "gate.check" {
            let Access::Agent { project } = access else {
                return Err(Error::Unauthorized);
            };
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Gate {
                tool: String,
                #[serde(default)]
                command: Option<String>,
                #[serde(default)]
                paths: Vec<String>,
                #[serde(default)]
                client: Option<String>,
            }
            let g: Gate = decode(params)?;
            let _ = g.client;
            use precept_core::contracts::gate::{ToolCall, check, check_builtins};
            let call = match (g.tool.as_str(), g.command) {
                ("shell", Some(c)) if g.paths.is_empty() => ToolCall::Shell(c),
                ("write", None) => ToolCall::Write(g.paths),
                _ => return Err(Error::InvalidRequest),
            };
            if !call.valid() {
                return Err(Error::InvalidRequest);
            }
            if !self.profiles.gated(&project) {
                return Ok(json!({"decision":"allow","gate":"off"}));
            }
            let (_, roots) = self.profiles.read()?;
            let root = match checkout {
                Some(wt) => wt.root.clone(),
                None => roots.get(&project).ok_or(Error::NotFound)?.clone(),
            };
            let bound = precept_core::Project {
                name: project.clone(),
                root: root.clone(),
            };
            let snapshot = self
                .profiles
                .snapshot_for(&project, checkout)?
                .with_reviewed(precept_core::WorktreeInspector::reviewed(
                    &worktree::GitInspector::default(),
                    &bound,
                    precept_core::contracts::DIR,
                ));
            let denial = check(&snapshot, &call)
                .or_else(|| check_builtins(&self.profiles.builtins(&project), &snapshot, &call));
            return Ok(match denial {
                Some(d) => {
                    // This denial and the earlier ones of the same rule in
                    // the last day: a repeat tells the agent to stop trying
                    // variations.
                    let earlier = self
                        .evidence
                        .denials(
                            self.profiles.state_dir(),
                            &project,
                            activity::now().saturating_sub(REPEAT_WINDOW_MS),
                        )
                        .unwrap_or_default()
                        .into_iter()
                        .find(|x| x.rule == d.key)
                        .map_or(0, |x| x.count);
                    let repeat = earlier + 1;
                    let mut reason = d.reason.clone();
                    if repeat >= 2 {
                        reason.push_str(&format!(
                            "\n\nThis rule has now blocked {repeat} tool calls in this project in the last 24 hours. Do not retry variations of the same call: follow the rule, or stop and ask the developer."
                        ));
                    }
                    json!({"decision":"deny","reason":reason,"repeat":repeat,
                        "rule":{"id":d.id,"key":d.key,"file":d.file}})
                }
                None => json!({"decision":"allow","gate":"on"}),
            });
        }
        // Claims of committed rules about files an agent reads that do not
        // hold now: the read hook warns that such a document may be stale.
        if request.method == "doc.check" {
            let Access::Agent { project } = access else {
                return Err(Error::Unauthorized);
            };
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Doc {
                paths: Vec<String>,
                #[serde(default)]
                client: Option<String>,
            }
            let d: Doc = decode(params)?;
            let _ = d.client;
            if d.paths.is_empty()
                || d.paths.len() > 32
                || d.paths.iter().any(|p| {
                    p.is_empty()
                        || p.len() > 512
                        || p.starts_with('/')
                        || p.split('/').any(|c| c == ".." || c.is_empty())
                })
            {
                return Err(Error::InvalidRequest);
            }
            let (_, roots) = self.profiles.read()?;
            let root = match checkout {
                Some(wt) => wt.root.clone(),
                None => roots.get(&project).ok_or(Error::NotFound)?.clone(),
            };
            let bound = precept_core::Project {
                name: project.clone(),
                root: root.clone(),
            };
            let snapshot = self
                .profiles
                .snapshot_for(&project, checkout)?
                .with_reviewed(precept_core::WorktreeInspector::reviewed(
                    &worktree::GitInspector::default(),
                    &bound,
                    precept_core::contracts::DIR,
                ));
            let stale = precept_core::contracts::gate::stale(&snapshot, &d.paths);
            return Ok(json!({"stale": stale}));
        }
        if request.method == "preference.suggest" {
            let Access::Agent { project } = access else {
                return Err(Error::Unauthorized);
            };
            let p: AgentSuggest = decode(params)?;
            let scope = match p.scope.as_str() {
                "project" => Scope::Project {
                    name: project.clone(),
                },
                "personal" => Scope::Global,
                _ => return Err(Error::InvalidRequest),
            };
            // An update of a confirmed rule keeps that rule's key, and its tags
            // and options unless the agent names new ones.
            let target = match p.replaces {
                None => None,
                Some(id) if id > 0 => Some(self.profiles.confirmed_record(&project, &scope, id)?),
                Some(_) => return Err(Error::InvalidRequest),
            };
            let key = target.as_ref().map_or(p.key, |t| t.key.clone());
            // Every record carries a tag; an untagged suggestion is filed under `agent`.
            let tags = match (&target, p.tags.is_empty()) {
                (Some(t), true) => t.tags.clone(),
                (None, true) => vec!["agent".to_owned()],
                _ => p.tags,
            };
            let tags = precept_ipc::operator::canonical_tags(&tags).ok_or(Error::InvalidRequest)?;
            let enforcement = match p.enforcement.as_deref() {
                None => target
                    .as_ref()
                    .map(|t| t.rule.enforcement)
                    .unwrap_or_default(),
                Some(e) => {
                    precept_core::operator::Enforcement::parse(e).ok_or(Error::InvalidRequest)?
                }
            };
            let applies_to = match &target {
                Some(t) if p.applies_to.is_empty() => t.rule.applies_to.clone(),
                _ => p.applies_to.canonical().ok_or(Error::InvalidRequest)?,
            };
            let rule = precept_core::operator::RuleOptions {
                applies_to,
                priority: target.as_ref().map_or(0, |t| t.rule.priority),
                enforcement,
            };
            if !rule.valid() {
                return Err(Error::InvalidRequest);
            }
            let agent_label = p
                .client
                .as_deref()
                .and_then(activity::client_label)
                .unwrap_or_else(|| "unknown".to_owned());
            return self.profiles.agent_suggest(
                &project,
                scope,
                key,
                p.value,
                tags,
                rule,
                true,
                agent_label,
                session.map(str::to_owned),
                target.is_some(),
            );
        }
        let (store, roots) = self.profiles.read()?;
        if request.method == "context.resolve" {
            // How every key resolves for the project (operator only): the
            // same projection agents receive, without a request's selector.
            let Access::Operator = access else {
                return Err(Error::Unsupported);
            };
            let p: OperatorResolve = decode(params)?;
            if !self.profiles.allowed(&p.project) {
                return Err(Error::Unauthorized);
            }
            let root = store
                .read_project(&p.project)
                .ok()
                .and_then(|r| r.root.canonicalize().ok());
            if root.as_ref() != roots.get(&p.project) {
                return Err(Error::UnsafeRuntime);
            }
            return ContextResolver::new(
                &p.project,
                &store,
                &store,
                &worktree::GitInspector::default(),
                &FileDocuments,
            )
            .map_err(|_| Error::NotFound)?
            .with_root_identity(self.profiles.root_identity(&p.project)?)
            .with_builtins(self.profiles.builtins(&p.project))
            .resolve()
            .map_err(|_| Error::Unavailable);
        }
        let agent_context = matches!(&access, Access::Agent { .. });
        let explaining = request.method == "context.explain";
        let (project, include, compact, selector, key, conversation) =
            match (request.method.as_str(), access) {
                ("context.get" | "context.explain", Access::Operator) => {
                    let p: OperatorContext = decode(params)?;
                    (
                        p.project,
                        p.include_documents,
                        p.compact,
                        p.selector,
                        p.key,
                        None,
                    )
                }
                ("context.get" | "context.explain", Access::Agent { project }) => {
                    let p: AgentContext = decode(params)?;
                    if p.conversation
                        .as_ref()
                        .is_some_and(|c| c.chars().count() > 128 || c.chars().any(char::is_control))
                    {
                        return Err(Error::InvalidRequest);
                    }
                    (
                        project,
                        p.include_documents,
                        p.compact,
                        p.selector,
                        p.key,
                        p.conversation,
                    )
                }
                _ => return Err(Error::Unsupported),
            };
        if !self.profiles.allowed(&project) {
            return Err(Error::Unauthorized);
        }
        selector.validate().map_err(|_| Error::InvalidRequest)?;
        if explaining != key.is_some() || (explaining && (include || compact)) {
            return Err(Error::InvalidRequest);
        }
        let root = store
            .read_project(&project)
            .ok()
            .and_then(|p| p.root.canonicalize().ok());
        if root.as_ref() != roots.get(&project) {
            return Err(Error::UnsafeRuntime);
        }
        let git = worktree::GitInspector::default();
        let resolver = ContextResolver::new(&project, &store, &store, &git, &FileDocuments)
            .map_err(|_| Error::NotFound)?;
        let resolver = match checkout {
            Some(wt) => resolver.with_checkout_root(wt.root.clone(), wt.identity.clone()),
            None => resolver.with_root_identity(self.profiles.root_identity(&project)?),
        }
        .with_builtins(self.profiles.builtins(&project));
        let result = if let Some(key) = key {
            // Why each rule of the key reaches this request or not; the same
            // projection agents receive.
            return resolver.explain(&key, &selector).map_err(|e| match e {
                precept_core::Error::InvalidArguments => Error::InvalidRequest,
                _ => Error::Unavailable,
            });
        } else {
            let prepared = resolver
                .prepare_context_compact(include, &selector, compact)
                .map_err(|_| Error::Unavailable)?;
            #[cfg(test)]
            process_tests::before_context_finish();
            // Recheck the selected/authorized root (and linked worktree, if any)
            // after assembly, then let the core re-read the bounded source.
            let current = store
                .read_project(&project)
                .ok()
                .and_then(|p| p.root.canonicalize().ok());
            if current.as_ref() != roots.get(&project) {
                return Err(Error::UnsafeRuntime);
            }
            if let Some(wt) = checkout {
                let verified = self
                    .profiles
                    .resolve_worktree(&project, &wt.root)?
                    .ok_or(Error::ScopeMismatch)?;
                if verified.root != wt.root || verified.identity != wt.identity {
                    return Err(Error::ScopeMismatch);
                }
                prepared.finish(&verified.root)
            } else {
                prepared.finish(current.as_ref().ok_or(Error::UnsafeRuntime)?)
            }
        };
        let mut result = result.map_err(|e| match e {
            precept_core::Error::UnknownProject => Error::NotFound,
            _ => Error::Unavailable,
        })?;
        // Context carries the project's recent work sessions: where other
        // agents left the work (agents' own records, not reviewed rules).
        if request.method == "context.get" && result.is_object() {
            if let Some(label) = self.profiles.project_label(&project) {
                result["project_label"] = Value::String(label);
            }
            if let Some(wt) = checkout {
                let branch = result
                    .pointer("/repository/branch")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| wt.branch.clone());
                result["worktree"] = json!({"folder": wt.folder, "branch": branch});
            }
            let state = self.profiles.state_dir();
            let open = self.sessions.list(state, &project).unwrap_or_default();
            let mut tasks: Vec<_> = self
                .sessions
                .tasks(state, &project)
                .unwrap_or_default()
                .into_iter()
                .filter(|task| task.status == sessions::TaskStatus::Open)
                .collect();
            tasks.sort_by_key(|task| std::cmp::Reverse(task.updated_ms));
            result["tasks"] = tasks.iter().map(sessions::api::task_view).collect();
            let mine = conversation.as_ref().and_then(|c| {
                // A shared key can identify open work for more than one client.
                let mut matches = open
                    .iter()
                    .filter(|s| s.status == "open" && s.conversation.as_ref() == Some(c));
                let session = matches.next()?;
                matches.next().is_none().then_some(session)
            });
            let work = sessions::for_context(&open, mine.map(|s| s.id.as_str()));
            let head = result.pointer("/repository/head").and_then(Value::as_str);
            result["work_sessions"] = Value::Array(
                work.iter()
                    .map(|s| sessions::api::context_summary(s, head))
                    .collect(),
            );
            result["work_hint"] = json!({
                "may_record": self.profiles.can_propose(&project),
                "conversation_session": mine.map(|s| json!({"id":s.id,"rev":s.rev})),
                "waiting": open.iter().filter(|s| s.status == "handover" && s.continued_by.is_none()).take(3)
                    .map(|s| json!({"id":s.id,"goal":s.goal,"rev":s.rev})).collect::<Vec<_>>(),
            });
            // And the rules the gate denied lately, so the next agent does not
            // repeat what was blocked.
            result["gate_denials"] = serde_json::to_value(
                self.evidence
                    .denials(
                        self.profiles.state_dir(),
                        &project,
                        activity::now().saturating_sub(DENIALS_WINDOW_MS),
                    )
                    .unwrap_or_default()
                    .into_iter()
                    .take(5)
                    .collect::<Vec<_>>(),
            )
            .unwrap_or(Value::Array(vec![]));
            // And the project's memory: agents' notes, unreviewed, weighted.
            result["memory"] = self.memory.for_context(self.profiles.state_dir(), &project);
            if agent_context {
                diagnostics.context(&result, selector.has_cost_selector());
            }
        }
        Ok(result)
    }
}
