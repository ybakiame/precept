//! Precept-marked blocks in a registered repository, written only on an
//! explicit Operator action: the AGENTS.md pointer and the Git exclude block.
//! A request names the digest of the file the operator previewed (or none for
//! an absent file); a file that changed since is refused. Writes use a private
//! temporary file and atomic same-directory publication, recheck expected bytes
//! before replacement, and keep the file's mode without serializing unrelated
//! concurrent editors.
use precept_core::{
    git_exclude,
    marked::Malformed,
    pointer,
    repo_fs::{FileRead, Repository},
};
use precept_ipc::Error;
use serde_json::{Value, json};
use std::{fs, path::Path};

/// The current file: absent, or its UTF-8 text. Links, directories, special
/// files and oversized files are refused.
fn read(root: &Repository, relative: &str) -> Result<Option<String>, Error> {
    let raw = match root.read_file(Path::new(relative), pointer::MAX_BYTES, pointer::MAX_BYTES) {
        Ok(raw) => raw,
        Err(FileRead::Missing) => return Ok(None),
        Err(FileRead::TooLarge) => return Err(Error::TooLarge),
        Err(_) => return Err(Error::UnsafeRuntime),
    };
    String::from_utf8(raw)
        .map(Some)
        .map_err(|_| Error::InvalidRequest)
}

fn write(
    root: &Repository,
    relative: &str,
    text: &str,
    current: Option<&str>,
) -> Result<(), Error> {
    let mode = root
        .open_file(Path::new(relative))
        .ok()
        .and_then(|file| file.metadata().ok())
        .map(|metadata| metadata.permissions());
    root.write_atomic(
        Path::new(relative),
        text.as_bytes(),
        mode,
        current.map(str::as_bytes),
    )
    .map_err(|error| match error {
        precept_core::repo_fs::OpenError::Conflict => Error::Conflict,
        precept_core::repo_fs::OpenError::Unsafe => Error::UnsafeRuntime,
        _ => Error::Unavailable,
    })
}

fn digest(current: &Option<String>) -> Value {
    current
        .as_ref()
        .map_or(Value::Null, |t| json!(pointer::digest(t.as_bytes())))
}

/// What the pointer looks like now and what applying would do.
pub fn status(root: &Repository) -> Result<Value, Error> {
    let current = read(root, pointer::FILE)?;
    let state = pointer::state(current.as_deref());
    Ok(json!({
        "path": pointer::FILE,
        "exists": current.is_some(),
        "sha256": digest(&current),
        "state": state.ok(),
        "malformed": state.is_err(),
        "block": pointer::block(),
    }))
}

/// One kind of Precept-marked block in a repository file.
struct Block {
    file: &'static str,
    upsert: fn(Option<&str>) -> Result<String, Malformed>,
    remove: fn(&str) -> Result<Option<String>, Malformed>,
}

/// Adds (`enabled`) or removes `block`, if the file is still the one the
/// operator previewed (`expected` digest, `None` for absent). Answers the
/// action taken.
fn block_apply(
    root: &Repository,
    block: Block,
    enabled: bool,
    expected: Option<&str>,
) -> Result<&'static str, Error> {
    let current = read(root, block.file)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let malformed = |_: Malformed| Error::InvalidRequest;
    Ok(if enabled {
        let next = (block.upsert)(current.as_deref()).map_err(malformed)?;
        if current.as_deref() == Some(next.as_str()) {
            "unchanged"
        } else {
            write(root, block.file, &next, current.as_deref())?;
            if current.is_some() {
                "updated"
            } else {
                "created"
            }
        }
    } else {
        match current.as_deref() {
            None => "unchanged",
            Some(text) => match (block.remove)(text).map_err(malformed)? {
                None => {
                    root.remove_file(Path::new(block.file))
                        .map_err(|_| Error::Unavailable)?;
                    "deleted"
                }
                Some(next) if next == text => "unchanged",
                Some(next) => {
                    write(root, block.file, &next, current.as_deref())?;
                    "removed"
                }
            },
        }
    })
}

/// Adds (`enabled`) or removes the pointer, if the file is still the one the
/// operator previewed (`expected` digest, `None` for absent).
pub fn apply(root: &Repository, enabled: bool, expected: Option<&str>) -> Result<Value, Error> {
    let block = Block {
        file: pointer::FILE,
        upsert: pointer::upsert,
        remove: pointer::remove,
    };
    let action = block_apply(root, block, enabled, expected)?;
    let mut out = status(root)?;
    out["action"] = json!(action);
    Ok(out)
}

/// Whether this checkout keeps its exclude file inside it (`.git` is a real
/// directory). A linked worktree's lives in the main repository: unsupported.
fn exclude_supported(root: &Repository) -> bool {
    fs::symlink_metadata(root.path().join(".git")).is_ok_and(|m| m.file_type().is_dir())
}

/// The Git exclude block, and how Git treats each machine-local file it
/// covers (`tracked`, `ignored`, `not_ignored`, or null when Git cannot say).
pub fn exclude_status(root: &Repository) -> Result<Value, Error> {
    let supported = exclude_supported(root);
    let current = if supported {
        read(root, git_exclude::FILE)?
    } else {
        None
    };
    let state = git_exclude::state(current.as_deref());
    let files: Vec<Value> = git_exclude::PATHS
        .iter()
        .map(|path| {
            json!({
                "path": path,
                "git": crate::worktree::local_file_git_state(root.path(), path),
            })
        })
        .collect();
    Ok(json!({
        "path": git_exclude::FILE,
        "supported": supported,
        "exists": current.is_some(),
        "sha256": digest(&current),
        "state": state.ok(),
        "malformed": state.is_err(),
        "block": git_exclude::block(),
        "files": files,
    }))
}

/// Adds (`enabled`) or removes the exclude block, as `apply` does the pointer.
pub fn exclude_apply(
    root: &Repository,
    enabled: bool,
    expected: Option<&str>,
) -> Result<Value, Error> {
    if !exclude_supported(root) {
        return Err(Error::InvalidRequest);
    }
    let block = Block {
        file: git_exclude::FILE,
        upsert: git_exclude::upsert,
        remove: git_exclude::remove,
    };
    let action = block_apply(root, block, enabled, expected)?;
    let mut out = exclude_status(root)?;
    out["action"] = json!(action);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previewed_digest_guards_every_write_and_links_are_refused() {
        let dir = precept_test_support::tempdir().unwrap();
        let root = dir.path();
        let repository = Repository::open(root).unwrap();
        let s = status(&repository).unwrap();
        assert_eq!(s["state"], "absent");
        assert_eq!(s["sha256"], Value::Null);
        let created = apply(&repository, true, None).unwrap();
        assert_eq!(created["action"], "created");
        assert_eq!(created["state"], "current");
        let digest = created["sha256"].as_str().unwrap().to_owned();
        assert_eq!(apply(&repository, true, None), Err(Error::Conflict));
        assert_eq!(
            apply(&repository, true, Some(&digest)).unwrap()["action"],
            "unchanged"
        );
        let removed = apply(&repository, false, Some(&digest)).unwrap();
        assert_eq!(removed["action"], "deleted");
        assert!(!root.join("AGENTS.md").exists());

        fs::write(root.join("AGENTS.md"), "# Rules\n").unwrap();
        let d = pointer::digest(b"# Rules\n");
        let added = apply(&repository, true, Some(&d)).unwrap();
        assert_eq!(added["action"], "updated");
        let text = fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(text.starts_with("# Rules\n\n<!-- precept:begin v1 -->"));
        let d = added["sha256"].as_str().unwrap().to_owned();
        assert_eq!(
            apply(&repository, false, Some(&d)).unwrap()["action"],
            "removed"
        );
        assert_eq!(
            fs::read_to_string(root.join("AGENTS.md")).unwrap(),
            "# Rules\n"
        );
        assert!(
            fs::read_dir(root).unwrap().count() == 1,
            "no temporary file left"
        );

        #[cfg(unix)]
        {
            fs::remove_file(root.join("AGENTS.md")).unwrap();
            std::os::unix::fs::symlink("/etc/hostname", root.join("AGENTS.md")).unwrap();
            assert_eq!(status(&repository), Err(Error::UnsafeRuntime));
            assert_eq!(apply(&repository, true, None), Err(Error::UnsafeRuntime));
        }
    }
}
