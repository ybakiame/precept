//! The daemon's private `--state-dir` for an acceptance run: its project set.
//! Written
//! the way the daemon expects (0700 directory, 0600 files, strict JSON);
//! synthetic names and roots only.
use std::{io::Write, path::Path};

/// Writes `projects.json` (canonical roots).
pub fn write(dir: &Path, projects: &[(&str, &Path)]) {
    precept_ipc::transport::private_dir(dir, true).unwrap();
    let list: Vec<serde_json::Value> = projects
        .iter()
        .map(|(name, root)| {
            let root = root.canonicalize().unwrap();
            let identity = precept_core::repo_fs::Repository::identity(&root).unwrap();
            serde_json::json!({"name":name,"root":root,"identity":identity})
        })
        .collect();
    put(
        dir,
        "projects.json",
        serde_json::json!({"format":1,"projects":list}),
    );
}
fn put(dir: &Path, name: &str, body: serde_json::Value) {
    let path = dir.join(name);
    let _ = std::fs::remove_file(&path);
    precept_ipc::transport::new_private(&path)
        .unwrap()
        .write_all(body.to_string().as_bytes())
        .unwrap();
}
