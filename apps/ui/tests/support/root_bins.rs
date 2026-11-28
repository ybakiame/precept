//! The root workspace's binaries (`preceptd`, `precept`, `precept-mcp`) that
//! the real-daemon tests start. They are built once per test process and
//! found in the root workspace's actual Cargo target directory, so a shared
//! or relocated target directory never leaves a test running a stale daemon.
//! `PRECEPT_TEST_BIN_DIR` names a directory of prebuilt binaries instead.
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

pub fn bin(name: &str) -> PathBuf {
    dir().join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

fn dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(dir) = std::env::var_os("PRECEPT_TEST_BIN_DIR") {
            return PathBuf::from(dir);
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let cargo = option_env!("CARGO").unwrap_or("cargo");
        let built = Command::new(cargo)
            .current_dir(&root)
            .args(["build", "--locked", "-p", "preceptd", "-p", "precept"])
            .args(["-p", "precept-mcp"])
            .status()
            .expect("cargo runs");
        assert!(built.success(), "building the root binaries failed");
        let metadata = Command::new(cargo)
            .current_dir(&root)
            .args(["metadata", "--format-version", "1", "--no-deps"])
            .output()
            .expect("cargo metadata runs");
        assert!(metadata.status.success(), "cargo metadata failed");
        let value: serde_json::Value =
            serde_json::from_slice(&metadata.stdout).expect("cargo metadata is JSON");
        PathBuf::from(
            value["target_directory"]
                .as_str()
                .expect("cargo metadata names the target directory"),
        )
        .join("debug")
    })
}
