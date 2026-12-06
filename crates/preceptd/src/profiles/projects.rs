use super::*;
use crate::state::{MAX_BUILTINS, MAX_PROJECTS};
use precept_ipc::{Access, peer::Peer};
use std::{collections::BTreeSet, path::Path};

impl Profiles {
    /// Records `name` at the canonical `root` in the selected Profile through
    /// the owner, re-checking the root at admission.
    pub(super) fn register_root(
        s: &State,
        name: &str,
        root: &Path,
        identity: &RootIdentity,
    ) -> Result<Value> {
        let command = json!({"command":"register_project","name":name,"root":root,"expected":{"kind":"absent"}});
        Self::write_root(s, command, root, identity)
    }
    /// Records `name`'s new canonical `root` in the selected Profile, against
    /// the revision read before (`relocate_project`).
    fn relocate_root(
        s: &State,
        name: &str,
        root: &Path,
        identity: &RootIdentity,
        revision: i64,
    ) -> Result<Value> {
        let command = json!({"command":"relocate_project","name":name,"root":root,
            "expected":{"kind":"revision","revision":revision}});
        Self::write_root(s, command, root, identity)
    }
    fn write_root(
        s: &State,
        command: Value,
        root: &Path,
        identity: &RootIdentity,
    ) -> Result<Value> {
        let owner = s.owner.as_ref().ok_or(Error::Unavailable)?;
        let request = precept_write::Request::from_json(
            &serde_json::to_vec(&json!({
                "version": 2,
                "binding": owner.binding(),
                "operation_id": precept_ipc::operator::operation_id()?,
                "command": command,
            }))
            .map_err(|_| Error::InvalidRequest)?,
        )
        .map_err(storage_error)?;
        let receipt = owner
            .execute(&request, &|| {
                // The root must still be the same directory at admission.
                match Repository::open_expected(root, identity) {
                    Ok(repository) if repository.path() == root => Ok(()),
                    _ => Err(precept_write::Error::UnsafeWorkspace),
                }
            })
            .map_err(storage_error)?;
        serde_json::to_value(receipt).map_err(|_| Error::Unavailable)
    }
    /// `project.register`: an operator write. A project already in the daemon's
    /// set but not in the selected Profile (a new Profile, or one made before
    /// the project was added) is recorded there at its pinned root; one the
    /// Profile records at another root (`moved`: relocated while another
    /// Profile was selected) has that record moved to the pinned root, CAS on
    /// its revision. Nothing else changes: the set, sharing and credentials
    /// stay as they are.
    pub(super) fn register(&self, authority: &Peer, params: Value) -> Result<Value> {
        let access = authority.access();
        if access != Access::Operator {
            return Err(Error::Unauthorized);
        }
        let p: NameParams = crate::decode(params)?;
        let mut s = self.state.lock().unwrap();
        s.owner.as_ref().ok_or(Error::Unavailable)?;
        let root = s.projects.get(&p.name).cloned().ok_or(Error::NotFound)?;
        if s.roots.contains_key(&p.name) {
            return Err(Error::Conflict);
        }
        let identity = s.identities.get(&p.name).ok_or(Error::UnsafeRuntime)?;
        match Repository::open_expected(&root, identity) {
            Ok(repository) if repository.path() == root => {}
            _ => return Err(Error::UnsafeRuntime),
        }
        let reader = s
            .selected
            .as_ref()
            .ok_or(Error::Unavailable)?
            .reader()
            .map_err(storage_error)?;
        // A Profile that names this project at another root keeps it unserved
        // until this explicit write moves the record.
        let receipt = match reader.read_project(&p.name) {
            Ok(_) if !s.moved.contains(&p.name) => return Err(Error::Conflict),
            Ok(_) => {
                let revision = reader
                    .project_revision(&p.name)
                    .map_err(|_| Error::Unavailable)?;
                Self::relocate_root(&s, &p.name, &root, identity, revision)?
            }
            Err(precept_store::Error::UnknownProject) => {
                Self::register_root(&s, &p.name, &root, identity)?
            }
            Err(_) => return Err(Error::Unavailable),
        };
        s.moved.remove(&p.name);
        s.roots.insert(p.name.clone(), root.clone());
        Ok(json!({"registered":p.name,"root":root,"receipt":receipt}))
    }
    /// `project.add`: an operator write. Validates the root with the scope
    /// rules and the session checks, registers it in the Profile unless the
    /// Profile already has exactly this name at this root, then persists the
    /// set, applies it and publishes the agent credential, without a restart.
    pub(super) fn add(&self, authority: &Peer, params: Value, hooks: &dyn Hooks) -> Result<Value> {
        let access = authority.access();
        if access != Access::Operator {
            return Err(Error::Unauthorized);
        }
        let p: AddParams = crate::decode(params)?;
        let s = self.state.lock().unwrap();
        s.owner.as_ref().ok_or(Error::Unavailable)?;
        if !precept_ipc::valid_project(&p.name)
            || s.projects
                .keys()
                .chain(s.unavailable.keys())
                .any(|n| n.eq_ignore_ascii_case(&p.name))
        {
            return Err(Error::Conflict);
        }
        if s.projects.len() + s.unavailable.len() >= MAX_PROJECTS {
            return Err(Error::Capacity);
        }
        let scope = self.scope_snapshot(&s);
        drop(s);
        let repository = scope.open(&p.root)?;
        let root = repository.path().to_path_buf();
        if root != p.root {
            // Only the canonical root `project.check` returned.
            return Err(Error::InvalidRequest);
        }
        let identity = repository.root_identity().clone();
        #[cfg(test)]
        if let Some(hook) = self.before_add_admission.lock().unwrap().clone() {
            hook();
        }
        let mut s = self.state.lock().unwrap();
        s.owner.as_ref().ok_or(Error::Unavailable)?;
        if !precept_ipc::valid_project(&p.name)
            || s.projects
                .keys()
                .chain(s.unavailable.keys())
                .any(|n| n.eq_ignore_ascii_case(&p.name))
        {
            return Err(Error::Conflict);
        }
        if s.projects.len() + s.unavailable.len() >= MAX_PROJECTS {
            return Err(Error::Capacity);
        }
        let mut all: Vec<PathBuf> = s.projects.values().cloned().collect();
        all.extend(s.roots.values().cloned());
        all.extend(s.unavailable.values().cloned());
        if all
            .iter()
            .any(|other| other.starts_with(&root) || root.starts_with(other))
        {
            return Err(Error::UnsafeRuntime);
        }
        let reader = s
            .selected
            .as_ref()
            .ok_or(Error::Unavailable)?
            .reader()
            .map_err(storage_error)?;
        let registered = match reader.read_project(&p.name) {
            Ok(existing) => {
                if existing.root.canonicalize().ok().as_ref() != Some(&root) {
                    return Err(Error::Conflict);
                }
                true
            }
            Err(precept_store::Error::UnknownProject) => false,
            Err(_) => return Err(Error::Unavailable),
        };
        let receipt = if registered {
            Value::Null
        } else {
            Self::register_root(&s, &p.name, &root, &identity)?
        };
        let repository =
            Repository::open_expected(&root, &identity).map_err(|_| Error::UnsafeRuntime)?;
        if repository.path() != root {
            return Err(Error::UnsafeRuntime);
        }
        // Persist, then apply, then publish the credential. A failure here
        // leaves at most a registered but unlisted project: inert, and adding
        // it again only rejoins the set.
        let previous_identities = s.identities.clone();
        let mut next = s.projects.clone();
        next.insert(p.name.clone(), root.clone());
        let mut next_identities = s.identities.clone();
        next_identities.insert(p.name.clone(), identity);
        let mut file = next.clone();
        file.extend(s.unavailable.clone());
        // A project (re)joins shared with agents, without agent suggestions
        // or the gate until the operator turns them on.
        let mut switches = s.switches.clone();
        switches.reset(&p.name);
        self.state_dir
            .save_projects(&file, &next_identities, &switches)
            .map_err(|_| Error::OutcomeUnknown)?;
        s.projects = next;
        s.identities = next_identities;
        s.switches = switches;
        s.roots.insert(p.name.clone(), root.clone());
        if hooks.added(&p.name).is_err() {
            s.projects.remove(&p.name);
            s.roots.remove(&p.name);
            s.identities = previous_identities;
            let mut file = s.projects.clone();
            file.extend(s.unavailable.clone());
            let _ = self
                .state_dir
                .save_projects(&file, &s.identities, &s.switches);
            return Err(Error::OutcomeUnknown);
        }
        Ok(json!({"added":p.name,"root":root,"registered":!registered,"receipt":receipt}))
    }
    /// `project.relocate`: an operator write. Points a listed project (served
    /// or unavailable, typically after its folder moved) at another root,
    /// checked like `project.add`. The name, its switches and every record
    /// scoped to it stay; the selected Profile's record moves with it.
    pub(super) fn relocate(
        &self,
        authority: &Peer,
        params: Value,
        hooks: &dyn Hooks,
    ) -> Result<Value> {
        let access = authority.access();
        if access != Access::Operator {
            return Err(Error::Unauthorized);
        }
        let p: AddParams = crate::decode(params)?;
        let listed =
            |s: &State| s.projects.contains_key(&p.name) || s.unavailable.contains_key(&p.name);
        let s = self.state.lock().unwrap();
        s.owner.as_ref().ok_or(Error::Unavailable)?;
        if !listed(&s) {
            return Err(Error::NotFound);
        }
        let scope = self.scope_snapshot(&s);
        drop(s);
        let repository = scope.open(&p.root)?;
        let root = repository.path().to_path_buf();
        if root != p.root {
            // Only the canonical root `project.check` returned.
            return Err(Error::InvalidRequest);
        }
        let identity = repository.root_identity().clone();
        let mut s = self.state.lock().unwrap();
        s.owner.as_ref().ok_or(Error::Unavailable)?;
        if !listed(&s) {
            return Err(Error::NotFound);
        }
        let others = s
            .projects
            .iter()
            .chain(s.roots.iter())
            .chain(s.unavailable.iter())
            .filter(|(name, _)| **name != p.name)
            .map(|(_, root)| root);
        if others
            .into_iter()
            .any(|other| other.starts_with(&root) || root.starts_with(other))
        {
            return Err(Error::UnsafeRuntime);
        }
        let reader = s
            .selected
            .as_ref()
            .ok_or(Error::Unavailable)?
            .reader()
            .map_err(storage_error)?;
        // A Profile without the project moves nothing there; one already at
        // this root (an interrupted earlier move) needs no second write.
        // The owner is the only writer and this lock serializes project
        // writes, so the two reads agree.
        let (registered, receipt) = match reader.read_project(&p.name) {
            Ok(current) if current.root == root => (true, Value::Null),
            Ok(_) => {
                let revision = reader
                    .project_revision(&p.name)
                    .map_err(|_| Error::Unavailable)?;
                (
                    true,
                    Self::relocate_root(&s, &p.name, &root, &identity, revision)?,
                )
            }
            Err(precept_store::Error::UnknownProject) => (false, Value::Null),
            Err(_) => return Err(Error::Unavailable),
        };
        let was_served = s.projects.contains_key(&p.name);
        let mut projects = s.projects.clone();
        projects.insert(p.name.clone(), root.clone());
        let mut unavailable = s.unavailable.clone();
        unavailable.remove(&p.name);
        let mut identities = s.identities.clone();
        identities.insert(p.name.clone(), identity);
        let mut file = projects.clone();
        file.extend(unavailable.clone());
        self.state_dir
            .save_projects(&file, &identities, &s.switches)
            .map_err(|_| Error::OutcomeUnknown)?;
        s.projects = projects;
        s.unavailable = unavailable;
        s.identities = identities;
        if registered {
            s.roots.insert(p.name.clone(), root.clone());
            s.moved.remove(&p.name);
        }
        let shared = !s.switches.withheld.contains(&p.name);
        drop(s);
        // An unavailable project had no agent credential; it is served again.
        if !was_served && shared && hooks.added(&p.name).is_err() {
            return Err(Error::OutcomeUnknown);
        }
        Ok(json!({"relocated":p.name,"root":root,"receipt":receipt}))
    }
    /// `project.label`: the operator's display name for a listed project, or
    /// none to show its name. Presentation only: no Profile write, and the
    /// name stays the project's identity everywhere else.
    pub(super) fn set_label(&self, params: Value) -> Result<Value> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct LabelParams {
            name: String,
            label: Option<String>,
        }
        let p: LabelParams = crate::decode(params)?;
        if p.label
            .as_deref()
            .is_some_and(|l| !crate::state::valid_label(l))
        {
            return Err(Error::InvalidRequest);
        }
        let mut s = self.state.lock().unwrap();
        if !s.projects.contains_key(&p.name) && !s.unavailable.contains_key(&p.name) {
            return Err(Error::NotFound);
        }
        let mut switches = s.switches.clone();
        // The name itself is no display name.
        match p.label.clone().filter(|l| *l != p.name) {
            Some(label) => switches.labels.insert(p.name.clone(), label),
            None => switches.labels.remove(&p.name),
        };
        if switches != s.switches {
            let mut file = s.projects.clone();
            file.extend(s.unavailable.clone());
            self.state_dir
                .save_projects(&file, &s.identities, &switches)?;
            s.switches = switches;
        }
        Ok(json!({"name":p.name,"label":s.switches.labels.get(&p.name)}))
    }
    /// The operator turns external agent access to one project on or off: the
    /// daemon persists the choice, then publishes or withdraws that project's
    /// agent credential. No Profile write; a narrowing or restoring of agent
    /// access the operator controls like context sharing.
    pub(super) fn set_agents(&self, params: Value, hooks: &dyn Hooks) -> Result<Value> {
        let p: AgentsParams = crate::decode(params)?;
        let mut s = self.state.lock().unwrap();
        if !s.projects.contains_key(&p.name) && !s.unavailable.contains_key(&p.name) {
            return Err(Error::NotFound);
        }
        let mut switches = s.switches.clone();
        let changed = if p.enabled {
            switches.withheld.remove(&p.name)
        } else {
            switches.withheld.insert(p.name.clone())
        };
        if changed {
            let mut file = s.projects.clone();
            file.extend(s.unavailable.clone());
            self.state_dir
                .save_projects(&file, &s.identities, &switches)?;
            s.switches = switches;
            let served = s.projects.contains_key(&p.name);
            drop(s);
            if !p.enabled {
                hooks.withheld(&p.name);
            } else if served {
                hooks.added(&p.name).map_err(|_| Error::OutcomeUnknown)?;
            }
        }
        Ok(json!({"name":p.name,"agents":p.enabled}))
    }
    /// The operator lets a project's agents suggest rules, or stops them. No
    /// Profile write and no credential change: only which agent requests the
    /// daemon accepts.
    pub(super) fn set_propose(&self, params: Value) -> Result<Value> {
        let p: AgentsParams = crate::decode(params)?;
        self.set_switch(&p, |s| &mut s.proposers)?;
        Ok(json!({"name":p.name,"propose":p.enabled}))
    }
    /// The operator turns on or off direct confirmation of new advisory project
    /// rules submitted by agents (`suggest_rule`). Off by default; not
    /// recommended.
    pub(super) fn set_agent_maintain(&self, params: Value) -> Result<Value> {
        let p: AgentsParams = crate::decode(params)?;
        self.set_switch(&p, |s| &mut s.agent_maintain_projects)?;
        Ok(json!({"name":p.name,"agent_maintain":p.enabled}))
    }
    /// Reads daemon-held operator trust settings and counts of active
    /// agent-confirmed rules per scope.
    pub(super) fn settings_get(&self, params: Value) -> Result<Value> {
        crate::decode::<crate::Empty>(params)?;
        let s = self.state.lock().unwrap();
        let personal = s.switches.agent_maintain_personal;
        let session_caps = s.switches.session_caps;
        let (personal_count, project_counts) = s
            .selected
            .as_ref()
            .and_then(|sel| sel.reader().ok())
            .and_then(|r| r.agent_maintained_counts().ok())
            .unwrap_or_default();
        Ok(json!({
            "agent_maintain_personal": personal,
            "agent_maintained_personal_count": personal_count,
            "agent_maintained_project_counts": project_counts,
            "session_caps": session_caps,
        }))
    }
    /// The operator turns on or off direct confirmation of new advisory personal
    /// rules submitted by agents (`suggest_rule`). Off by default; not
    /// recommended.
    pub(super) fn set_agent_maintain_personal(&self, params: Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct EnabledParams {
            enabled: bool,
        }
        let p: EnabledParams = crate::decode(params)?;
        let mut s = self.state.lock().unwrap();
        let mut switches = s.switches.clone();
        if switches.agent_maintain_personal != p.enabled {
            switches.agent_maintain_personal = p.enabled;
            let mut file = s.projects.clone();
            file.extend(s.unavailable.clone());
            self.state_dir
                .save_projects(&file, &s.identities, &switches)?;
            s.switches = switches;
        }
        Ok(json!({"agent_maintain_personal": p.enabled}))
    }
    /// Operator-configurable work-session caps: patch individual fields, supply
    /// all fields, or set `"reset": true` to restore defaults.
    pub(super) fn set_session_caps(&self, params: Value) -> Result<Value> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct SessionCapsPatch {
            #[serde(default)]
            reset: Option<bool>,
            #[serde(default)]
            max_sessions: Option<usize>,
            #[serde(default)]
            max_items: Option<usize>,
            #[serde(default)]
            max_claims: Option<usize>,
            #[serde(default)]
            max_constraints: Option<usize>,
            #[serde(default)]
            max_takeovers: Option<usize>,
            #[serde(default)]
            max_decisions: Option<usize>,
            #[serde(default)]
            max_inactive_decisions: Option<usize>,
        }
        let p: SessionCapsPatch = crate::decode(params)?;
        if p.reset != Some(true)
            && p.max_sessions.is_none()
            && p.max_items.is_none()
            && p.max_claims.is_none()
            && p.max_constraints.is_none()
            && p.max_takeovers.is_none()
            && p.max_decisions.is_none()
            && p.max_inactive_decisions.is_none()
        {
            return Err(Error::InvalidRequest);
        }
        let mut s = self.state.lock().unwrap();
        let mut next = if p.reset == Some(true) {
            precept_core::operator::SessionCaps::default()
        } else {
            s.switches.session_caps
        };
        if let Some(v) = p.max_sessions {
            next.max_sessions = v;
        }
        if let Some(v) = p.max_items {
            next.max_items = v;
        }
        if let Some(v) = p.max_claims {
            next.max_claims = v;
        }
        if let Some(v) = p.max_constraints {
            next.max_constraints = v;
        }
        if let Some(v) = p.max_takeovers {
            next.max_takeovers = v;
        }
        if let Some(v) = p.max_decisions {
            next.max_decisions = v;
        }
        if let Some(v) = p.max_inactive_decisions {
            next.max_inactive_decisions = v;
        }
        if !next.is_valid() {
            return Err(Error::InvalidRequest);
        }
        if s.switches.session_caps != next {
            let mut switches = s.switches.clone();
            switches.session_caps = next;
            let mut file = s.projects.clone();
            file.extend(s.unavailable.clone());
            self.state_dir
                .save_projects(&file, &s.identities, &switches)?;
            s.switches = switches;
        }
        Ok(json!({ "session_caps": next }))
    }
    /// The operator lets the pre-tool gate answer for a project's hard rules,
    /// or stops it (then every call is allowed). No Profile write.
    pub(super) fn set_gate(&self, params: Value) -> Result<Value> {
        let p: AgentsParams = crate::decode(params)?;
        self.set_switch(&p, |s| &mut s.gated)?;
        Ok(json!({"name":p.name,"gate":p.enabled}))
    }
    pub(super) fn set_switch(
        &self,
        p: &AgentsParams,
        set: impl Fn(&mut crate::state::Switches) -> &mut BTreeSet<String>,
    ) -> Result<()> {
        let mut s = self.state.lock().unwrap();
        if !s.projects.contains_key(&p.name) && !s.unavailable.contains_key(&p.name) {
            return Err(Error::NotFound);
        }
        let mut switches = s.switches.clone();
        let changed = if p.enabled {
            set(&mut switches).insert(p.name.clone())
        } else {
            set(&mut switches).remove(&p.name)
        };
        if changed {
            let mut file = s.projects.clone();
            file.extend(s.unavailable.clone());
            self.state_dir
                .save_projects(&file, &s.identities, &switches)?;
            s.switches = switches;
        }
        Ok(())
    }
    /// Whether the operator turned the pre-tool gate on for `project`.
    pub fn gated(&self, project: &str) -> bool {
        let s = self.state.lock().unwrap();
        s.switches.gated.contains(project) && s.roots.contains_key(project)
    }
    /// Changes built-in defaults or workspace overrides in daemon-private state.
    pub(super) fn set_builtins(
        &self,
        authority: &Peer,
        method: &str,
        params: Value,
    ) -> Result<Value> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct DefaultsParams {
            #[serde(default)]
            enable: Vec<String>,
            #[serde(default)]
            disable: Vec<String>,
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct ProjectParams {
            name: String,
            #[serde(default)]
            enable: Vec<String>,
            #[serde(default)]
            disable: Vec<String>,
            #[serde(default)]
            inherit: Vec<String>,
        }

        let access = authority.access();
        if access != Access::Operator {
            return Err(Error::Unauthorized);
        }
        let (project, enable, disable, inherit) = if method == "project.builtins" {
            let p: ProjectParams = crate::decode(params)?;
            (Some(p.name), p.enable, p.disable, p.inherit)
        } else {
            let p: DefaultsParams = crate::decode(params)?;
            (None, p.enable, p.disable, Vec::new())
        };
        let mut requested = BTreeSet::new();
        for group in [&enable, &disable, &inherit] {
            let unique: BTreeSet<_> = group.iter().collect();
            if group.len() > MAX_BUILTINS
                || unique
                    .iter()
                    .any(|id| precept_core::builtins::get(id).is_none())
                || !requested.is_disjoint(&unique)
            {
                return Err(Error::InvalidRequest);
            }
            requested.extend(unique);
        }
        if project.is_some() && requested.is_empty() {
            return Err(Error::InvalidRequest);
        }

        let mut s = self.state.lock().unwrap();
        s.owner.as_ref().ok_or(Error::Unavailable)?;
        let mut switches = s.switches.clone();
        if let Some(name) = &project {
            if !s.projects.contains_key(name) && !s.unavailable.contains_key(name) {
                return Err(Error::NotFound);
            }
            let overrides = switches.builtin_overrides.entry(name.clone()).or_default();
            overrides.on.retain(|id| !requested.contains(id));
            overrides.off.retain(|id| !requested.contains(id));
            overrides.on.extend(enable.iter().cloned());
            overrides.off.extend(disable.iter().cloned());
            if overrides.on.is_empty() && overrides.off.is_empty() {
                switches.builtin_overrides.remove(name);
            }
        } else {
            switches
                .builtin_defaults
                .retain(|id| !requested.contains(id));
            switches.builtin_defaults.extend(enable);
        }

        if switches != s.switches {
            let mut file = s.projects.clone();
            file.extend(s.unavailable.clone());
            self.state_dir
                .save_projects(&file, &s.identities, &switches)?;
            s.switches = switches;
        }
        let defaults = &s.switches.builtin_defaults;
        Ok(match project {
            Some(name) => json!({
                "name": name,
                "builtins": s.switches.effective_builtins(&name),
                "overrides": s.switches.builtin_overrides.get(&name).cloned().unwrap_or_default(),
                "defaults": defaults,
            }),
            None => json!({"defaults": defaults}),
        })
    }
}
