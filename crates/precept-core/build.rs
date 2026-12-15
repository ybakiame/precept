//! Build provenance only. Git is never invoked at runtime for this identity.
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .current_dir("../..")
        .arg("--no-optional-locks")
        .args(args)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    for name in ["GITHUB_WORKFLOW", "GITHUB_REF", "GITHUB_SHA"] {
        println!("cargo::rerun-if-env-changed={name}");
    }
    // A source archive inside another checkout must not inherit its parent HEAD.
    let root = std::path::Path::new("../..");
    if !root.join(".git").exists() {
        return;
    }
    if let Some(files) = git(&["ls-files", "-z"]) {
        for path in files.split_terminator('\0') {
            if !path.contains(['\r', '\n']) && root.join(path).is_file() {
                println!("cargo::rerun-if-changed=../../{path}");
            }
        }
    }
    let mut refs = vec!["HEAD".to_owned(), "index".to_owned()];
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        refs.push(branch);
    }
    for name in refs {
        if let Some(path) = git(&["rev-parse", "--path-format=absolute", "--git-path", &name])
            && !path.contains(['\r', '\n'])
            && std::path::Path::new(&path).exists()
        {
            println!("cargo::rerun-if-changed={path}");
        }
    }
    let Some(sha) = git(&["rev-parse", "--verify", "HEAD"]) else {
        return;
    };
    if !matches!(sha.len(), 40 | 64) || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return;
    }
    println!("cargo::rustc-env=PRECEPT_SOURCE_REV={sha}");
    if let Some(status) = git(&["status", "--porcelain", "--untracked-files=normal"]) {
        println!(
            "cargo::rustc-env=PRECEPT_SOURCE_DIRTY={}",
            !status.is_empty()
        );
        if status.is_empty()
            && std::env::var("GITHUB_WORKFLOW").as_deref() == Ok("Release")
            && std::env::var("GITHUB_REF").as_deref()
                == Ok(concat!("refs/tags/v", env!("CARGO_PKG_VERSION")))
            && std::env::var("GITHUB_SHA").ok() == Some(sha)
        {
            println!("cargo::rustc-env=PRECEPT_RELEASE_BUILD=1");
        }
    }
}
