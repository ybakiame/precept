use super::*;
use crate::scope;
use precept_core::operator::{
    Channel, Command, Expected, ImportItem, MAX_BATCH, Scope, UnregisteredProject, UpgradeStatus,
    canonical_tags,
    export::{
        Export, ExportImportReceipt, ExportParseError, ExportReceipt, Exported, ExportedProject,
        FORMAT, MAX_BYTES, MAX_RECORDS, PendingExport, PendingExportProject, PendingExportRule,
        PendingExportSkipped, PendingProjectAction, VERSION, export_filename, file_indexes,
        format_utc_compact, is_older_version, parse_export, parse_export_filename,
    },
};
use precept_ipc::{Access, Error, Result, peer::Peer};
use std::{
    collections::BTreeSet,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_PENDING_REPLY_BYTES: usize = 640 * 1024;
const MAX_STATE_DIR_SCAN: usize = 1024;

type PrefIdentity = (Scope, String, String, Vec<String>);

#[derive(Clone)]
enum PlannedProjectOp {
    Ready,
    Register,
    Add {
        root: PathBuf,
        identity: RootIdentity,
    },
    Skip {
        reason: String,
    },
}

struct PlannedProject {
    name: String,
    op: PlannedProjectOp,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportImportParams {
    file: String,
    binding: precept_core::operator::Binding,
    operation_id: String,
    selected_indexes: Vec<usize>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn valid_operation_prefix(prefix: &str) -> bool {
    !prefix.is_empty()
        && prefix.len() <= 40
        && prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

fn text_valid(raw: &str, max_chars: usize) -> bool {
    !raw.contains('\0')
        && raw.chars().count() <= max_chars
        && raw.chars().any(|c| !c.is_control() && !c.is_whitespace())
}

fn existing_identities(
    store: &precept_store::SqliteStore,
    served_projects: &[String],
) -> Result<Vec<PrefIdentity>> {
    let mut existing = Vec::new();
    let mut scopes = vec![Scope::Global];
    scopes.extend(
        served_projects
            .iter()
            .map(|name| Scope::Project { name: name.clone() }),
    );
    for scope in scopes {
        let mut after_id = 0;
        loop {
            let page = store
                .operator_preferences(&scope, after_id)
                .map_err(|_| Error::Unavailable)?;
            existing.extend(
                page.records
                    .into_iter()
                    .map(|r| (r.scope, r.key, r.value, r.tags)),
            );
            match page.next_after_id {
                Some(next) if next > after_id => after_id = next,
                _ => break,
            }
        }
    }
    Ok(existing)
}

fn read_export_file(path: &Path) -> Result<Export> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Error::NotFound),
        Err(_) => return Err(Error::UnsafeRuntime),
        Ok(meta) => {
            if !meta.is_file() || meta.file_type().is_symlink() || meta.len() > MAX_BYTES {
                return Err(Error::InvalidRequest);
            }
        }
    }
    let mut file = precept_ipc::transport::open_private(path, false)?;
    let meta = file.metadata().map_err(|_| Error::Unavailable)?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(Error::InvalidRequest);
    }
    let mut buf = Vec::new();
    Read::by_ref(&mut file)
        .take(MAX_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|_| Error::Unavailable)?;
    parse_export(&buf).map_err(|err| match err {
        ExportParseError::TooLarge => Error::TooLarge,
        ExportParseError::Version => Error::Version,
        ExportParseError::InvalidFormat => Error::InvalidRequest,
    })
}

fn preference_identity(p: &Exported) -> Option<PrefIdentity> {
    let tags = canonical_tags(&p.tags)?;
    Some((p.scope.clone(), p.key.clone(), p.value.clone(), tags))
}

fn record_refusal(p: &Exported, effective_projects: &[String]) -> Option<&'static str> {
    if !matches!(p.status.as_str(), "confirmed" | "suggested") {
        return Some("status");
    }
    if let Scope::Project { name } = &p.scope {
        if !precept_ipc::valid_project(name) {
            return Some("invalid_scope");
        }
        if !effective_projects.iter().any(|candidate| candidate == name) {
            return Some("not_served");
        }
    }
    if canonical_tags(&p.tags).is_none() {
        return Some("tags");
    }
    if !text_valid(&p.key, 120) || !text_valid(&p.value, 4096) || !p.rule.valid() {
        return Some("invalid_record");
    }
    None
}

impl Profiles {
    fn plan_export_projects(
        &self,
        export: &Export,
        extra_project_names: impl Iterator<Item = String>,
    ) -> Vec<PlannedProject> {
        let (projects, roots, unavailable, moved, home, daemon_dirs, profile_dir) = {
            let s = self.state.lock().unwrap();
            (
                s.projects.clone(),
                s.roots.clone(),
                s.unavailable.clone(),
                s.moved.clone(),
                self.home.clone(),
                [self.runtime.clone(), self.state_dir.path().to_path_buf()],
                self.profile_path.parent().map(Path::to_path_buf),
            )
        };
        let mut planned_roots: Vec<PathBuf> = projects
            .values()
            .chain(roots.values())
            .chain(unavailable.values())
            .cloned()
            .collect();
        let mut seen_names: BTreeSet<String> = projects
            .keys()
            .chain(unavailable.keys())
            .map(|n| n.to_ascii_lowercase())
            .collect();
        let mut total_listed = projects.len() + unavailable.len();
        let mut listed_names = BTreeSet::new();
        let mut plans = Vec::new();
        let daemon_refs: Vec<&Path> = daemon_dirs.iter().map(PathBuf::as_path).collect();

        for p in &export.projects {
            listed_names.insert(p.name.clone());
            if roots.contains_key(&p.name) {
                plans.push(PlannedProject {
                    name: p.name.clone(),
                    op: PlannedProjectOp::Ready,
                });
                continue;
            }
            if moved.contains(&p.name) {
                plans.push(PlannedProject {
                    name: p.name.clone(),
                    op: PlannedProjectOp::Skip {
                        reason: "moved".into(),
                    },
                });
                continue;
            }
            if projects.contains_key(&p.name) {
                plans.push(PlannedProject {
                    name: p.name.clone(),
                    op: PlannedProjectOp::Register,
                });
                continue;
            }
            if unavailable.contains_key(&p.name) {
                plans.push(PlannedProject {
                    name: p.name.clone(),
                    op: PlannedProjectOp::Skip {
                        reason: "unavailable".into(),
                    },
                });
                continue;
            }
            if !precept_ipc::valid_project(&p.name) {
                plans.push(PlannedProject {
                    name: p.name.clone(),
                    op: PlannedProjectOp::Skip {
                        reason: "invalid_project".into(),
                    },
                });
                continue;
            }
            if !seen_names.insert(p.name.to_ascii_lowercase()) {
                plans.push(PlannedProject {
                    name: p.name.clone(),
                    op: PlannedProjectOp::Skip {
                        reason: "conflict".into(),
                    },
                });
                continue;
            }
            if total_listed >= crate::state::MAX_PROJECTS {
                plans.push(PlannedProject {
                    name: p.name.clone(),
                    op: PlannedProjectOp::Skip {
                        reason: "capacity".into(),
                    },
                });
                continue;
            }
            let cx = scope::Context {
                home: home.clone(),
                daemon: &daemon_refs,
                profile: profile_dir.as_deref(),
                projects: &planned_roots,
            };
            match scope::check_open(Path::new(&p.root), &cx) {
                Ok((root, repo)) => {
                    if planned_roots
                        .iter()
                        .any(|other| other.starts_with(&root) || root.starts_with(other))
                    {
                        plans.push(PlannedProject {
                            name: p.name.clone(),
                            op: PlannedProjectOp::Skip {
                                reason: "overlaps_project".into(),
                            },
                        });
                    } else {
                        planned_roots.push(root.clone());
                        total_listed += 1;
                        plans.push(PlannedProject {
                            name: p.name.clone(),
                            op: PlannedProjectOp::Add {
                                root,
                                identity: repo.root_identity().clone(),
                            },
                        });
                    }
                }
                Err(refusal) => {
                    plans.push(PlannedProject {
                        name: p.name.clone(),
                        op: PlannedProjectOp::Skip {
                            reason: refusal.code().to_owned(),
                        },
                    });
                }
            }
        }

        for name in extra_project_names {
            if !listed_names.contains(&name)
                && projects.contains_key(&name)
                && !roots.contains_key(&name)
                && !moved.contains(&name)
                && listed_names.insert(name.clone())
            {
                plans.push(PlannedProject {
                    name,
                    op: PlannedProjectOp::Register,
                });
            }
        }

        plans
    }

    /// Writes a versioned, owner-only Profile export into the daemon's state
    /// directory before an in-app update replaces binaries. Never overwrites.
    pub(super) fn export_profile(&self, authority: &Peer, params: Value) -> Result<Value> {
        if authority.access() != Access::Operator {
            return Err(Error::Unauthorized);
        }
        crate::decode::<crate::Empty>(params)?;
        let (store, roots) = self.read()?;

        let mut exported_projects = Vec::with_capacity(roots.len());
        let mut scopes = vec![Scope::Global];
        for (name, root) in &roots {
            exported_projects.push(ExportedProject {
                name: name.clone(),
                root: root.to_string_lossy().into_owned(),
            });
            scopes.push(Scope::Project { name: name.clone() });
        }

        let mut preferences = Vec::new();
        for scope in scopes {
            let mut after_id = 0;
            loop {
                let page = store
                    .operator_preferences(&scope, after_id)
                    .map_err(|_| Error::Unavailable)?;
                for r in page.records {
                    if preferences.len() == MAX_RECORDS {
                        return Err(Error::TooLarge);
                    }
                    preferences.push(Exported {
                        scope: r.scope,
                        key: r.key,
                        value: r.value,
                        tags: r.tags,
                        origin: r.origin,
                        status: r.status,
                        rule: r.rule,
                        enabled: r.enabled,
                    });
                }
                match page.next_after_id {
                    Some(next) if next > after_id => after_id = next,
                    _ => break,
                }
            }
        }

        let export = Export {
            format: FORMAT.into(),
            version: VERSION,
            projects: exported_projects,
            preferences,
            memory: Vec::new(),
            dropped: Vec::new(),
        };
        let raw = serde_json::to_vec_pretty(&export).map_err(|_| Error::Unavailable)?;
        let (compact_utc, created_at) = format_utc_compact(now_secs());
        let from_version = env!("CARGO_PKG_VERSION").to_owned();

        for seq in 0..100u32 {
            let Some(filename) = export_filename(&from_version, &compact_utc, seq) else {
                return Err(Error::Unavailable);
            };
            let path = self.state_dir.path().join(&filename);
            if std::fs::symlink_metadata(&path).is_ok() {
                continue;
            }
            let mut file = match precept_ipc::transport::new_private(&path) {
                Ok(file) => file,
                Err(_) if std::fs::symlink_metadata(&path).is_ok() => continue,
                Err(_) => return Err(Error::Unavailable),
            };
            let write_result = file.write_all(&raw).and_then(|_| file.sync_all());
            if let Err(err) = write_result {
                drop(file);
                let _ = std::fs::remove_file(&path);
                return Err(if err.kind() == std::io::ErrorKind::StorageFull {
                    Error::StorageFull
                } else {
                    Error::Unavailable
                });
            }
            let receipt = ExportReceipt {
                file: filename,
                from_version,
                created_at,
                rules: export.preferences.len(),
                projects: export.projects.len(),
            };
            return serde_json::to_value(receipt).map_err(|_| Error::Unavailable);
        }

        Err(Error::Conflict)
    }

    /// Checks whether an older-version pre-update export in the state directory
    /// should be offered for import (when the Profile was upgraded or is empty).
    pub(super) fn pending_export(&self, authority: &Peer, params: Value) -> Result<Value> {
        if authority.access() != Access::Operator {
            return Err(Error::Unauthorized);
        }
        crate::decode::<crate::Empty>(params)?;
        let (upgraded, binding) = {
            let s = self.state.lock().unwrap();
            if matches!(s.upgrade, Some(UpgradeStatus::Upgrading { .. })) {
                return Err(Error::Busy);
            }
            let Some(selected) = s.selected.as_ref() else {
                return Ok(json!({ "export": null }));
            };
            let binding = selected
                .reader()
                .map_err(storage_error)?
                .metadata()
                .map_err(|_| Error::Unavailable)?
                .binding;
            (
                matches!(s.upgrade, Some(UpgradeStatus::Completed { .. })),
                binding,
            )
        };
        let (store, roots) = match self.read() {
            Ok(pair) => pair,
            Err(Error::Busy) => return Err(Error::Busy),
            Err(_) => return Ok(json!({ "export": null })),
        };
        let empty = store.preference_count().map_err(|_| Error::Unavailable)? == 0;
        if !upgraded && !empty {
            return Ok(json!({ "export": null }));
        }

        let Ok(entries) = std::fs::read_dir(self.state_dir.path()) else {
            return Ok(json!({ "export": null }));
        };
        let mut candidates = Vec::new();
        for entry in entries.take(MAX_STATE_DIR_SCAN).flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some(meta) = parse_export_filename(&name) else {
                continue;
            };
            if !is_older_version(&meta.from_version, env!("CARGO_PKG_VERSION")) {
                continue;
            }
            candidates.push(meta);
        }
        candidates.sort_by(|a, b| {
            b.timestamp
                .cmp(&a.timestamp)
                .then_with(|| b.seq.cmp(&a.seq))
                .then_with(|| b.file.cmp(&a.file))
        });

        let served_projects: Vec<String> = roots.keys().cloned().collect();
        let existing = existing_identities(&store, &served_projects)?;

        for meta in candidates {
            let path = self.state_dir.path().join(&meta.file);
            let Ok(export) = read_export_file(&path) else {
                continue;
            };
            let project_plans = self.plan_export_projects(
                &export,
                export.preferences.iter().filter_map(|p| match &p.scope {
                    Scope::Project { name } => Some(name.clone()),
                    Scope::Global => None,
                }),
            );
            let mut effective_projects = served_projects.clone();
            let mut preview_projects = Vec::with_capacity(project_plans.len());
            for plan in &project_plans {
                let (action, reason) = match &plan.op {
                    PlannedProjectOp::Ready => (PendingProjectAction::Ready, None),
                    PlannedProjectOp::Register => {
                        if !effective_projects.contains(&plan.name) {
                            effective_projects.push(plan.name.clone());
                        }
                        (PendingProjectAction::Register, None)
                    }
                    PlannedProjectOp::Add { .. } => {
                        if !effective_projects.contains(&plan.name) {
                            effective_projects.push(plan.name.clone());
                        }
                        (PendingProjectAction::Add, None)
                    }
                    PlannedProjectOp::Skip { reason } => {
                        (PendingProjectAction::Skip, Some(reason.clone()))
                    }
                };
                preview_projects.push(PendingExportProject {
                    name: plan.name.clone(),
                    action,
                    reason,
                });
            }

            let indexes = file_indexes(&export);
            let mut seen_in_export: Vec<PrefIdentity> = Vec::new();
            let mut rules = Vec::new();
            let mut skipped = Vec::new();
            for (idx, p) in export.preferences.iter().enumerate() {
                let file_index = indexes[idx];
                if let Some(reason) = record_refusal(p, &effective_projects) {
                    skipped.push(PendingExportSkipped {
                        file_index,
                        reason: reason.into(),
                    });
                    continue;
                }
                let Some(identity) = preference_identity(p) else {
                    skipped.push(PendingExportSkipped {
                        file_index,
                        reason: "tags".into(),
                    });
                    continue;
                };
                if seen_in_export.contains(&identity) {
                    skipped.push(PendingExportSkipped {
                        file_index,
                        reason: "source_duplicate".into(),
                    });
                    continue;
                }
                seen_in_export.push(identity.clone());
                let exists = existing.contains(&identity);
                rules.push(PendingExportRule {
                    file_index,
                    scope: p.scope.clone(),
                    key: p.key.clone(),
                    value: p.value.clone(),
                    tags: identity.3,
                    origin: p.origin,
                    status: p.status.clone(),
                    rule: p.rule.clone(),
                    enabled: p.enabled,
                    exists,
                });
            }
            let mut dropped = export.dropped.clone();
            dropped.sort_unstable();
            for file_index in dropped {
                skipped.push(PendingExportSkipped {
                    file_index,
                    reason: "environment".into(),
                });
            }
            skipped.sort_by_key(|s| s.file_index);

            let total_importable = rules.iter().filter(|r| !r.exists).count();
            if total_importable == 0 {
                return Ok(json!({ "export": null }));
            }

            let mut pending = PendingExport {
                file: meta.file,
                from_version: meta.from_version,
                created_at: meta.created_at,
                binding,
                projects: preview_projects,
                rules,
                skipped,
                truncated: false,
                total_importable,
            };
            while serde_json::to_vec(&pending)
                .is_ok_and(|bytes| bytes.len() > MAX_PENDING_REPLY_BYTES)
            {
                pending.truncated = true;
                if !pending.skipped.is_empty() {
                    pending.skipped.pop();
                } else if !pending.rules.is_empty() {
                    pending.rules.pop();
                } else {
                    return Err(Error::TooLarge);
                }
            }
            return Ok(json!({ "export": pending }));
        }

        Ok(json!({ "export": null }))
    }

    /// Registers eligible projects and imports operator-selected rules from a
    /// pre-update Profile export file in the daemon state directory. Never deletes
    /// the export file.
    pub(super) fn import_export(
        &self,
        authority: &Peer,
        params: Value,
        hooks: &dyn Hooks,
    ) -> Result<Value> {
        if authority.access() != Access::Operator {
            return Err(Error::Unauthorized);
        }
        let p: ExportImportParams = crate::decode(params)?;
        if parse_export_filename(&p.file).is_none()
            || !valid_operation_prefix(&p.operation_id)
            || p.selected_indexes.is_empty()
            || p.selected_indexes.len() > MAX_RECORDS
        {
            return Err(Error::InvalidRequest);
        }

        let _sync = self.sync_lock.lock().unwrap();
        {
            let s = self.state.lock().unwrap();
            if matches!(s.upgrade, Some(UpgradeStatus::Upgrading { .. })) {
                return Err(Error::Busy);
            }
            let owner = s.owner.as_ref().ok_or(Error::Unavailable)?;
            if owner.binding() != p.binding {
                return Err(Error::Unauthorized);
            }
        }

        let export = read_export_file(&self.state_dir.path().join(&p.file))?;
        let selected_set: BTreeSet<usize> = p.selected_indexes.iter().copied().collect();
        let indexes = file_indexes(&export);
        let selected_project_names: Vec<String> = export
            .preferences
            .iter()
            .enumerate()
            .filter_map(|(idx, pref)| {
                if selected_set.contains(&indexes[idx])
                    && let Scope::Project { name } = &pref.scope
                {
                    Some(name.clone())
                } else {
                    None
                }
            })
            .collect();

        let project_plans = self.plan_export_projects(&export, selected_project_names.into_iter());
        let mut projects_registered = Vec::new();
        let mut projects_skipped = Vec::new();
        let mut added_for_hooks = Vec::new();

        for plan in project_plans {
            match plan.op {
                PlannedProjectOp::Ready => {}
                PlannedProjectOp::Register => {
                    let mut s = self.state.lock().unwrap();
                    let Some(root) = s.projects.get(&plan.name).cloned() else {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "not_found".into(),
                        });
                        continue;
                    };
                    let Some(identity) = s.identities.get(&plan.name).cloned() else {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "unsafe_path".into(),
                        });
                        continue;
                    };
                    if s.roots.contains_key(&plan.name) {
                        continue;
                    }
                    if s.moved.contains(&plan.name) {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "moved".into(),
                        });
                        continue;
                    }
                    if Repository::open_expected(&root, &identity).is_err_and(|_| true) {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "unsafe_path".into(),
                        });
                        continue;
                    }
                    match Self::register_root(&s, &plan.name, &root, &identity) {
                        Ok(_) => {
                            s.roots.insert(plan.name.clone(), root);
                            projects_registered.push(plan.name);
                        }
                        Err(_) => {
                            projects_skipped.push(UnregisteredProject {
                                name: plan.name,
                                reason: "conflict".into(),
                            });
                        }
                    }
                }
                PlannedProjectOp::Add { root, identity } => {
                    let mut s = self.state.lock().unwrap();
                    if s.projects
                        .keys()
                        .chain(s.unavailable.keys())
                        .any(|n| n.eq_ignore_ascii_case(&plan.name))
                    {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "conflict".into(),
                        });
                        continue;
                    }
                    if s.projects.len() + s.unavailable.len() >= crate::state::MAX_PROJECTS {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "capacity".into(),
                        });
                        continue;
                    }
                    let mut all: Vec<PathBuf> = s.projects.values().cloned().collect();
                    all.extend(s.roots.values().cloned());
                    all.extend(s.unavailable.values().cloned());
                    if all
                        .iter()
                        .any(|other| other.starts_with(&root) || root.starts_with(other))
                    {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "overlaps_project".into(),
                        });
                        continue;
                    }
                    if !Repository::open_expected(&root, &identity)
                        .is_ok_and(|repo| repo.path() == root)
                    {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "unsafe_path".into(),
                        });
                        continue;
                    }
                    let Some(selected) = s.selected.as_ref() else {
                        return Err(Error::Unavailable);
                    };
                    let reader = selected.reader().map_err(storage_error)?;
                    let already_in_profile = match reader.read_project(&plan.name) {
                        Ok(existing) => {
                            if existing.root.canonicalize().ok().as_ref() != Some(&root) {
                                projects_skipped.push(UnregisteredProject {
                                    name: plan.name,
                                    reason: "conflict".into(),
                                });
                                continue;
                            }
                            true
                        }
                        Err(precept_store::Error::UnknownProject) => false,
                        Err(_) => return Err(Error::Unavailable),
                    };
                    if !already_in_profile
                        && Self::register_root(&s, &plan.name, &root, &identity).is_err()
                    {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "conflict".into(),
                        });
                        continue;
                    }
                    let mut next_projects = s.projects.clone();
                    next_projects.insert(plan.name.clone(), root.clone());
                    let mut next_identities = s.identities.clone();
                    next_identities.insert(plan.name.clone(), identity);
                    let mut file = next_projects.clone();
                    file.extend(s.unavailable.clone());
                    let mut next_switches = s.switches.clone();
                    next_switches.reset(&plan.name);
                    if self
                        .state_dir
                        .save_projects(&file, &next_identities, &next_switches)
                        .is_err()
                    {
                        projects_skipped.push(UnregisteredProject {
                            name: plan.name,
                            reason: "io_failure".into(),
                        });
                        continue;
                    }
                    let withhold = next_switches.withheld.contains(&plan.name);
                    s.projects = next_projects;
                    s.identities = next_identities;
                    s.switches = next_switches;
                    s.roots.insert(plan.name.clone(), root);
                    projects_registered.push(plan.name.clone());
                    if !withhold {
                        added_for_hooks.push(plan.name);
                    }
                }
                PlannedProjectOp::Skip { reason } => {
                    projects_skipped.push(UnregisteredProject {
                        name: plan.name,
                        reason,
                    });
                }
            }
        }
        for name in added_for_hooks {
            let _ = hooks.added(&name);
        }

        let (store, roots) = self.read()?;
        let served_projects: Vec<String> = roots.keys().cloned().collect();
        let mut known = existing_identities(&store, &served_projects)?;

        let mut confirm_items = Vec::new();
        let mut suggest_items = Vec::new();
        let mut skipped = 0usize;

        for (idx, pref) in export.preferences.iter().enumerate() {
            let file_index = indexes[idx];
            if !selected_set.contains(&file_index) {
                continue;
            }
            if record_refusal(pref, &served_projects).is_some() {
                skipped += 1;
                continue;
            }
            let Some(identity) = preference_identity(pref) else {
                skipped += 1;
                continue;
            };
            if known.contains(&identity) {
                skipped += 1;
                continue;
            }
            known.push(identity.clone());
            let tags = identity.3;
            if pref.status == "confirmed" {
                confirm_items.push(ImportItem {
                    scope: pref.scope.clone(),
                    key: pref.key.clone(),
                    value: pref.value.clone(),
                    tags,
                    origin: pref.origin,
                    rule: pref.rule.clone(),
                    enabled: pref.enabled,
                });
            } else {
                suggest_items.push((
                    file_index,
                    Command::SuggestPreference {
                        scope: pref.scope.clone(),
                        key: pref.key.clone(),
                        value: pref.value.clone(),
                        tags,
                        origin: pref.origin,
                        rule: pref.rule.clone(),
                        expected: Expected::Absent,
                    },
                ));
            }
        }

        let mut confirmed = 0usize;
        let mut suggested = 0usize;

        // Partition confirmed rules into batches of at most MAX_BATCH with unique (scope, key).
        let mut batches: Vec<Vec<ImportItem>> = Vec::new();
        for item in confirm_items {
            let target_key = (item.scope.clone(), item.key.clone());
            if let Some(batch) = batches.iter_mut().find(|batch| {
                batch.len() < MAX_BATCH
                    && !batch.iter().any(|existing| {
                        (&existing.scope, &existing.key) == (&target_key.0, &target_key.1)
                    })
            }) {
                batch.push(item);
            } else {
                batches.push(vec![item]);
            }
        }

        let s = self.state.lock().unwrap();
        let owner = s.owner.as_ref().ok_or(Error::Unavailable)?;
        if owner.binding() != p.binding {
            return Err(Error::Unauthorized);
        }

        let verify_projects =
            |names: &BTreeSet<String>| -> std::result::Result<(), precept_write::Error> {
                let unsafe_root = || precept_write::Error::UnsafeWorkspace;
                let selected = s.selected.as_ref().ok_or_else(unsafe_root)?;
                let reader = selected.reader().map_err(|_| unsafe_root())?;
                for name in names {
                    let pinned = s
                        .roots
                        .get(name)
                        .or_else(|| s.projects.get(name))
                        .ok_or_else(unsafe_root)?;
                    let identity = s.identities.get(name).ok_or_else(unsafe_root)?;
                    let current =
                        Repository::open_expected(pinned, identity).map_err(|_| unsafe_root())?;
                    if current.path() != *pinned {
                        return Err(unsafe_root());
                    }
                    let project = reader.read_project(name).map_err(|_| unsafe_root())?;
                    let root = project.root.canonicalize().map_err(|_| unsafe_root())?;
                    if root != *pinned {
                        return Err(unsafe_root());
                    }
                }
                Ok(())
            };

        for (batch_idx, batch) in batches.into_iter().enumerate() {
            let count = batch.len();
            let batch_projects: BTreeSet<String> = batch
                .iter()
                .filter_map(|item| match &item.scope {
                    Scope::Project { name } => Some(name.clone()),
                    Scope::Global => None,
                })
                .collect();
            let request = precept_write::Request {
                version: 2,
                binding: p.binding.clone(),
                operation_id: format!("{}-c-{batch_idx}", p.operation_id),
                command: Command::ImportBatch {
                    items: batch,
                    channel: Channel::Desktop,
                    note: None,
                },
            };
            match owner.execute(&request, &|| verify_projects(&batch_projects)) {
                Ok(_) => confirmed += count,
                Err(_) => skipped += count,
            }
        }

        for (file_index, command) in suggest_items {
            let mut projects = BTreeSet::new();
            if let Command::SuggestPreference {
                scope: Scope::Project { name },
                ..
            } = &command
            {
                projects.insert(name.clone());
            }
            let request = precept_write::Request {
                version: 2,
                binding: p.binding.clone(),
                operation_id: format!("{}-s-{file_index}", p.operation_id),
                command,
            };
            match owner.execute(&request, &|| verify_projects(&projects)) {
                Ok(_) => suggested += 1,
                Err(_) => skipped += 1,
            }
        }

        let receipt = ExportImportReceipt {
            file: p.file,
            confirmed,
            suggested,
            skipped,
            projects_registered,
            projects_skipped,
        };
        serde_json::to_value(receipt).map_err(|_| Error::Unavailable)
    }
}
