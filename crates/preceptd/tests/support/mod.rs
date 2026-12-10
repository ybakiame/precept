//! Owned synthetic roots and independent native daemons; never a default Profile.
use precept_ipc::{Client, Credential, Location};
use precept_write::{Binding, Command, Expected, Request, Scope};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command as Process, Stdio},
    thread,
    time::{Duration, Instant},
};
pub fn exe(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    // Standard cargo: the test binary lives in <target>/<profile>/deps/, so the
    // product binary is two levels up. This also honors a custom target dir.
    let current = std::env::current_exe().unwrap();
    if let Some(deps) = current.parent()
        && deps.file_name().is_some_and(|n| n == "deps")
        && let Some(target) = deps.parent()
    {
        let candidate = target.join(&file);
        if candidate.exists() {
            return candidate;
        }
    }
    // Shared-target cargo forks run the test binary outside deps/ but still write
    // product binaries to the workspace ./target/debug; resolve from the source tree.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(file)
}
#[allow(dead_code)]
pub fn file_uri(path: &Path) -> String {
    url::Url::from_file_path(path)
        .unwrap_or_else(|_| {
            panic!(
                "failed to convert test path to file URI: {}",
                path.display()
            )
        })
        .to_string()
}
pub fn private_bytes(path: &Path, bytes: &[u8]) {
    let mut f = precept_ipc::transport::new_private(path).unwrap();
    f.write_all(bytes).unwrap();
    f.sync_all().unwrap();
}
pub fn logical(path: &Path) -> Vec<u8> {
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let mut hash = Sha256::new();
    for q in [
        "SELECT * FROM acp_profile",
        "SELECT * FROM projects ORDER BY name",
        "SELECT * FROM preferences ORDER BY id",
        "SELECT * FROM acp_receipts ORDER BY commit_sequence",
        "SELECT * FROM acp_review_decisions ORDER BY id",
    ] {
        let mut s = db.prepare(q).unwrap();
        let n = s.column_count();
        for row in s
            .query_map([], |r| {
                (0..n)
                    .map(|i| r.get::<_, rusqlite::types::Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap()
        {
            hash.update(format!("{:?}", row.unwrap()));
        }
    }
    hash.finalize().to_vec()
}
/// The daemon's state for this test: the projects (`base/<name>`).
pub fn daemon_state(base: &Path, names: &[&str]) -> std::path::PathBuf {
    let dir = base.join("daemon-state");
    precept_ipc::transport::private_dir(&dir, true).unwrap();
    let projects: Vec<Value> = names
        .iter()
        .map(|name| {
            let root = base.join(name).canonicalize().unwrap();
            let identity = precept_core::repo_fs::Repository::identity(&root).unwrap();
            json!({"name":name,"root":root,"identity":identity})
        })
        .collect();
    replace_private(
        &dir.join("projects.json"),
        json!({"format":1,"projects":projects}),
    );
    dir
}
fn replace_private(path: &Path, value: Value) {
    let _ = std::fs::remove_file(path);
    let mut file = precept_ipc::transport::new_private(path).unwrap();
    std::io::Write::write_all(&mut file, value.to_string().as_bytes()).unwrap();
}
pub struct Daemon {
    pub child: Child,
    pub stderr_path: std::path::PathBuf,
    pub location: Location,
    pub runtime: tokio::runtime::Runtime,
}
impl Daemon {
    /// A daemon serving `profile` (`--profile`), or the default Profile in its
    /// state directory.
    pub fn launch(base: &Path, id: &str, profile: Option<&Path>) -> Self {
        daemon_state(base, &["alpha", "beta"]);
        Self::start(base, id, profile, true)
    }
    /// A daemon whose environment has no `HOME`: on Windows the integration
    /// reads must still find the user home through `%USERPROFILE%`.
    #[allow(dead_code)] // Used by the Windows-only regression.
    pub fn launch_without_home(base: &Path, id: &str, profile: Option<&Path>) -> Self {
        daemon_state(base, &["alpha", "beta"]);
        Self::start(base, id, profile, false)
    }
    /// Starts again on the state the previous daemon left (no rewrite).
    #[allow(dead_code)]
    pub fn relaunch(base: &Path, id: &str, profile: Option<&Path>) -> Self {
        Self::start(base, id, profile, true)
    }
    fn start(base: &Path, id: &str, profile: Option<&Path>, home: bool) -> Self {
        let runtime_dir = base.join(id);
        let endpoint = if cfg!(windows) {
            // A pipe name takes only ASCII letters, digits, '-' and '_'; a
            // default temp directory name starts with '.'.
            let tag: String = base
                .file_name()
                .unwrap()
                .to_string_lossy()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        c
                    } else {
                        '-'
                    }
                })
                .collect();
            format!("s2-{tag}-{id}")
        } else {
            runtime_dir
                .join("control.sock")
                .to_string_lossy()
                .into_owned()
        };
        let location = Location {
            runtime_dir,
            endpoint,
        };
        let mut command = Process::new(exe("preceptd"));
        command
            .arg("--runtime-dir")
            .arg(&location.runtime_dir)
            .arg("--endpoint")
            .arg(&location.endpoint);
        // The test's private base is the daemon user's home for scope checks.
        command
            .arg("--state-dir")
            .arg(base.join("daemon-state"))
            // The fixture base is the daemon user's home for scope checks
            // (the daemon reads %USERPROFILE% on Windows).
            .env("USERPROFILE", base);
        if let Some(profile) = profile {
            command.arg("--profile").arg(profile);
        }
        if home {
            command.env("HOME", base);
        }
        // stderr goes to a file so a refused start can say why.
        let stderr_path = base.join(format!("{id}.stderr"));
        let child = command
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(&stderr_path).unwrap())
            .spawn()
            .unwrap();
        Self {
            child,
            stderr_path,
            location,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
        }
    }
    pub fn ready(&mut self) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Ok(c) = precept_ipc::load_credential(
                &self.location,
                &self.location.runtime_dir.join("operator.cap"),
            ) && self.call(&c, "daemon.health", json!({})).is_ok()
            {
                return;
            }
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "synthetic daemon refused startup: {}",
                std::fs::read_to_string(&self.stderr_path).unwrap_or_default()
            );
            assert!(
                Instant::now() < deadline,
                "synthetic daemon readiness timeout"
            );
            thread::sleep(Duration::from_millis(15));
        }
    }
    pub fn credential(&self, name: &str) -> Credential {
        precept_ipc::load_credential(&self.location, &self.location.runtime_dir.join(name)).unwrap()
    }
    pub fn client(&self, c: &Credential) -> precept_ipc::Result<Client> {
        self.runtime.block_on(Client::connect(&self.location, c))
    }
    pub fn call(&self, c: &Credential, method: &str, params: Value) -> precept_ipc::Result<Value> {
        self.runtime.block_on(async {
            Client::connect(&self.location, c)
                .await?
                .request(method, params)
                .await
        })
    }
    pub fn control(&self, method: &str, params: Value) -> precept_ipc::Result<Value> {
        self.call(&self.credential("operator.cap"), method, params)
    }
    /// The selected Profile's write binding for this daemon run.
    pub fn binding(&self) -> Binding {
        let info = self.control("profile.info", json!({})).unwrap();
        serde_json::from_value(info["binding"].clone()).unwrap()
    }
    pub fn mutate(&self, b: &Binding, op: &str, command: Command) -> precept_ipc::Result<Value> {
        let request = Request {
            version: 2,
            binding: b.clone(),
            operation_id: op.into(),
            command,
        };
        self.call(
            &self.credential("operator.cap"),
            "profile.mutate",
            serde_json::to_value(request).unwrap(),
        )
    }
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    /// A service manager's stop: SIGTERM, then wait for the clean exit.
    #[cfg(unix)]
    #[allow(dead_code)] // Used by the projects tests only.
    pub fn terminate(&mut self) {
        let status = Process::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(status.success());
        let exit = self.child.wait().unwrap();
        assert!(exit.success(), "{exit}");
    }
}
impl Drop for Daemon {
    fn drop(&mut self) {
        self.kill();
    }
}
pub struct Fixture {
    pub daemon: Daemon,
    pub db: PathBuf,
    pub temp: precept_test_support::TempDir,
}
impl Fixture {
    /// A daemon serving a fresh Profile it created at start.
    pub fn created() -> Self {
        let temp = precept_test_support::Builder::new()
            .prefix("precept-s2-")
            .tempdir()
            .unwrap();
        for name in ["alpha", "beta"] {
            fs::create_dir(temp.path().join(name)).unwrap();
            fs::write(
                temp.path().join(name).join("AGENTS.md"),
                "Synthetic contract.\n",
            )
            .unwrap();
        }
        precept_ipc::transport::private_dir(&temp.path().join("state"), true).unwrap();
        let db = temp.path().join("state/profile.sqlite3");
        let mut daemon = Daemon::launch(temp.path(), "run-a", Some(&db));
        daemon.ready();
        Self { daemon, db, temp }
    }
    /// Stops the daemon and starts a new one under `id` on the same Profile.
    #[allow(dead_code)]
    pub fn restart(&mut self, id: &str) {
        self.daemon.kill();
        self.daemon = Daemon::relaunch(self.temp.path(), id, Some(&self.db));
        self.daemon.ready();
    }
    pub fn register(&self, _binding: &Binding, name: &str) -> Value {
        self.daemon
            .call(
                &self.daemon.credential("operator.cap"),
                "project.register",
                json!({"name":name}),
            )
            .unwrap()
    }
}
pub fn suggest() -> Command {
    Command::SuggestPreference {
        rule: Default::default(),
        scope: Scope::Global,
        key: "synthetic-key".into(),
        value: "synthetic-value".into(),
        tags: vec!["test".into()],
        origin: precept_core::operator::Origin::Agent,
        expected: Expected::Absent,
    }
}
