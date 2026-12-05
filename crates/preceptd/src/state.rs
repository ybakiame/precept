//! The daemon's own state directory (`--state-dir`): the project set and the
//! remembered startup Profile. Daemon-owned, private (precept-ipc's owner-only
//! checks), strict JSON with unknown fields refused, bounded, written
//! atomically. A file that is malformed, shared or oversized refuses the
//! start; the daemon never repairs or rewrites state to make itself start.
use precept_core::repo_fs::RootIdentity;
use precept_ipc::{
    Error, Result,
    transport::{new_private, open_private, private_dir},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    io::{Read, Write},
    path::{Path, PathBuf},
};

/// A defensive bound, not a product promise: it keeps a damaged or runaway file
/// from minting unbounded agent credentials and keeps per-request root checks
/// small. The real capacities are bounded elsewhere (IPC peers, Profile commits).
pub const MAX_PROJECTS: usize = 256;
pub const MAX_BUILTINS: usize = 128;
const MAX_FILE: u64 = 256 * 1024;
pub const PROJECTS: &str = "projects.json";
pub const STARTUP: &str = "startup.json";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectEntry {
    name: String,
    root: PathBuf,
    /// Persistent filesystem identity. Legacy entries without one stay unavailable.
    identity: Option<RootIdentity>,
    /// External agents may connect (its agent credential is published).
    /// Written explicitly; absent reads as shared.
    #[serde(default = "shared")]
    agents: bool,
    /// Agents may suggest rules for it (the operator's switch). Absent reads
    /// as off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    propose: bool,
    /// The pre-tool gate answers for it (the operator's switch). Absent
    /// reads as off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    gate: bool,
    /// The operator's display name for it; absent shows the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    /// Built-in rule ids explicitly enabled for this project.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    builtins: BTreeSet<String>,
    /// Built-in rule ids explicitly disabled for this project.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    builtins_off: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct BuiltinOverrides {
    pub on: BTreeSet<String>,
    pub off: BTreeSet<String>,
}
/// The operator's settings kept with the project set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Switches {
    /// External agents off (agent credential not published).
    pub withheld: BTreeSet<String>,
    /// Agents may suggest rules.
    pub proposers: BTreeSet<String>,
    /// The pre-tool gate answers for the project's hard rules.
    pub gated: BTreeSet<String>,
    /// Display names the operator gave (presentation only; never an identity).
    pub labels: BTreeMap<String, String>,
    pub builtin_defaults: BTreeSet<String>,
    pub builtin_overrides: BTreeMap<String, BuiltinOverrides>,
}
impl Switches {
    /// A project (re)joins or leaves: shared with agents, no suggestions, no gate,
    /// and no built-in overrides.
    pub fn reset(&mut self, name: &str) {
        self.withheld.remove(name);
        self.proposers.remove(name);
        self.gated.remove(name);
        self.labels.remove(name);
        self.builtin_overrides.remove(name);
    }

    pub fn effective_builtins(&self, project: &str) -> BTreeSet<String> {
        let mut effective = self.builtin_defaults.clone();
        if let Some(overrides) = self.builtin_overrides.get(project) {
            effective.extend(overrides.on.iter().cloned());
            effective.retain(|id| !overrides.off.contains(id));
        }
        effective
    }
}
/// The longest display name, in characters.
pub const MAX_LABEL: usize = 64;
/// A display name: trimmed, 1 to 64 characters, no control characters.
pub fn valid_label(label: &str) -> bool {
    let count = label.chars().count();
    (1..=MAX_LABEL).contains(&count)
        && label.trim() == label
        && !label.chars().any(char::is_control)
}
fn shared() -> bool {
    true
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectsFile {
    format: u32,
    projects: Vec<ProjectEntry>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    builtin_defaults: BTreeSet<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StartupFile {
    format: u32,
    profile: PathBuf,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    write_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    generation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartupSelection {
    pub profile: PathBuf,
    pub write_enabled: bool,
    pub profile_id: Option<String>,
    pub generation: Option<String>,
}

pub struct StateDir {
    dir: PathBuf,
}

impl StateDir {
    /// Opens (creating 0700 if absent) the private state directory. It must be
    /// absolute and outside any Git checkout.
    pub fn open(path: &Path) -> Result<Self> {
        if !path.is_absolute() {
            return Err(Error::UnsafeRuntime);
        }
        private_dir(path, true)?;
        let dir = path.canonicalize().map_err(|_| Error::UnsafeRuntime)?;
        if dir.ancestors().any(|a| a.join(".git").exists()) {
            return Err(Error::UnsafeRuntime);
        }
        Ok(Self { dir })
    }
    pub fn path(&self) -> &Path {
        &self.dir
    }
    pub(crate) fn read(&self, name: &str) -> Result<Option<String>> {
        self.read_bounded(name, MAX_FILE)
    }
    pub(crate) fn read_bounded(&self, name: &str, max: u64) -> Result<Option<String>> {
        let path = self.dir.join(name);
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(Error::UnsafeRuntime),
            Ok(_) => {}
        }
        let mut file = open_private(&path, false)?;
        if file.metadata().map_err(|_| Error::Unavailable)?.len() > max {
            return Err(Error::TooLarge);
        }
        let mut text = String::new();
        Read::by_ref(&mut file)
            .take(max + 1)
            .read_to_string(&mut text)
            .map_err(|_| Error::InvalidRequest)?;
        if text.len() as u64 > max {
            return Err(Error::TooLarge);
        }
        Ok(Some(text))
    }
    pub(crate) fn write(&self, name: &str, body: &[u8]) -> Result<()> {
        self.write_bounded(name, body, MAX_FILE)
    }
    pub(crate) fn write_bounded(&self, name: &str, body: &[u8], max: u64) -> Result<()> {
        if body.len() as u64 > max {
            return Err(Error::TooLarge);
        }
        let temporary = self.dir.join(format!(".{name}.{}.tmp", std::process::id()));
        let _ = std::fs::remove_file(&temporary);
        let written = new_private(&temporary).and_then(|mut f| {
            f.write_all(body)
                .and_then(|_| f.sync_all())
                .map_err(|_| Error::Unavailable)
        });
        if let Err(e) = written.and_then(|_| {
            std::fs::rename(&temporary, self.dir.join(name)).map_err(|_| Error::Unavailable)
        }) {
            let _ = std::fs::remove_file(&temporary);
            return Err(e);
        }
        Ok(())
    }

    /// The project set as written (names and absolute roots, not yet checked
    /// against the filesystem), and the names withheld from external agents.
    /// Absent file: no projects.
    /// The project set, the projects withheld from agents, and those whose
    /// agents may suggest rules.
    #[allow(clippy::type_complexity)]
    pub fn load_projects(
        &self,
    ) -> Result<(
        BTreeMap<String, PathBuf>,
        BTreeMap<String, RootIdentity>,
        Switches,
    )> {
        let Some(text) = self.read(PROJECTS)? else {
            return Ok(Default::default());
        };
        let file: ProjectsFile = serde_json::from_str(&text).map_err(|_| Error::InvalidRequest)?;
        if file.format != 1 || file.projects.len() > MAX_PROJECTS {
            return Err(Error::InvalidRequest);
        }
        let mut seen = HashSet::new();
        let mut projects = BTreeMap::new();
        let mut identities = BTreeMap::new();
        let mut switches = Switches {
            builtin_defaults: file.builtin_defaults,
            ..Switches::default()
        };
        if switches.builtin_defaults.len() > MAX_BUILTINS {
            return Err(Error::InvalidRequest);
        }
        retain_catalog_ids(&mut switches.builtin_defaults)?;
        for mut entry in file.projects {
            // Names collide case-insensitively, like their credential files.
            if !precept_ipc::valid_project(&entry.name)
                || !seen.insert(entry.name.to_ascii_lowercase())
                || !entry.root.is_absolute()
                || entry.root.to_str().is_none_or(|r| r.len() > 4096)
            {
                return Err(Error::InvalidRequest);
            }
            if !entry.agents {
                switches.withheld.insert(entry.name.clone());
            }
            if entry.propose {
                switches.proposers.insert(entry.name.clone());
            }
            if entry.gate {
                switches.gated.insert(entry.name.clone());
            }
            if let Some(label) = entry.label {
                if !valid_label(&label) {
                    return Err(Error::InvalidRequest);
                }
                switches.labels.insert(entry.name.clone(), label);
            }
            if entry.builtins.len() + entry.builtins_off.len() > MAX_BUILTINS {
                return Err(Error::InvalidRequest);
            }
            retain_catalog_ids(&mut entry.builtins)?;
            retain_catalog_ids(&mut entry.builtins_off)?;
            if !entry.builtins.is_empty() || !entry.builtins_off.is_empty() {
                switches.builtin_overrides.insert(
                    entry.name.clone(),
                    BuiltinOverrides {
                        on: entry.builtins,
                        off: entry.builtins_off,
                    },
                );
            }
            if let Some(identity) = entry.identity {
                identities.insert(entry.name.clone(), identity);
            }
            projects.insert(entry.name, entry.root);
        }
        Ok((projects, identities, switches))
    }
    pub fn save_projects(
        &self,
        projects: &BTreeMap<String, PathBuf>,
        identities: &BTreeMap<String, RootIdentity>,
        switches: &Switches,
    ) -> Result<()> {
        if projects.len() > MAX_PROJECTS || identities.len() > projects.len() {
            return Err(Error::Capacity);
        }
        let file = ProjectsFile {
            format: 1,
            builtin_defaults: switches.builtin_defaults.clone(),
            projects: projects
                .iter()
                .map(|(name, root)| {
                    let overrides = switches
                        .builtin_overrides
                        .get(name)
                        .cloned()
                        .unwrap_or_default();
                    ProjectEntry {
                        name: name.clone(),
                        root: root.clone(),
                        identity: identities.get(name).cloned(),
                        agents: !switches.withheld.contains(name),
                        propose: switches.proposers.contains(name),
                        gate: switches.gated.contains(name),
                        label: switches.labels.get(name).cloned(),
                        builtins: overrides.on,
                        builtins_off: overrides.off,
                    }
                })
                .collect(),
        };
        self.write(
            PROJECTS,
            &serde_json::to_vec_pretty(&file).map_err(|_| Error::Unavailable)?,
        )
    }

    /// The Profile and write restoration the operator explicitly chose at start.
    pub fn load_startup(&self) -> Result<Option<StartupSelection>> {
        let Some(text) = self.read(STARTUP)? else {
            return Ok(None);
        };
        let file: StartupFile = serde_json::from_str(&text).map_err(|_| Error::InvalidRequest)?;
        if file.format != 1 || !file.profile.is_absolute() {
            return Err(Error::InvalidRequest);
        }
        let identity_valid = match (&file.profile_id, &file.generation) {
            (Some(profile_id), Some(generation)) => [profile_id, generation].iter().all(|value| {
                value.len() == 32
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }),
            (None, None) => true,
            _ => false,
        };
        if !identity_valid {
            return Err(Error::InvalidRequest);
        }
        Ok(Some(StartupSelection {
            profile: file.profile,
            write_enabled: file.write_enabled,
            profile_id: file.profile_id,
            generation: file.generation,
        }))
    }
    pub fn save_startup(
        &self,
        profile: &Path,
        write_enabled: bool,
        profile_id: Option<&str>,
        generation: Option<&str>,
    ) -> Result<()> {
        if !profile.is_absolute() {
            return Err(Error::InvalidRequest);
        }
        let file = StartupFile {
            format: 1,
            profile: profile.to_path_buf(),
            write_enabled,
            profile_id: profile_id.map(str::to_owned),
            generation: generation.map(str::to_owned),
        };
        self.write(
            STARTUP,
            &serde_json::to_vec_pretty(&file).map_err(|_| Error::Unavailable)?,
        )
    }
    pub fn forget_startup(&self) -> Result<()> {
        match std::fs::remove_file(self.dir.join(STARTUP)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::Unavailable),
            _ => Ok(()),
        }
    }
}

fn retain_catalog_ids(ids: &mut BTreeSet<String>) -> Result<()> {
    if ids.iter().any(|id| !precept_core::contracts::valid_id(id)) {
        return Err(Error::InvalidRequest);
    }
    ids.retain(|id| precept_core::builtins::get(id).is_some());
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    fn scratch(name: &str) -> (precept_test_support::TempDir, StateDir) {
        let temp = precept_test_support::Builder::new()
            .prefix(name)
            .tempdir()
            .unwrap();
        let state = StateDir::open(&temp.path().join("state")).unwrap();
        (temp, state)
    }
    fn identity() -> RootIdentity {
        #[cfg(unix)]
        {
            RootIdentity::Unix {
                device: 1,
                inode: 2,
            }
        }
        #[cfg(windows)]
        {
            RootIdentity::Windows {
                volume: 1,
                index: 2,
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            RootIdentity::Path {
                path: PathBuf::from("/synthetic"),
            }
        }
    }
    #[test]
    fn projects_round_trip_privately_and_absent_means_none() {
        let (_t, s) = scratch("precept-state-rt-");
        assert!(s.load_projects().unwrap().0.is_empty());
        let mut p = BTreeMap::new();
        p.insert("alpha".to_string(), PathBuf::from("/home/u/alpha"));
        let all = BTreeSet::from(["alpha".to_string()]);
        let switches = Switches {
            withheld: all.clone(),
            proposers: all.clone(),
            gated: all,
            labels: BTreeMap::from([("alpha".to_string(), "Alpha · 主线".to_string())]),
            builtin_defaults: BTreeSet::from(["destructive-git-guard".into()]),
            builtin_overrides: BTreeMap::from([(
                "alpha".into(),
                BuiltinOverrides {
                    on: BTreeSet::from(["retry-memory-discipline".into()]),
                    off: BTreeSet::from(["destructive-git-guard".into()]),
                },
            )]),
        };
        let identities = BTreeMap::from([("alpha".to_string(), identity())]);
        s.save_projects(&p, &identities, &switches).unwrap();
        assert_eq!(
            s.load_projects().unwrap(),
            (p.clone(), identities.clone(), switches)
        );
        s.save_projects(&p, &identities, &Switches::default())
            .unwrap();
        assert_eq!(s.load_projects().unwrap().2, Switches::default());
        let mode = std::fs::metadata(s.path().join(PROJECTS))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            std::fs::read_dir(s.path()).unwrap().count(),
            1,
            "no temporary left"
        );
        s.save_startup(
            Path::new("/home/u/profile.sqlite3"),
            true,
            Some(&"a".repeat(32)),
            Some(&"b".repeat(32)),
        )
        .unwrap();
        assert_eq!(
            s.load_startup().unwrap().unwrap(),
            StartupSelection {
                profile: PathBuf::from("/home/u/profile.sqlite3"),
                write_enabled: true,
                profile_id: Some("a".repeat(32)),
                generation: Some("b".repeat(32)),
            }
        );
        s.forget_startup().unwrap();
        s.forget_startup().unwrap();
        assert!(s.load_startup().unwrap().is_none());
    }
    #[test]
    fn project_entries_with_only_builtins_keep_their_explicit_rules() {
        let (_t, s) = scratch("precept-state-builtins-");
        s.write(
            PROJECTS,
            br#"{"format":1,"projects":[{"name":"alpha","root":"/a","builtins":["retry-memory-discipline","unknown-rule"]}]}"#,
        )
        .unwrap();
        let (_, _, switches) = s.load_projects().unwrap();
        let enabled = BTreeSet::from(["retry-memory-discipline".into()]);
        assert!(switches.builtin_defaults.is_empty());
        assert!(switches.builtin_overrides["alpha"].off.is_empty());
        assert_eq!(switches.builtin_overrides["alpha"].on, enabled);
        assert_eq!(switches.effective_builtins("alpha"), enabled);
        assert!(switches.effective_builtins("beta").is_empty());
    }

    #[test]
    fn effective_builtins_merge_defaults_and_overrides_and_reset_only_the_project() {
        let mut switches = Switches {
            builtin_defaults: BTreeSet::from(["destructive-git-guard".into()]),
            builtin_overrides: BTreeMap::from([(
                "alpha".into(),
                BuiltinOverrides {
                    on: BTreeSet::from(["retry-memory-discipline".into()]),
                    off: BTreeSet::from(["destructive-git-guard".into()]),
                },
            )]),
            ..Switches::default()
        };
        assert_eq!(
            switches.effective_builtins("alpha"),
            BTreeSet::from(["retry-memory-discipline".into()])
        );
        assert_eq!(
            switches.effective_builtins("beta"),
            switches.builtin_defaults
        );
        switches.reset("alpha");
        assert!(switches.builtin_overrides.is_empty());
        assert_eq!(
            switches.effective_builtins("alpha"),
            switches.builtin_defaults
        );
    }

    #[test]
    fn malformed_shared_oversized_or_colliding_state_refuses() {
        let (_t, s) = scratch("precept-state-bad-");
        let put = |text: &str| {
            let _ = std::fs::remove_file(s.path().join(PROJECTS));
            let mut f = new_private(&s.path().join(PROJECTS)).unwrap();
            f.write_all(text.as_bytes()).unwrap();
        };
        for bad in [
            "not json",
            r#"{"format":2,"projects":[]}"#,
            r#"{"format":1,"projects":[],"extra":1}"#,
            r#"{"format":1,"projects":[{"name":"a","root":"relative"}]}"#,
            r#"{"format":1,"projects":[{"name":"../x","root":"/a"}]}"#,
            r#"{"format":1,"projects":[{"name":"a","root":"/a"},{"name":"A","root":"/b"}]}"#,
            r#"{"format":1,"projects":[{"name":"a","root":"/a","label":" padded "}]}"#,
            r#"{"format":1,"projects":[{"name":"a","root":"/a","label":""}]}"#,
            r#"{"format":1,"projects":[{"name":"a","root":"/a","builtins":["../bad"]}]}"#,
            r#"{"format":1,"projects":[{"name":"a","root":"/a","builtins_off":["../bad"]}]}"#,
            r#"{"format":1,"projects":[],"builtin_defaults":["../bad"]}"#,
        ] {
            put(bad);
            assert!(s.load_projects().is_err(), "{bad}");
        }
        let many: Vec<String> = (0..=MAX_PROJECTS)
            .map(|i| format!(r#"{{"name":"p{i}","root":"/p{i}"}}"#))
            .collect();
        put(&format!(
            r#"{{"format":1,"projects":[{}]}}"#,
            many.join(",")
        ));
        assert_eq!(s.load_projects().err(), Some(Error::InvalidRequest));
        put(r#"{"format":1,"projects":[]}"#);
        std::fs::set_permissions(
            s.path().join(PROJECTS),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        assert!(s.load_projects().is_err(), "a shared file refuses");
        let mut big = BTreeMap::new();
        for i in 0..=MAX_PROJECTS {
            big.insert(format!("p{i}"), PathBuf::from(format!("/p{i}")));
        }
        assert_eq!(
            s.save_projects(&big, &BTreeMap::new(), &Switches::default())
                .err(),
            Some(Error::Capacity)
        );
    }
    #[test]
    fn the_state_directory_must_be_private_absolute_and_outside_git() {
        let temp = precept_test_support::tempdir().unwrap();
        assert!(StateDir::open(Path::new("relative/state")).is_err());
        std::fs::create_dir(temp.path().join("repo")).unwrap();
        std::fs::create_dir(temp.path().join("repo/.git")).unwrap();
        assert!(StateDir::open(&temp.path().join("repo/state")).is_err());
        std::fs::create_dir(temp.path().join("open")).unwrap();
        std::fs::set_permissions(
            temp.path().join("open"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        assert!(StateDir::open(&temp.path().join("open")).is_err());
    }
}
