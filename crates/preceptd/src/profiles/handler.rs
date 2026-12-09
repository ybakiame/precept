use super::*;
use crate::scope;
use precept_ipc::{Access, peer::Peer};
use precept_write::Command;
use std::path::Path;

impl Profiles {
    pub fn handle(
        &self,
        authority: &Peer,
        method: &str,
        params: Value,
        hooks: &dyn Hooks,
        evidence: &crate::evidence::Evidence,
    ) -> Result<Value> {
        let access = authority.access();
        if self.is_upgrading() && method != "profile.info" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            return Err(Error::Busy);
        }
        if method == "profile.upgrade_from" {
            return self.upgrade_from(authority, params, hooks);
        }
        if method == "profile.upgrade.retry" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            crate::decode::<crate::Empty>(params)?;
            return self.retry_upgrade(authority, hooks);
        }
        if method == "profile.export" {
            return self.export_profile(authority, params);
        }
        if method == "profile.export.pending" {
            return self.pending_export(authority, params);
        }
        if method == "profile.export.import" {
            return self.import_export(authority, params, hooks);
        }
        if method == "profile.mutate" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            let raw = serde_json::to_vec(&params).map_err(|_| Error::InvalidRequest)?;
            let request = precept_write::Request::from_json(&raw).map_err(storage_error)?;
            // These change daemon state or are daemon-internal: only their own
            // methods or paths execute them.
            if matches!(
                request.command,
                Command::ApplyPersonalSync { .. }
                    | Command::RelocateProject { .. }
                    | Command::AgentConfirmPreference { .. }
            ) {
                return Err(Error::InvalidRequest);
            }
            let mut s = self.state.lock().unwrap();
            let owner = s.owner.as_ref().ok_or(Error::Unavailable)?;
            // The request names the Profile and run it was prepared for.
            if request.binding != owner.binding() {
                return Err(Error::Unauthorized);
            }
            let name = match &request.command {
                Command::RegisterProject { name, root, .. } => {
                    // Only a project already in the set; `project.add` adds one.
                    if s.projects.get(name).map(|p| p.as_path()) != Some(Path::new(root)) {
                        return Err(Error::Unauthorized);
                    }
                    Some(name)
                }
                Command::ApplyPersonalSync { .. }
                | Command::RelocateProject { .. }
                | Command::AgentConfirmPreference { .. } => None,
                // Every item's project must be served; the first is the one
                // whose root is rechecked at admission.
                Command::DecideBatch { .. } | Command::ImportBatch { .. } => {
                    let scopes: Vec<&Scope> = match &request.command {
                        Command::DecideBatch { items, .. } => {
                            items.iter().map(|i| &i.scope).collect()
                        }
                        Command::ImportBatch { items, .. } => {
                            items.iter().map(|i| &i.scope).collect()
                        }
                        _ => Vec::new(),
                    };
                    let names: Vec<&String> = scopes
                        .into_iter()
                        .filter_map(|scope| match scope {
                            Scope::Global => None,
                            Scope::Project { name } => Some(name),
                        })
                        .collect();
                    if names.iter().any(|n| !s.projects.contains_key(*n)) {
                        return Err(Error::Unauthorized);
                    }
                    names.first().copied()
                }
                Command::SuggestPreference { scope, .. }
                | Command::AuthorPreference { scope, .. }
                | Command::SetPreferenceEnabled { scope, .. }
                | Command::ConfirmPreference { scope, .. }
                | Command::RejectPreference { scope, .. }
                | Command::RevisePreference { scope, .. }
                | Command::DeprecatePreference { scope, .. }
                | Command::DeletePreference { scope, .. } => match scope {
                    Scope::Global => None,
                    Scope::Project { name } => Some(name),
                },
            };
            if name.is_some_and(|name| !s.projects.contains_key(name)) {
                return Err(Error::Unauthorized);
            }
            #[cfg(test)]
            let observations = std::sync::atomic::AtomicUsize::new(0);
            let receipt = owner
                .execute(&request, &|| {
                    #[cfg(test)]
                    if observations.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1 {
                        let hook = self.before_begin.lock().unwrap().clone();
                        if let Some(hook) = hook {
                            hook();
                        }
                    }
                    // Recheck the existing pinned root at transaction admission,
                    // not only when the operator inspected the proposal.
                    if let Some(name) = name {
                        let unsafe_root = || precept_write::Error::UnsafeWorkspace;
                        let pinned = s
                            .roots
                            .get(name)
                            .or_else(|| s.projects.get(name))
                            .ok_or_else(unsafe_root)?;
                        let identity = s.identities.get(name).ok_or_else(unsafe_root)?;
                        let current =
                            precept_core::repo_fs::Repository::open_expected(pinned, identity)
                                .map_err(|_| unsafe_root())?;
                        if current.path() != *pinned {
                            return Err(unsafe_root());
                        }
                        let reader = s
                            .selected
                            .as_ref()
                            .ok_or_else(unsafe_root)?
                            .reader()
                            .map_err(|_| unsafe_root())?;
                        match reader.read_project(name) {
                            Ok(project) => {
                                let root =
                                    project.root.canonicalize().map_err(|_| unsafe_root())?;
                                if root != *pinned {
                                    return Err(unsafe_root());
                                }
                            }
                            // Registration and unregistered-scope errors remain
                            // the writer's typed command validation.
                            Err(precept_store::Error::UnknownProject) => (),
                            Err(_) => return Err(unsafe_root()),
                        }
                    }
                    Ok(())
                })
                .map_err(storage_error)?;
            if let Command::RegisterProject { name, root, .. } = &request.command {
                s.roots.insert(name.clone(), PathBuf::from(root));
            }
            return serde_json::to_value(receipt).map_err(|_| Error::Unavailable);
        }
        if method.starts_with("profile.sync.") {
            return self.sync(authority, method, params);
        }
        if method == "project.add" {
            return self.add(authority, params, hooks);
        }
        if method == "project.register" {
            return self.register(authority, params);
        }
        if method == "project.relocate" {
            return self.relocate(authority, params, hooks);
        }
        if method == "project.remove" {
            if access != Access::Operator {
                return Err(Error::Unauthorized);
            }
            let p: NameParams = crate::decode(params)?;
            let mut s = self.state.lock().unwrap();
            s.owner.as_ref().ok_or(Error::Unavailable)?;
            let mut next = s.projects.clone();
            let mut gone = s.unavailable.clone();
            if next.remove(&p.name).is_none() && gone.remove(&p.name).is_none() {
                return Err(Error::NotFound);
            }
            let mut file = next.clone();
            file.extend(gone.clone());
            let mut identities = s.identities.clone();
            identities.remove(&p.name);
            let mut switches = s.switches.clone();
            switches.reset(&p.name);
            self.state_dir
                .save_projects(&file, &identities, &switches)?;
            s.projects = next;
            s.identities = identities;
            s.unavailable = gone;
            s.switches = switches;
            s.roots.remove(&p.name);
            s.moved.remove(&p.name);
            drop(s);
            hooks.removed(&p.name);
            return Ok(json!({"removed":p.name}));
        }
        if matches!(method, "project.builtins" | "builtins.defaults") {
            return self.set_builtins(authority, method, params);
        }
        if access != Access::Operator {
            return Err(Error::Unauthorized);
        }
        if method == "project.propose" {
            return self.set_propose(params);
        }
        if method == "project.agent_maintain" {
            return self.set_agent_maintain(params);
        }
        if method == "settings.get" {
            return self.settings_get(params);
        }
        if method == "settings.agent_maintain_personal" {
            return self.set_agent_maintain_personal(params);
        }
        if method == "settings.session_caps" {
            return self.set_session_caps(params);
        }
        if method == "project.label" {
            return self.set_label(params);
        }
        if method == "project.gate" {
            return self.set_gate(params);
        }
        if method == "project.agents" {
            return self.set_agents(params, hooks);
        }
        if matches!(
            method,
            "profile.preferences.list"
                | "profile.preferences.get"
                | "profile.review.queue"
                | "profile.review.count"
                | "profile.review.agent_confirmed"
                | "profile.review.inspect"
        ) {
            let (store, roots) = self.read()?;
            let check_scope = |scope: &Scope| -> Result<()> {
                if let Scope::Project { name } = scope {
                    if !self.allowed(name) {
                        return Err(Error::Unauthorized);
                    }
                    let root = store
                        .read_project(name)
                        .map_err(|_| Error::NotFound)?
                        .root
                        .canonicalize()
                        .map_err(|_| Error::UnsafeRuntime)?;
                    if roots.get(name) != Some(&root) {
                        return Err(Error::UnsafeRuntime);
                    }
                    self.verify_root(name)?;
                }
                Ok(())
            };
            let value = match method {
                "profile.preferences.list" => {
                    let p: PreferenceList = crate::decode(params)?;
                    if p.after_id < 0 {
                        return Err(Error::InvalidRequest);
                    }
                    check_scope(&p.scope)?;
                    serde_json::to_value(
                        store
                            .operator_preferences(&p.scope, p.after_id)
                            .map_err(|_| Error::Unavailable)?,
                    )
                }
                "profile.preferences.get" => {
                    let p: PreferenceGet = crate::decode(params)?;
                    if p.id <= 0 {
                        return Err(Error::InvalidRequest);
                    }
                    check_scope(&p.scope)?;
                    serde_json::to_value(store.operator_preference(&p.scope, p.id).map_err(
                        |e| match e {
                            precept_store::Error::PreferenceNotFound => Error::NotFound,
                            _ => Error::Unavailable,
                        },
                    )?)
                }
                "profile.review.queue" => {
                    let p: ReviewQueueParams = crate::decode(params)?;
                    if p.after_id < 0 {
                        return Err(Error::InvalidRequest);
                    }
                    check_scope(&p.scope)?;
                    serde_json::to_value(
                        store
                            .operator_review_queue(&p.scope, p.after_id)
                            .map_err(|_| Error::Unavailable)?,
                    )
                }
                "profile.review.count" => {
                    let p: ReviewCountParams = crate::decode(params)?;
                    check_scope(&p.scope)?;
                    serde_json::to_value(
                        store
                            .operator_review_count(&p.scope)
                            .map_err(|_| Error::Unavailable)?,
                    )
                }
                "profile.review.agent_confirmed" => {
                    let p: PreferenceList = crate::decode(params)?;
                    if p.after_id < 0 {
                        return Err(Error::InvalidRequest);
                    }
                    check_scope(&p.scope)?;
                    serde_json::to_value(
                        store
                            .operator_agent_confirmed(&p.scope, p.after_id)
                            .map_err(|_| Error::Unavailable)?,
                    )
                }
                _ => {
                    let p: ReviewInspectParams = crate::decode(params)?;
                    if p.id <= 0 || p.revision <= 0 {
                        return Err(Error::InvalidRequest);
                    }
                    check_scope(&p.scope)?;
                    let mut inspect =
                        store
                            .operator_review_inspect(&p.scope, p.id)
                            .map_err(|e| match e {
                                precept_store::Error::PreferenceNotFound => Error::NotFound,
                                _ => Error::Unavailable,
                            })?;
                    // The caller names the exact revision it inspected; a moved
                    // record is a conflict, never a silently different preview.
                    if inspect.record.revision != p.revision {
                        return Err(Error::Conflict);
                    }
                    if let Scope::Project { name } = &p.scope {
                        let key = inspect.record.key.clone();
                        inspect.evidence =
                            Some(evidence.rule_evidence(self.state_dir(), name, &key)?);
                    }
                    serde_json::to_value(inspect)
                }
            };
            return value.map_err(|_| Error::Unavailable);
        }
        match method {
            "profile.info" => {
                crate::decode::<crate::Empty>(params)?;
                self.info(&self.state.lock().unwrap())
            }
            "project.check" => {
                let p: RootParams = crate::decode(params)?;
                let scope = {
                    let s = self.state.lock().unwrap();
                    self.scope_snapshot(&s)
                };
                let selected = self.state.lock().unwrap().selected.clone();
                Ok(match scope.check_reason(&p.root) {
                    Ok(root) => {
                        // A Profile record at this root (a project removed
                        // earlier) keeps its name: adding it rejoins the set.
                        let known = selected
                            .as_ref()
                            .and_then(|x| x.reader().ok())
                            .and_then(|r| r.project_at_root(&root).ok().flatten());
                        let name = known.clone().or_else(|| scope::suggested_name(&root));
                        json!({"ok":true,"root":root,"name":name,"known":known.is_some()})
                    }
                    Err(code) => json!({"ok":false,"reason":code}),
                })
            }
            _ => Err(Error::Unsupported),
        }
    }
}
