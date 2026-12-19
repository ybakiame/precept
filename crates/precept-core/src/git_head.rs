//! The commit a checkout's HEAD names, and bidirectional verification of
//! linked Git worktrees, read from `.git` inside the pinned root without
//! running Git. Cheap enough to stamp every recorded event. Anything it
//! cannot read or verify exactly is `None`, never a guess.
use crate::repo_fs::{Repository, RootIdentity};
use std::path::{Component, Path, PathBuf};

const MAX_HEAD: usize = 4 * 1024;
const MAX_PACKED: usize = 1024 * 1024;
const MAX_PATH_BYTES: usize = 4 * 1024;
const MAX_WORKTREES: usize = 64;
const MAX_FOLDER_CHARS: usize = 128;

/// A verified linked Git worktree of a registered repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedWorktree {
    /// Canonical root directory of the linked worktree.
    pub root: PathBuf,
    /// Persistent filesystem identity of `root`.
    pub identity: RootIdentity,
    /// Sanitized folder basename of `root` (relative to nothing private).
    pub folder: String,
    /// Current branch name (empty when detached), if read cleanly.
    pub branch: Option<String>,
    /// Full HEAD commit id, if read cleanly.
    pub head: Option<String>,
}

/// The full object id HEAD resolves to, if it can be read exactly.
pub fn head(repository: &Repository) -> Option<String> {
    head_and_branch(repository, ".git/HEAD", None).0
}

/// Return the branch only when the pinned repository still has the sampled commit.
pub fn branch_at(repository: &Repository, expected: &str) -> Option<String> {
    let (head, branch) = head_and_branch(repository, ".git/HEAD", None);
    branch.filter(|name| !name.is_empty() && head.as_deref() == Some(expected))
}

fn worktree_head_and_branch(main: &Repository, entry: &str) -> (Option<String>, Option<String>) {
    let head_rel = format!(".git/worktrees/{entry}/HEAD");
    let wt_prefix = format!(".git/worktrees/{entry}");
    head_and_branch(main, &head_rel, Some(&wt_prefix))
}

fn head_and_branch(
    repository: &Repository,
    head_path: &str,
    worktree_prefix: Option<&str>,
) -> (Option<String>, Option<String>) {
    let read = |path: &str, max: usize| {
        repository
            .read_file(Path::new(path), max, max)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let Some(head) = read(head_path, MAX_HEAD) else {
        return (None, None);
    };
    let head = head.trim_end_matches(['\n', '\r']);
    if object_id(head) {
        return (Some(head.to_owned()), Some(String::new()));
    }
    let Some(name) = head.strip_prefix("ref: ") else {
        return (None, None);
    };
    if !ref_name(name) {
        return (None, None);
    }
    let branch = Some(name.strip_prefix("refs/heads/").unwrap_or("").to_owned());
    let per_worktree = ["refs/bisect/", "refs/worktree/", "refs/rewritten/"]
        .iter()
        .any(|prefix| name.starts_with(prefix));
    let prefix = worktree_prefix.filter(|_| per_worktree).unwrap_or(".git");
    if let Some(loose) = read(&format!("{prefix}/{name}"), MAX_HEAD) {
        let loose = loose.trim_end_matches(['\n', '\r']);
        return (object_id(loose).then(|| loose.to_owned()), branch);
    }
    let packed = (!per_worktree)
        .then(|| read(".git/packed-refs", MAX_PACKED))
        .flatten()
        .and_then(|text| {
            text.lines()
                .filter(|l| !l.starts_with('#') && !l.starts_with('^'))
                .find_map(|l| {
                    let (id, r) = l.split_once(' ')?;
                    (r == name && object_id(id)).then(|| id.to_owned())
                })
        });
    (packed, branch)
}

/// Resolves whether `candidate` lies inside a verified linked Git worktree of
/// `main`. Verifies strictly from `main`'s own `.git/worktrees/<name>/gitdir`
/// registry AND the worktree's `.git` file pointing back to that exact entry.
/// Refuses symlinks, mismatched entries, bare repositories and submodules, and
/// bounds inspection to [`MAX_WORKTREES`] entries without scanning elsewhere.
pub fn resolve_worktree(main: &Repository, candidate: &Path) -> Option<LinkedWorktree> {
    let canon_candidate = canonical_candidate(candidate)?;

    // Refuse bare repositories, submodules and linked worktrees as main root:
    // the registered repository must hold a regular `.git` directory and HEAD.
    main.open_dir(Path::new(".git")).ok()?;
    main.open_file(Path::new(".git/HEAD")).ok()?;
    let main_git_dir = main.path().join(".git");

    let worktrees_dir = main.open_dir(Path::new(".git/worktrees")).ok()?;
    let mut entries = worktrees_dir
        .entries(MAX_WORKTREES, MAX_WORKTREES, |_| true)
        .ok()?;
    entries.sort_by(|a, b| a.name.cmp(&b.name));

    let mut matched: Option<LinkedWorktree> = None;
    for entry in entries {
        let Some(name) = entry.name.to_str() else {
            continue;
        };
        if !valid_worktree_entry(name) {
            continue;
        }
        let Some(wt) = verify_worktree_entry(main, &main_git_dir, name, &canon_candidate) else {
            continue;
        };
        if matched
            .as_ref()
            .is_none_or(|prev| wt.root.as_os_str().len() > prev.root.as_os_str().len())
        {
            matched = Some(wt);
        }
    }
    matched
}

fn verify_worktree_entry(
    main: &Repository,
    main_git_dir: &Path,
    name: &str,
    candidate: &Path,
) -> Option<LinkedWorktree> {
    // Every component under `.git/worktrees/<name>` is opened no-follow.
    let gitdir_raw = main
        .read_file(
            Path::new(&format!(".git/worktrees/{name}/gitdir")),
            MAX_PATH_BYTES,
            MAX_PATH_BYTES,
        )
        .ok()?;
    let gitdir_text = std::str::from_utf8(&gitdir_raw).ok()?;
    let gitdir_text = gitdir_text.trim_end_matches(['\n', '\r']);
    if gitdir_text.is_empty() || gitdir_text.contains('\0') {
        return None;
    }
    let entry_dir = main_git_dir.join("worktrees").join(name);
    let git_file_path = resolve_lexical(&entry_dir, Path::new(gitdir_text))?;
    if git_file_path.file_name().and_then(|s| s.to_str()) != Some(".git") {
        return None;
    }
    let wt_root_raw = git_file_path.parent()?;
    // Unix registry paths and the canonical candidate have the same prefix
    // syntax. On Windows Git may omit the verbatim prefix or vary path case.
    if cfg!(unix) && !candidate.starts_with(wt_root_raw) {
        return None;
    }
    // Validate the original spelling too, including components discarded by `..`.
    let gitdir = entry_dir.join(gitdir_text);
    let root = checked_directory(gitdir.parent()?)?;
    checkout_depth(&root, candidate)?;
    // Must contain a regular HEAD file (no symlinks).
    main.open_file(Path::new(&format!(".git/worktrees/{name}/HEAD")))
        .ok()?;
    // Git uses commondir for shared refs, objects and configuration.
    let common_raw = main
        .read_file(
            Path::new(&format!(".git/worktrees/{name}/commondir")),
            MAX_PATH_BYTES,
            MAX_PATH_BYTES,
        )
        .ok()?;
    let common = std::str::from_utf8(&common_raw)
        .ok()?
        .trim_end_matches(['\n', '\r']);
    if checked_directory(&entry_dir.join(common))? != main_git_dir {
        return None;
    }
    let wt_repo = Repository::open(&root).ok()?;
    if wt_repo.path() == main.path() {
        return None;
    }

    // Reverse check: `<wt>/.git` must be a regular non-symlink file whose
    // `gitdir:` points back to `<main>/.git/worktrees/<name>`.
    let dot_git_raw = wt_repo
        .read_file(Path::new(".git"), MAX_PATH_BYTES, MAX_PATH_BYTES)
        .ok()?;
    let dot_git_text = std::str::from_utf8(&dot_git_raw).ok()?;
    let dot_git_text = dot_git_text.trim_end_matches(['\n', '\r']);
    let back = dot_git_text.strip_prefix("gitdir: ")?;
    if back.is_empty() || back.contains('\0') {
        return None;
    }
    if checked_directory(&wt_repo.path().join(back))? != entry_dir {
        return None;
    }

    let folder: String = wt_repo
        .path()
        .file_name()?
        .to_str()?
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_FOLDER_CHARS)
        .collect();
    if folder.is_empty() {
        return None;
    }
    let (head, branch) = worktree_head_and_branch(main, name);
    Some(LinkedWorktree {
        root: wt_repo.path().to_path_buf(),
        identity: wt_repo.root_identity().clone(),
        folder,
        branch,
        head,
    })
}

fn valid_worktree_entry(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && !name.chars().any(char::is_control)
}

fn resolve_lexical(base: &Path, path: &Path) -> Option<PathBuf> {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    let mut prefix = PathBuf::new();
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for c in joined.components() {
        match c {
            Component::Prefix(_) | Component::RootDir => prefix.push(c.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(part) => parts.push(part),
        }
    }
    for part in parts {
        prefix.push(part);
    }
    (!prefix.as_os_str().is_empty()).then_some(prefix)
}

/// Canonical directory of a session, without following links.
pub fn canonical_candidate(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute()
        || path
            .to_str()
            .is_none_or(|s| s.len() > MAX_PATH_BYTES || s.contains('\0'))
        || path.components().any(|c| c == Component::ParentDir)
    {
        return None;
    }
    checked_directory(path)
}

/// Levels from a canonical session directory to its checkout root. A nested
/// Git marker ends the enclosing checkout's scope even if it cannot bind.
pub fn checkout_depth(root: &Path, candidate: &Path) -> Option<usize> {
    let relative = candidate.strip_prefix(root).ok()?;
    let depth = relative.components().count();
    for dir in candidate.ancestors().take(depth) {
        match std::fs::symlink_metadata(dir.join(".git")) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            _ => return None,
        }
    }
    Some(depth)
}

/// Resolves existing directory components in order so a parent traversal
/// cannot hide an intervening link or reparse point.
fn checked_directory(path: &Path) -> Option<PathBuf> {
    let mut cur = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::ParentDir if !cur.pop() => return None,
            Component::ParentDir => {}
            Component::CurDir => continue,
            Component::Prefix(_) | Component::RootDir => cur.push(comp.as_os_str()),
            Component::Normal(part) => {
                cur.push(part);
                let meta = std::fs::symlink_metadata(&cur).ok()?;
                if !meta.is_dir() || meta.file_type().is_symlink() {
                    return None;
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 {
                        return None;
                    }
                }
            }
        }
    }
    cur.canonicalize().ok()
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

    fn repo(head: &str) -> (precept_test_support::TempDir, std::path::PathBuf) {
        let t = precept_test_support::tempdir().unwrap();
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
        let t = precept_test_support::tempdir().unwrap();
        let root = t.path().join("w");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(".git"), "gitdir: /elsewhere/.git/worktrees/w\n").unwrap();
        assert_eq!(
            head(&Repository::open(&root.canonicalize().unwrap()).unwrap()),
            None
        );
    }

    #[test]
    fn linked_worktree_verifies_bidirectionally_and_refuses_forgeries() {
        let (t, main_root) = repo("ref: refs/heads/main\n");
        fs::write(main_root.join(".git/refs/heads/main"), format!("{A}\n")).unwrap();
        fs::write(main_root.join(".git/refs/heads/feat"), format!("{B}\n")).unwrap();

        let base = t.path().canonicalize().unwrap();
        let wt_root = base.join("wt-feat");
        fs::create_dir_all(wt_root.join("src")).unwrap();
        let entry_dir = main_root.join(".git/worktrees/wt-feat");
        fs::create_dir_all(&entry_dir).unwrap();
        fs::write(
            entry_dir.join("gitdir"),
            format!("{}\n", wt_root.join(".git").display()),
        )
        .unwrap();
        fs::write(entry_dir.join("HEAD"), "ref: refs/heads/feat\n").unwrap();
        fs::write(entry_dir.join("commondir"), "../..\n").unwrap();
        fs::write(
            wt_root.join(".git"),
            format!("gitdir: {}\n", entry_dir.display()),
        )
        .unwrap();

        let main_repo = Repository::open(&main_root).unwrap();
        // Both root and nested subdir resolve to the linked worktree.
        let found = resolve_worktree(&main_repo, &wt_root.join("src")).unwrap();
        assert_eq!(found.root, wt_root);
        assert_eq!(found.folder, "wt-feat");
        assert_eq!(found.branch.as_deref(), Some("feat"));
        assert_eq!(found.head.as_deref(), Some(B));
        fs::write(entry_dir.join("commondir"), "..\n").unwrap();
        assert_eq!(resolve_worktree(&main_repo, &wt_root), None);
        fs::write(entry_dir.join("commondir"), "../..\n").unwrap();

        // Forged `.git` file pointing into main's git dir without a registry entry.
        let forged = base.join("forged");
        fs::create_dir_all(&forged).unwrap();
        fs::write(
            forged.join(".git"),
            format!("gitdir: {}\n", entry_dir.display()),
        )
        .unwrap();
        assert_eq!(resolve_worktree(&main_repo, &forged), None);

        // Registry entry whose `gitdir` points elsewhere (mismatch).
        let elsewhere = base.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(
            elsewhere.join(".git"),
            format!(
                "gitdir: {}\n",
                main_root.join(".git/worktrees/other").display()
            ),
        )
        .unwrap();
        let bad_entry = main_root.join(".git/worktrees/bad");
        fs::create_dir_all(&bad_entry).unwrap();
        fs::write(
            bad_entry.join("gitdir"),
            format!("{}\n", elsewhere.join(".git").display()),
        )
        .unwrap();
        fs::write(bad_entry.join("HEAD"), format!("{A}\n")).unwrap();
        assert_eq!(resolve_worktree(&main_repo, &elsewhere), None);

        // Symlinked worktree path is refused.
        #[cfg(unix)]
        {
            let link = base.join("wt-link");
            std::os::unix::fs::symlink(&wt_root, &link).unwrap();
            assert_eq!(resolve_worktree(&main_repo, &link), None);
            assert_eq!(resolve_worktree(&main_repo, &link.join("src")), None);
            fs::write(
                wt_root.join(".git"),
                format!("gitdir: {}/../r/.git/worktrees/wt-feat\n", link.display()),
            )
            .unwrap();
            assert_eq!(resolve_worktree(&main_repo, &wt_root), None);
            fs::write(
                wt_root.join(".git"),
                format!("gitdir: {}\n", entry_dir.display()),
            )
            .unwrap();
        }

        // Removing the registry entry stops serving it.
        fs::remove_file(entry_dir.join("gitdir")).unwrap();
        assert_eq!(resolve_worktree(&main_repo, &wt_root), None);
    }

    #[test]
    fn bare_and_submodule_layouts_are_refused() {
        let t = precept_test_support::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        // Bare repo: HEAD directly in root, no `.git` dir.
        let bare = base.join("bare.git");
        fs::create_dir_all(bare.join("worktrees/w")).unwrap();
        fs::write(bare.join("HEAD"), format!("{A}\n")).unwrap();
        let wt = base.join("w");
        fs::create_dir_all(&wt).unwrap();
        fs::write(
            bare.join("worktrees/w/gitdir"),
            format!("{}\n", wt.join(".git").display()),
        )
        .unwrap();
        fs::write(
            wt.join(".git"),
            format!("gitdir: {}\n", bare.join("worktrees/w").display()),
        )
        .unwrap();
        assert_eq!(
            resolve_worktree(&Repository::open(&bare).unwrap(), &wt),
            None
        );

        // Submodule layout: `.git` is a file pointing into `modules/`.
        let (_t2, main_root) = repo("ref: refs/heads/main\n");
        let sub = base.join("sub");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(main_root.join(".git/modules/sub")).unwrap();
        fs::write(
            sub.join(".git"),
            format!("gitdir: {}\n", main_root.join(".git/modules/sub").display()),
        )
        .unwrap();
        assert_eq!(
            resolve_worktree(&Repository::open(&main_root).unwrap(), &sub),
            None
        );
    }
}
