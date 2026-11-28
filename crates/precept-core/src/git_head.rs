//! The commit a checkout's HEAD names, read from `.git` inside the pinned
//! root without running Git: `HEAD`, then its loose ref or `packed-refs`.
//! Cheap enough to stamp every recorded event. Anything it cannot read
//! exactly (a linked worktree whose `.git` is a file, an unborn branch, an
//! odd ref) is `None`, never a guess.
use crate::repo_fs::Repository;
use std::path::Path;

const MAX_HEAD: usize = 4 * 1024;
const MAX_PACKED: usize = 1024 * 1024;

/// The full object id HEAD resolves to, if it can be read exactly.
pub fn head(repository: &Repository) -> Option<String> {
    let read = |path: &str, max: usize| {
        repository
            .read_file(Path::new(path), max, max)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let head = read(".git/HEAD", MAX_HEAD)?;
    let head = head.trim_end_matches(['\n', '\r']);
    if object_id(head) {
        return Some(head.to_owned());
    }
    let name = head.strip_prefix("ref: ")?;
    if !ref_name(name) {
        return None;
    }
    if let Some(loose) = read(&format!(".git/{name}"), MAX_HEAD) {
        let loose = loose.trim_end_matches(['\n', '\r']);
        return object_id(loose).then(|| loose.to_owned());
    }
    read(".git/packed-refs", MAX_PACKED)?
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with('^'))
        .find_map(|l| {
            let (id, r) = l.split_once(' ')?;
            (r == name && object_id(id)).then(|| id.to_owned())
        })
}

/// A SHA-1 or SHA-256 object id in lowercase hex.
fn object_id(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A branch or tag ref under `refs/`, with plain components only.
fn ref_name(name: &str) -> bool {
    name.len() <= 256
        && name.starts_with("refs/")
        && name.split('/').all(|c| {
            !c.is_empty()
                && c != "."
                && c != ".."
                && !c.ends_with(".lock")
                && c.bytes().all(|b| b > b' ' && !b"~^:?*[\\".contains(&b))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn repo(head: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("r");
        fs::create_dir_all(root.join(".git/refs/heads")).unwrap();
        fs::write(root.join(".git/HEAD"), head).unwrap();
        let root = root.canonicalize().unwrap();
        (t, root)
    }
    const A: &str = "0123456789abcdef0123456789abcdef01234567";
    const B: &str = "89abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn head_follows_a_loose_or_packed_ref_or_is_detached() {
        let (_t, root) = repo("ref: refs/heads/dev\n");
        let open = || Repository::open(&root).unwrap();
        // An unborn branch names no commit.
        assert_eq!(head(&open()), None);
        fs::write(
            root.join(".git/packed-refs"),
            format!("# pack-refs with: peeled fully-peeled sorted\n{B} refs/heads/dev\n^{A}\n"),
        )
        .unwrap();
        assert_eq!(head(&open()).as_deref(), Some(B));
        // A loose ref wins over the packed one.
        fs::write(root.join(".git/refs/heads/dev"), format!("{A}\n")).unwrap();
        assert_eq!(head(&open()).as_deref(), Some(A));
        fs::write(root.join(".git/HEAD"), format!("{B}\n")).unwrap();
        assert_eq!(head(&open()).as_deref(), Some(B));
    }

    #[test]
    fn anything_unexpected_is_unknown() {
        for bad in [
            "ref: refs/heads/../../escape",
            "ref: refs/heads/dev.lock",
            "ref: HEAD",
            "ref: /etc/passwd",
            "not a ref",
            "0123",
            "0123456789ABCDEF0123456789ABCDEF01234567",
        ] {
            let (_t, root) = repo(bad);
            fs::write(root.join(".git/refs/heads/dev.lock"), format!("{A}\n")).unwrap();
            assert_eq!(head(&Repository::open(&root).unwrap()), None, "{bad}");
        }
        // A linked worktree's `.git` file points outside the root: unknown.
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("w");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(".git"), "gitdir: /elsewhere/.git/worktrees/w\n").unwrap();
        assert_eq!(
            head(&Repository::open(&root.canonicalize().unwrap()).unwrap()),
            None
        );
    }
}
