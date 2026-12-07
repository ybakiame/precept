use super::*;
use crate::scope;
use precept_core::operator::{
    Channel, UnregisteredProject, UpgradeStatus, UpgradeStep, UpgradeSummary,
};
use precept_ipc::{Access, peer::Peer};
use precept_write::upgrade_v06::{
    UpgradeFault, UpgradeOutput, V06Project, is_v06_profile, read_v06, upgrade_from_source,
    upgrade_in_place,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub(crate) enum UpgradePlan {
    InPlace,
    Remembered(PathBuf),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpgradeFromParams {
    path: PathBuf,
    #[serde(default)]
    binding: Option<precept_core::operator::Binding>,
}

struct ResolvedV06Projects {
    canonical_roots: BTreeMap<String, PathBuf>,
    to_add: Vec<(String, PathBuf, RootIdentity)>,
    already_or_added: Vec<String>,
    unregistered: Vec<UnregisteredProject>,
}

fn map_upgrade_error(err: &precept_write::Error) -> &'static str {
    match err {
        precept_write::Error::UnsupportedVersion
        | precept_write::Error::IncompatibleSchema
        | precept_write::Error::InvalidRecord => "source_invalid",
        precept_write::Error::UnsafeWorkspace | precept_write::Error::Collision => "unsafe_path",
        precept_write::Error::StorageFull => "storage_full",
        precept_write::Error::Verification | precept_write::Error::OutcomeUnknown => {
            "verification_failed"
        }
        precept_write::Error::Busy => "busy",
        _ => "io_failure",
    }
}

fn utc_now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    y += i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        (secs % 86_400) / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

impl Profiles {
    pub fn is_upgrading(&self) -> bool {
        matches!(
            self.state.lock().unwrap().upgrade,
            Some(UpgradeStatus::Upgrading { .. })
        )
    }

    pub fn upgrade_status(&self) -> Option<UpgradeStatus> {
        self.state.lock().unwrap().upgrade.clone()
    }

    fn set_upgrade_step(&self, step: UpgradeStep) {
        let completed_steps = match step {
            UpgradeStep::Inspecting => 0,
            UpgradeStep::CopyingRules => 1,
            UpgradeStep::Verifying => 2,
            UpgradeStep::RegisteringProjects => 3,
        };
        {
            let mut s = self.state.lock().unwrap();
            s.upgrade = Some(UpgradeStatus::Upgrading {
                from_release: "0.6".into(),
                step,
                completed_steps,
                total_steps: 4,
            });
        }
        #[cfg(test)]
        {
            let hook = self.upgrade_hook.lock().unwrap().clone();
            if let Some(hook) = hook {
                hook(step);
            }
        }
    }

    /// Detects whether startup should run an automatic upgrade from a 0.6 Profile:
    /// 1) in-place when `self.profile_path` holds a 0.6 (`user_version = 1`) Profile;
    /// 2) from `state/startup.json` when `--profile` was not passed, `self.profile_path`
    ///    is absent, and `startup.json` points to a 0.6 Profile.
    pub(crate) fn detect_startup_upgrade(&self) -> Option<UpgradePlan> {
        let path = self.profile_path.clone();
        if std::fs::symlink_metadata(&path).is_ok() {
            match Selected::select(&path) {
                Ok(_) => return None,
                Err(
                    precept_write::Error::UnsupportedVersion
                    | precept_write::Error::IncompatibleSchema,
                ) => {
                    if is_v06_profile(&path).ok() == Some(true) {
                        let mut s = self.state.lock().unwrap();
                        s.upgrade = Some(UpgradeStatus::Upgrading {
                            from_release: "0.6".into(),
                            step: UpgradeStep::Inspecting,
                            completed_steps: 0,
                            total_steps: 4,
                        });
                        s.upgrade_source = Some(UpgradePlan::InPlace);
                        return Some(UpgradePlan::InPlace);
                    }
                    return None;
                }
                Err(_) => return None,
            }
        }
        if !self.profile_explicit
            && let Ok(Some(src)) = self.state_dir.load_legacy_startup()
            && src != path
            && std::fs::symlink_metadata(&src).is_ok()
            && is_v06_profile(&src).ok() == Some(true)
        {
            let mut s = self.state.lock().unwrap();
            s.upgrade = Some(UpgradeStatus::Upgrading {
                from_release: "0.6".into(),
                step: UpgradeStep::Inspecting,
                completed_steps: 0,
                total_steps: 4,
            });
            s.upgrade_source = Some(UpgradePlan::Remembered(src.clone()));
            return Some(UpgradePlan::Remembered(src));
        }
        None
    }

    fn resolve_v06_projects(&self, v06_projects: &[V06Project]) -> ResolvedV06Projects {
        let s = self.state.lock().unwrap();
        let mut extra_roots: Vec<PathBuf> = s
            .projects
            .values()
            .chain(s.roots.values())
            .chain(s.unavailable.values())
            .cloned()
            .collect();
        let mut seen_names: BTreeSet<String> = s
            .projects
            .keys()
            .chain(s.unavailable.keys())
            .map(|n| n.to_ascii_lowercase())
            .collect();
        let mut total_listed = s.projects.len() + s.unavailable.len();
        let home = self.home.clone();
        let daemon = [self.runtime.clone(), self.state_dir.path().to_path_buf()];
        let profile_dir = self.profile_path.parent().map(Path::to_path_buf);

        let mut canonical_roots = BTreeMap::new();
        let mut to_add = Vec::new();
        let mut already_or_added = Vec::new();
        let mut unregistered = Vec::new();

        for p in v06_projects {
            if let Some(existing_root) = s.projects.get(&p.name) {
                if let Some(id) = s.identities.get(&p.name)
                    && Repository::open_expected(existing_root, id)
                        .is_ok_and(|repo| repo.path() == existing_root)
                {
                    canonical_roots.insert(p.name.clone(), existing_root.clone());
                    already_or_added.push(p.name.clone());
                } else {
                    unregistered.push(UnregisteredProject {
                        name: p.name.clone(),
                        reason: "not_found".into(),
                    });
                }
                continue;
            }
            if s.unavailable.contains_key(&p.name) {
                unregistered.push(UnregisteredProject {
                    name: p.name.clone(),
                    reason: "not_found".into(),
                });
                continue;
            }
            if !precept_ipc::valid_project(&p.name)
                || !seen_names.insert(p.name.to_ascii_lowercase())
            {
                unregistered.push(UnregisteredProject {
                    name: p.name.clone(),
                    reason: "conflict".into(),
                });
                continue;
            }
            if total_listed >= crate::state::MAX_PROJECTS {
                unregistered.push(UnregisteredProject {
                    name: p.name.clone(),
                    reason: "capacity".into(),
                });
                continue;
            }
            let cx = scope::Context {
                home: home.clone(),
                daemon: &daemon.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
                profile: profile_dir.as_deref(),
                projects: &extra_roots,
            };
            match scope::check_open(&p.root, &cx) {
                Ok((root, repo)) => {
                    let identity = repo.root_identity().clone();
                    extra_roots.push(root.clone());
                    total_listed += 1;
                    canonical_roots.insert(p.name.clone(), root.clone());
                    to_add.push((p.name.clone(), root, identity));
                    already_or_added.push(p.name.clone());
                }
                Err(refusal) => {
                    unregistered.push(UnregisteredProject {
                        name: p.name.clone(),
                        reason: refusal.code().to_owned(),
                    });
                }
            }
        }
        ResolvedV06Projects {
            canonical_roots,
            to_add,
            already_or_added,
            unregistered,
        }
    }

    fn execute_upgrade(
        &self,
        source: &Path,
        in_place: bool,
        replace_empty_existing: bool,
        channel: Channel,
        hooks: &dyn Hooks,
    ) -> std::result::Result<UpgradeSummary, (&'static str, String)> {
        let original_display = source
            .canonicalize()
            .unwrap_or_else(|_| source.to_path_buf())
            .display()
            .to_string();

        self.set_upgrade_step(UpgradeStep::Inspecting);
        let data = match read_v06(source) {
            Ok(d) => d,
            Err(e) => return Err((map_upgrade_error(&e), original_display)),
        };

        {
            let s = self.state.lock().unwrap();
            if self
                .validate_paths(Some(&self.profile_path), &s.projects)
                .is_err()
                || (!in_place && self.validate_paths(Some(source), &s.projects).is_err())
            {
                return Err(("unsafe_path", original_display));
            }
        }

        let ResolvedV06Projects {
            canonical_roots,
            to_add,
            already_or_added,
            mut unregistered,
        } = self.resolve_v06_projects(&data.projects);

        let mut last_step = UpgradeStep::Inspecting;
        let on_step = |step: UpgradeStep| {
            if step != last_step {
                last_step = step;
                self.set_upgrade_step(step);
            }
        };

        let result: precept_write::Result<UpgradeOutput> = if in_place {
            upgrade_in_place(
                &self.profile_path,
                &canonical_roots,
                channel,
                on_step,
                UpgradeFault::None,
            )
        } else {
            upgrade_from_source(
                source,
                &self.profile_path,
                replace_empty_existing,
                &canonical_roots,
                channel,
                on_step,
                UpgradeFault::None,
            )
        };
        let output = match result {
            Ok(o) => o,
            Err(e) => return Err((map_upgrade_error(&e), original_display)),
        };

        self.set_upgrade_step(UpgradeStep::RegisteringProjects);
        let selected = Selected::select(&self.profile_path)
            .map(Arc::new)
            .map_err(|e| (map_upgrade_error(&e), original_display.clone()))?;
        let owner = selected
            .acquire()
            .map_err(|e| (map_upgrade_error(&e), original_display.clone()))?;

        let mut registered = Vec::new();
        let added_for_hooks;
        {
            let mut s = self.state.lock().unwrap();
            let mut next_projects = s.projects.clone();
            let mut next_identities = s.identities.clone();
            let mut next_switches = s.switches.clone();
            let mut added_names = Vec::new();
            for (name, root, identity) in &to_add {
                if next_projects
                    .keys()
                    .chain(s.unavailable.keys())
                    .any(|n| n.eq_ignore_ascii_case(name))
                    || next_projects.len() + s.unavailable.len() >= crate::state::MAX_PROJECTS
                {
                    unregistered.push(UnregisteredProject {
                        name: name.clone(),
                        reason: "conflict".into(),
                    });
                    continue;
                }
                next_projects.insert(name.clone(), root.clone());
                next_identities.insert(name.clone(), identity.clone());
                next_switches.reset(name);
                added_names.push(name.clone());
            }
            if !added_names.is_empty() {
                let mut file = next_projects.clone();
                file.extend(s.unavailable.clone());
                if self
                    .state_dir
                    .save_projects(&file, &next_identities, &next_switches)
                    .is_err()
                {
                    return Err(("io_failure", original_display));
                }
                s.projects = next_projects;
                s.identities = next_identities;
                s.switches = next_switches;
            }
            let (roots, moved) = self
                .selected_roots(&selected, &s.projects, &s.identities)
                .map_err(|_| ("verification_failed", original_display.clone()))?;
            s.owner = Some(owner);
            s.selected = Some(selected);
            s.roots = roots;
            s.moved = moved;
            s.profile_failure = None;
            for name in &already_or_added {
                if s.roots.contains_key(name) {
                    registered.push(name.clone());
                } else if !unregistered.iter().any(|u| u.name == *name) {
                    unregistered.push(UnregisteredProject {
                        name: name.clone(),
                        reason: "not_found".into(),
                    });
                }
            }
            added_for_hooks = added_names;
        }
        for name in added_for_hooks {
            if !self.state.lock().unwrap().switches.withheld.contains(&name) {
                let _ = hooks.added(&name);
            }
        }

        let summary = UpgradeSummary {
            from_release: "0.6".into(),
            completed_at: utc_now_iso(),
            confirmed_rules: output.counts.confirmed_rules,
            disabled_rules: output.counts.disabled_rules,
            suggested_rules: output.counts.suggested_rules,
            deprecated_skipped: output.counts.deprecated_skipped,
            rejected_skipped: output.counts.rejected_skipped,
            handoffs_skipped: output.counts.handoffs_skipped,
            projects_registered: registered,
            projects_unregistered: unregistered,
            backup_path: output.backup_path.display().to_string(),
            in_place,
        };
        let _ = self.state_dir.save_upgrade_summary(&summary);
        Ok(summary)
    }

    pub(crate) fn run_startup_upgrade(&self, plan: UpgradePlan, hooks: &dyn Hooks) {
        let _sync = self.sync_lock.lock().unwrap();
        let (source, in_place) = match &plan {
            UpgradePlan::InPlace => (self.profile_path.clone(), true),
            UpgradePlan::Remembered(path) => (path.clone(), false),
        };
        match self.execute_upgrade(&source, in_place, false, Channel::Cli, hooks) {
            Ok(summary) => {
                if !in_place {
                    let _ = self.state_dir.retire_legacy_startup();
                }
                let mut s = self.state.lock().unwrap();
                s.upgrade_source = None;
                s.upgrade = Some(UpgradeStatus::Completed { summary });
            }
            Err((reason, original_path)) => {
                let mut s = self.state.lock().unwrap();
                s.selected = None;
                s.owner = None;
                s.profile_failure = Some("profile_upgrade_failed");
                s.upgrade_source = Some(plan);
                s.upgrade = Some(UpgradeStatus::Failed {
                    from_release: "0.6".into(),
                    reason: reason.to_owned(),
                    original_path,
                });
            }
        }
    }

    pub(super) fn upgrade_from(
        &self,
        authority: &Peer,
        params: Value,
        hooks: &dyn Hooks,
    ) -> Result<Value> {
        if authority.access() != Access::Operator {
            return Err(Error::Unauthorized);
        }
        let p: UpgradeFromParams = crate::decode(params)?;
        if !p.path.is_absolute()
            || p.path
                .to_str()
                .is_none_or(|v| v.len() > 32768 || v.contains('\0'))
        {
            return Err(Error::InvalidRequest);
        }
        let _sync = self.sync_lock.lock().unwrap();

        let (replace_empty_existing, previous_binding) = {
            let s = self.state.lock().unwrap();
            if matches!(s.upgrade, Some(UpgradeStatus::Upgrading { .. })) {
                return Err(Error::Busy);
            }
            self.validate_paths(Some(&p.path), &s.projects)?;
            if p.path == self.profile_path {
                return Err(Error::Conflict);
            }
            if let (Some(selected), Some(owner)) = (&s.selected, &s.owner) {
                let expected = owner.binding();
                if p.binding.as_ref() != Some(&expected) {
                    return Err(Error::Unauthorized);
                }
                let meta = selected
                    .reader()
                    .map_err(storage_error)?
                    .metadata()
                    .map_err(|_| Error::Unavailable)?;
                if meta.commit_sequence != 0 || !s.roots.is_empty() {
                    return Err(Error::Conflict);
                }
                (true, Some(expected))
            } else {
                if std::fs::symlink_metadata(&self.profile_path).is_ok() {
                    return Err(Error::Conflict);
                }
                (false, None)
            }
        };

        match is_v06_profile(&p.path) {
            Ok(true) => {}
            Ok(false) => return Err(Error::Version),
            Err(e) => return Err(storage_error(e)),
        }

        // Release the empty v3 Profile handle/lock so `upgrade_from_source` can
        // atomically replace it while preserving source read-only.
        if replace_empty_existing {
            let mut s = self.state.lock().unwrap();
            let _ = previous_binding;
            s.owner = None;
            s.selected = None;
        }

        match self.execute_upgrade(
            &p.path,
            false,
            replace_empty_existing,
            Channel::Desktop,
            hooks,
        ) {
            Ok(summary) => {
                let _ = self.state_dir.retire_legacy_startup();
                let mut s = self.state.lock().unwrap();
                s.upgrade_source = None;
                s.upgrade = Some(UpgradeStatus::Completed {
                    summary: summary.clone(),
                });
                Ok(json!({ "summary": summary }))
            }
            Err((reason, _)) => {
                if replace_empty_existing {
                    let mut s = self.state.lock().unwrap();
                    let _ = self.select_into(&mut s, &self.profile_path.clone(), false);
                }
                Err(match reason {
                    "source_invalid" => Error::Version,
                    "unsafe_path" => Error::UnsafeRuntime,
                    "storage_full" => Error::StorageFull,
                    "busy" => Error::Busy,
                    _ => Error::Unavailable,
                })
            }
        }
    }

    pub(super) fn retry_upgrade(&self, authority: &Peer, hooks: &dyn Hooks) -> Result<Value> {
        if authority.access() != Access::Operator {
            return Err(Error::Unauthorized);
        }
        let plan = {
            let s = self.state.lock().unwrap();
            if matches!(s.upgrade, Some(UpgradeStatus::Upgrading { .. })) {
                return Err(Error::Busy);
            }
            if !matches!(s.upgrade, Some(UpgradeStatus::Failed { .. })) || s.selected.is_some() {
                return Err(Error::Conflict);
            }
            s.upgrade_source.clone().ok_or(Error::Conflict)?
        };
        self.run_startup_upgrade(plan, hooks);
        self.info(&self.state.lock().unwrap())
    }
}
