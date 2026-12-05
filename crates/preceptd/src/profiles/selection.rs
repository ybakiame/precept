use super::*;
use crate::scope;
use precept_store::SqliteStore;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

pub(super) struct ScopeSnapshot {
    home: Option<PathBuf>,
    daemon: Vec<PathBuf>,
    profile: Option<PathBuf>,
    projects: Vec<PathBuf>,
}

impl ScopeSnapshot {
    pub(super) fn check_reason(&self, path: &Path) -> std::result::Result<PathBuf, &'static str> {
        let daemon: Vec<&Path> = self.daemon.iter().map(PathBuf::as_path).collect();
        scope::check_open(
            path,
            &scope::Context {
                home: self.home.clone(),
                daemon: &daemon,
                profile: self.profile.as_deref(),
                projects: &self.projects,
            },
        )
        .map(|(root, _)| root)
        .map_err(scope::Refusal::code)
    }
    pub(super) fn open(&self, path: &Path) -> Result<precept_core::repo_fs::Repository> {
        let daemon: Vec<&Path> = self.daemon.iter().map(PathBuf::as_path).collect();
        scope::check_open(
            path,
            &scope::Context {
                home: self.home.clone(),
                daemon: &daemon,
                profile: self.profile.as_deref(),
                projects: &self.projects,
            },
        )
        .map(|(_, repository)| repository)
        .map_err(|_| Error::UnsafeRuntime)
    }
}

impl Profiles {
    pub(super) fn validate_paths(&self, profile: Option<&Path>, roots: &Roots) -> Result<()> {
        if profile.is_some_and(|p| p.ancestors().any(|a| a.join(".git").exists())) {
            return Err(Error::UnsafeRuntime);
        }
        if profile.is_some_and(|p| p.starts_with(&self.runtime)) {
            return Err(Error::UnsafeRuntime);
        }
        for root in roots.values() {
            if self.runtime.starts_with(root)
                || root.starts_with(&self.runtime)
                || profile.is_some_and(|p| p.starts_with(root))
            {
                return Err(Error::UnsafeRuntime);
            }
        }
        Ok(())
    }
    /// The roots the selected Profile serves, and the projects it records at
    /// another root than the daemon's (`moved`): a project relocated while
    /// another Profile was selected. Those stay unserved for this Profile;
    /// selection never fails on them and never rewrites them on its own.
    pub(super) fn selected_roots(
        &self,
        selected: &Selected,
        projects: &Roots,
        identities: &Identities,
    ) -> Result<(Roots, BTreeSet<String>)> {
        let store = selected.reader().map_err(storage_error)?;
        let mut roots = Roots::new();
        let mut moved = BTreeSet::new();
        for (name, expected) in projects {
            match store.read_project(name) {
                Ok(p) => {
                    let Some(root) = p.root.canonicalize().ok().filter(|r| r == expected) else {
                        moved.insert(name.clone());
                        continue;
                    };
                    let identity = identities.get(name).ok_or(Error::UnsafeRuntime)?;
                    let repository =
                        precept_core::repo_fs::Repository::open_expected(&root, identity)
                            .map_err(|_| Error::UnsafeRuntime)?;
                    if repository.path() != expected || repository.path() != root {
                        return Err(Error::UnsafeRuntime);
                    }
                    roots.insert(name.clone(), root);
                }
                Err(precept_store::Error::UnknownProject) => (),
                Err(_) => return Err(Error::NotFound),
            }
        }
        self.validate_paths(Some(selected.path()), projects)?;
        Ok((roots, moved))
    }
    pub fn read(&self) -> Result<(SqliteStore, Roots)> {
        let s = self.state.lock().unwrap();
        let selected = s.selected.as_ref().ok_or(Error::Unavailable)?;
        Ok((selected.reader().map_err(storage_error)?, s.roots.clone()))
    }
    pub fn selected(&self) -> bool {
        self.state.lock().unwrap().selected.is_some()
    }
    pub(super) fn info(&self, s: &State) -> Result<Value> {
        let startup = self.state_dir.load_startup().ok().flatten();
        let Some(selected) = &s.selected else {
            // A suggestion for the operator's explicit create/select, inside the
            // daemon's own private state directory (so its parent always exists
            // and is private on this system). Never created or selected here.
            let suggested = self.state_dir.path().join(SUGGESTED_PROFILE);
            return Ok(json!({
                "selected":false,
                "startup_profile":startup.is_some(),
                "startup_failure":s.startup_failure,
                "suggested_path":suggested,
                "suggested_exists":suggested.exists(),
            }));
        };
        let remembered = startup.as_deref() == Some(selected.path());
        let binding = selected
            .reader()
            .map_err(storage_error)?
            .metadata()
            .map_err(|_| Error::Unavailable)?
            .binding;
        Ok(json!({
            "selected":true,
            "binding":binding,
            "remembered":remembered,
            "startup_profile":startup.is_some(),
            "startup_failure":s.startup_failure,
        }))
    }
    /// The daemon stops (a service stop, an update): wait for admitted writes,
    /// then release the write owner.
    pub fn release_for_stop(&self) {
        let _sync = self.sync_lock.lock().unwrap();
        self.state.lock().unwrap().owner = None;
    }
    /// The scope context for a candidate root: home, the daemon's directories,
    /// the selected Profile's directory and every other project root.
    pub(super) fn scope_snapshot(&self, s: &State) -> ScopeSnapshot {
        let mut projects: Vec<PathBuf> = s.projects.values().cloned().collect();
        projects.extend(s.roots.values().cloned());
        projects.extend(s.unavailable.values().cloned());
        ScopeSnapshot {
            home: self.home.clone(),
            daemon: vec![self.runtime.clone(), self.state_dir.path().to_path_buf()],
            profile: s
                .selected
                .as_ref()
                .and_then(|selected| selected.path().parent().map(Path::to_path_buf)),
            projects,
        }
    }
    /// Creates (optionally) and selects `path` with every check of an explicit
    /// selection. Used by `profile.create` / `profile.select` and at start.
    pub(super) fn select_into(&self, s: &mut State, path: &Path, create: bool) -> Result<()> {
        if s.selected.is_some() {
            return Err(Error::RestartRequired);
        }
        if !path.is_absolute()
            || !path
                .to_str()
                .is_some_and(|v| v.len() <= 32768 && !v.contains('\0'))
        {
            return Err(Error::InvalidRequest);
        }
        // Validate controls before the creator can publish anything.
        let parent = path
            .parent()
            .ok_or(Error::UnsafeRuntime)?
            .canonicalize()
            .map_err(|_| Error::UnsafeRuntime)?;
        let candidate = parent.join(path.file_name().ok_or(Error::UnsafeRuntime)?);
        self.validate_paths(Some(&candidate), &s.projects)?;
        if create {
            precept_write::Profile::create(path).map_err(storage_error)?;
        }
        let projects = s.projects.clone();
        let publish_selection = (|| {
            let selected = Arc::new(Selected::select(path).map_err(storage_error)?);
            let (roots, moved) = self.selected_roots(&selected, &projects, &s.identities)?;
            selected.reader().map_err(storage_error)?;
            // The daemon owns writes to the Profile it serves; each selection
            // advances the owner epoch, fencing requests from an earlier run.
            s.owner = Some(selected.acquire().map_err(storage_error)?);
            s.selected = Some(selected);
            s.roots = roots;
            s.moved = moved;
            Ok(())
        })();
        if create {
            publish_selection.map_err(|_| Error::OutcomeUnknown)
        } else {
            publish_selection
        }
    }
}
