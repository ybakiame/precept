//! Shell-free, bounded on-demand Fingerprint v1 Git inspection.
use precept_core::{
    Project, Worktree, WorktreeInspector,
    fingerprint::{FingerprintV1, MAX_BYTES, MAX_UNTRACKED},
};
use std::future::Future;
use std::{
    io::{self, Read},
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command};

/// One request's Git inspection. Each Git process costs tens of
/// milliseconds on Windows, so an inspector runs the repository checks once,
/// in parallel, and answers HEAD, branch, the change count and the reviewed
/// rule files from one `git status`. Make one per request: nothing is kept
/// between requests, so a later read always sees the current worktree.
#[derive(Default)]
pub struct GitInspector {
    checks: std::sync::Mutex<Option<(PathBuf, Checks)>>,
    status: std::sync::Mutex<Option<(PathBuf, Option<Status>)>>,
}

/// Whether Git may be asked about `root` at all.
#[derive(Clone, Copy)]
struct Checks {
    /// `root` is the repository's top level.
    top: bool,
    /// No submodules and no configured external filter: `status` runs nothing.
    safe: bool,
}

/// `git status --porcelain=v2 --branch`, parsed.
struct Status {
    head: Option<String>,
    branch: Option<String>,
    /// Every changed path (index or worktree; untracked collapsed as Git
    /// shows them), a rename's original path included.
    paths: Vec<String>,
    /// Entries, as `--porcelain=v1` counts lines.
    entries: u64,
}

const STATUS_CAP: usize = 1 << 20;
const STEP: Duration = Duration::from_secs(4);

#[cfg(test)]
thread_local! {
    /// Git processes started on this thread (tests count spawns).
    static SPAWNED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Runs several read-only Git commands at once; each answer as `git_bytes`.
fn git_many(root: &Path, runs: &[(&[&str], usize)]) -> Vec<Option<Vec<u8>>> {
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return runs.iter().map(|_| None).collect();
    };
    runtime.block_on(async {
        // Polled together, so the processes run side by side.
        let mut pending: Vec<_> = runs
            .iter()
            .map(|(args, cap)| Box::pin(git_output(root, args, *cap, STEP)))
            .collect();
        let mut answers: Vec<Option<Option<Vec<u8>>>> = vec![None; runs.len()];
        std::future::poll_fn(|cx| {
            let mut done = true;
            for (future, answer) in pending.iter_mut().zip(answers.iter_mut()) {
                if answer.is_none() {
                    match future.as_mut().poll(cx) {
                        std::task::Poll::Ready(value) => *answer = Some(value),
                        std::task::Poll::Pending => done = false,
                    }
                }
            }
            if done {
                std::task::Poll::Ready(())
            } else {
                std::task::Poll::Pending
            }
        })
        .await;
        answers.into_iter().map(Option::flatten).collect()
    })
}

fn parse_status(raw: &[u8]) -> Option<Status> {
    let text = std::str::from_utf8(raw).ok()?;
    let mut status = Status {
        head: None,
        branch: None,
        paths: Vec::new(),
        entries: 0,
    };
    let mut records = text.split('\0').filter(|r| !r.is_empty());
    while let Some(record) = records.next() {
        if let Some(oid) = record.strip_prefix("# branch.oid ") {
            status.head = (oid != "(initial)").then(|| oid.to_owned());
        } else if let Some(head) = record.strip_prefix("# branch.head ") {
            // As `git branch --show-current`: empty when detached.
            status.branch = Some(if head == "(detached)" { "" } else { head }.to_owned());
        } else if record.starts_with('#') {
        } else {
            let (fields, renamed) = match record.as_bytes().first()? {
                b'1' => (9, false),
                b'2' => (10, true),
                b'u' => (11, false),
                b'?' | b'!' => (2, false),
                _ => return None,
            };
            status
                .paths
                .push(record.splitn(fields, ' ').nth(fields - 1)?.to_owned());
            if renamed {
                status.paths.push(records.next()?.to_owned());
            }
            status.entries += 1;
        }
    }
    Some(status)
}

impl GitInspector {
    /// The repository checks for `root`, once per inspector; `with` runs in
    /// the same round (read-only commands only) and is answered alongside.
    fn checks(&self, root: &Path, with: Option<(&[&str], usize)>) -> (Checks, Option<Vec<u8>>) {
        if let Some((seen, checks)) = self.checks.lock().unwrap().as_ref()
            && seen == root
        {
            let extra = with.and_then(|(args, cap)| git_many(root, &[(args, cap)]).pop()?);
            return (*checks, extra);
        }
        // Submodules may run filters; never ask Git about such a repository.
        let modules = root.join(".gitmodules").exists();
        let mut runs: Vec<(&[&str], usize)> = vec![(&["rev-parse", "--show-toplevel"], 65536)];
        if !modules {
            runs.push((&["config", "--includes", "--name-only", "--list"], 65536));
        }
        runs.extend(with);
        let mut answers = git_many(root, &runs).into_iter();
        let text =
            |raw: Option<Vec<u8>>| raw.map(|r| String::from_utf8_lossy(&r).trim().to_owned());
        let top = text(answers.next().flatten())
            .is_some_and(|top| Path::new(&top).canonicalize().ok() == root.canonicalize().ok());
        let safe =
            !modules && text(answers.next().flatten()).is_some_and(|keys| safe_config_keys(&keys));
        let extra = if with.is_some() {
            answers.next().flatten()
        } else {
            None
        };
        let checks = Checks { top, safe };
        *self.checks.lock().unwrap() = Some((root.to_owned(), checks));
        (checks, extra)
    }
    /// The whole repository's status, once per inspector, only when safe.
    fn status(&self, root: &Path) -> Option<Status> {
        if let Some((seen, status)) = self.status.lock().unwrap().as_ref()
            && seen == root
        {
            return status.as_ref().map(|s| Status {
                head: s.head.clone(),
                branch: s.branch.clone(),
                paths: s.paths.clone(),
                entries: s.entries,
            });
        }
        let raw = git_many(
            root,
            &[(
                &[
                    "status",
                    "--porcelain=v2",
                    "-z",
                    "--branch",
                    "--untracked-files=normal",
                ],
                STATUS_CAP,
            )],
        )
        .pop()
        .flatten();
        let status = raw.as_deref().and_then(parse_status);
        let copy = status.as_ref().map(|s| Status {
            head: s.head.clone(),
            branch: s.branch.clone(),
            paths: s.paths.clone(),
            entries: s.entries,
        });
        *self.status.lock().unwrap() = Some((root.to_owned(), copy));
        status
    }
}

fn git_bytes(root: &Path, args: &[&str], cap: usize, timeout: Duration) -> Option<Vec<u8>> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?
        .block_on(git_output(root, args, cap, timeout))
}
async fn git_output(root: &Path, args: &[&str], cap: usize, timeout: Duration) -> Option<Vec<u8>> {
    git_run(root, args, cap, timeout, &[0])
        .await
        .map(|(_, raw)| raw)
}
/// `git_output` that also accepts the listed exit codes, and reports which.
async fn git_run(
    root: &Path,
    args: &[&str],
    cap: usize,
    timeout: Duration,
    accept: &[i32],
) -> Option<(i32, Vec<u8>)> {
    let mut cmd = Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(key);
        }
    }
    cmd.env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-C",
        ])
        .arg(root)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(test)]
    SPAWNED.with(|n| n.set(n.get() + 1));
    let mut child = cmd.spawn().ok()?;
    let mut stdout = child.stdout.take()?.take(cap as u64 + 1);
    let mut stderr = child.stderr.take()?;
    let result = tokio::time::timeout(timeout, async {
        let read = async {
            let mut raw = Vec::new();
            stdout.read_to_end(&mut raw).await?;
            if raw.len() > cap {
                return Err(io::Error::other("bounded Git output exceeded"));
            }
            Ok(raw)
        };
        // Drain stderr concurrently without retaining private paths/diff/warnings.
        let mut sink = tokio::io::sink();
        let (raw, _, status) =
            tokio::try_join!(read, tokio::io::copy(&mut stderr, &mut sink), child.wait())?;
        match status.code() {
            Some(code) if accept.contains(&code) => Ok::<_, io::Error>((code, raw)),
            _ => Err(io::Error::other("Git unavailable")),
        }
    })
    .await
    .ok()
    .and_then(Result::ok);
    if result.is_none() {
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
    result
}
/// How Git treats a checkout-relative path Precept writes for this machine
/// only: `tracked` (already in the index, so ignore rules no longer apply),
/// `ignored`, or `not_ignored` (a commit could pick it up). `None` when Git
/// cannot answer. Neither command runs filters or hooks. The user's global
/// Git configuration is not read, so an exclude file named only there
/// (`core.excludesFile`) is not seen and the answer errs toward `not_ignored`.
pub(crate) fn local_file_git_state(root: &Path, relative: &str) -> Option<&'static str> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    runtime.block_on(async {
        let listed = ["ls-files", "-z", "--", relative];
        let checked = ["check-ignore", "-q", "--", relative];
        let (tracked, ignored) = tokio::join!(
            git_run(root, &listed, 4096, STEP, &[0]),
            git_run(root, &checked, 0, STEP, &[0, 1]),
        );
        if !tracked?.1.is_empty() {
            return Some("tracked");
        }
        Some(if ignored?.0 == 0 {
            "ignored"
        } else {
            "not_ignored"
        })
    })
}
/// Whether the configuration's key names (`config --name-only --list`) are
/// safe for `status`: read only names, and fail closed (the caller passes
/// nothing on a config/read/timeout error). External filters may execute
/// during status; do not run or silently override them.
fn safe_config_keys(keys: &str) -> bool {
    !keys.lines().any(|name| {
        let name = name.to_ascii_lowercase();
        name.starts_with("submodule.")
            || (name.starts_with("filter.")
                && (name.ends_with(".clean") || name.ends_with(".process")))
    })
}

fn raw_path(raw: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(Path::new(std::ffi::OsStr::from_bytes(raw)).to_owned())
    }
    #[cfg(windows)]
    {
        Some(PathBuf::from(std::str::from_utf8(raw).ok()?))
    }
}
fn target_bytes(path: &Path) -> Option<Vec<u8>> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Some(path.as_os_str().as_bytes().to_vec())
    }
    #[cfg(windows)]
    {
        // std::fs::read_link removes the Win32 verbatim prefix, while
        // Python os.readlink preserves the substitute-name spelling.
        let target = path.to_str()?;
        let target = if path.is_absolute() && !target.starts_with(r"\\?\") {
            if let Some(unc) = target.strip_prefix(r"\\") {
                format!(r"\\?\UNC\{unc}")
            } else {
                format!(r"\\?\{target}")
            }
        } else {
            target.to_owned()
        };
        Some(target.into_bytes())
    }
}
fn fingerprint_mode(path: &Path, metadata: &std::fs::Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = path;
        metadata.mode()
    }
    #[cfg(windows)]
    {
        let kind = if metadata.file_type().is_symlink() {
            0o120000
        } else {
            0o100000
        };
        let write = if metadata.permissions().readonly() {
            0
        } else {
            0o222
        };
        use std::os::windows::fs::FileTypeExt;
        let executable = metadata.file_type().is_symlink_dir()
            || path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                ["exe", "com", "bat", "cmd"]
                    .iter()
                    .any(|ext| s.eq_ignore_ascii_case(ext))
            });
        kind | 0o444 | write | if executable { 0o111 } else { 0 }
    }
}

pub(crate) fn confined_file(root: &Path, relative: &Path) -> Option<std::fs::File> {
    precept_core::repo_fs::Repository::open(root)
        .ok()?
        .open_file(relative)
        .ok()
}

/// Claim stamps need no branch name or change count. Use the exact v1
/// status bytes for both cleanliness and the digest, never across requests.
pub fn claim_state(
    root: &Path,
    diagnostics: &mut crate::diagnostics::Diagnostics,
) -> Option<String> {
    use crate::diagnostics::Phase;
    if !root.join(".git").exists() {
        return None;
    }
    let checks = diagnostics.measure(Phase::Safety, || {
        GitInspector::default().checks(root, None).0
    });
    if !checks.top || !checks.safe {
        return None;
    }
    let status = diagnostics.measure(Phase::Status, || fingerprint_status(root))?;
    if status.is_empty() {
        return Some("clean".into());
    }
    diagnostics
        .measure(Phase::Fingerprint, || {
            fingerprint_from_status(root, &status)
        })
        .map(|fp| format!("dirty:{fp}"))
}

fn fingerprint_status(root: &Path) -> Option<Vec<u8>> {
    git_bytes(
        root,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
        MAX_BYTES,
        Duration::from_secs(6),
    )
}
fn fingerprint_from_status(root: &Path, status: &[u8]) -> Option<String> {
    let timeout = Duration::from_secs(6);
    let diff = git_bytes(
        root,
        &[
            "diff",
            "--binary",
            "--no-ext-diff",
            "--no-textconv",
            "HEAD",
            "--",
        ],
        MAX_BYTES - status.len(),
        timeout,
    )?;
    let mut hash = FingerprintV1::new(status, &diff)?;
    // Preserve v1's exact NUL-record/prefix parsing (including rename records).
    let mut names: Vec<_> = status
        .split(|b| *b == 0)
        .filter_map(|v| v.strip_prefix(b"?? "))
        .collect();
    if names.len() > MAX_UNTRACKED {
        return None;
    }
    names.sort_unstable();
    let root = root.canonicalize().ok()?;
    for raw in names {
        let relative = raw_path(raw)?;
        if relative.is_absolute()
            || relative
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return None;
        }
        let file = root.join(&relative);
        if !file.parent()?.canonicalize().ok()?.starts_with(&root) {
            return None;
        }
        let metadata = file.symlink_metadata().ok()?;
        hash.untracked(raw, fingerprint_mode(&file, &metadata))?;
        if metadata.file_type().is_symlink() {
            hash.symlink_target(&target_bytes(&std::fs::read_link(&file).ok()?)?);
        } else if metadata.is_file() {
            if metadata.len() > hash.remaining() as u64 {
                return None;
            }
            let mut opened = confined_file(&root, &relative)?;
            if !opened.metadata().ok()?.is_file() {
                return None;
            }
            let mut chunk = [0u8; 65536];
            loop {
                let read = opened.read(&mut chunk).ok()?;
                if read == 0 {
                    break;
                }
                hash.regular_chunk(&chunk[..read])?;
            }
        } else {
            return None;
        }
    }
    Some(hash.finish())
}
impl WorktreeInspector for GitInspector {
    fn inspect(&self, p: &Project, include_fingerprint: bool) -> precept_core::Result<Worktree> {
        if !p.root.join(".git").exists() {
            return Ok(Worktree::default());
        }
        let (checks, _) = self.checks(&p.root, None);
        if !checks.top {
            return Ok(Worktree::default());
        }
        let status = if checks.safe {
            self.status(&p.root)
        } else {
            None
        };
        let (head, branch) = match &status {
            Some(s) => (s.head.clone(), s.branch.clone()),
            // No status to read them from: ask for exactly these two.
            None => {
                let mut answers = git_many(
                    &p.root,
                    &[
                        (&["rev-parse", "HEAD"], 65536),
                        (&["branch", "--show-current"], 65536),
                    ],
                )
                .into_iter()
                .map(|raw| raw.map(|r| String::from_utf8_lossy(&r).trim().to_owned()));
                (answers.next().flatten(), answers.next().flatten())
            }
        };
        let worktree_fingerprint = if checks.safe && include_fingerprint && head.is_some() {
            fingerprint_status(&p.root).and_then(|status| fingerprint_from_status(&p.root, &status))
        } else {
            None
        };
        Ok(Worktree {
            head,
            branch,
            dirty: status.as_ref().map(|s| s.entries > 0),
            change_count: status.as_ref().map(|s| s.entries),
            worktree_fingerprint,
        })
    }
    fn reviewed(&self, p: &Project, dir: &str) -> Option<std::collections::BTreeSet<String>> {
        if !p.root.join(".git").exists() {
            return None;
        }
        let names = |raw: Vec<u8>| -> Vec<String> {
            raw.split(|b| *b == 0)
                .filter(|s| !s.is_empty())
                .filter_map(|s| std::str::from_utf8(s).ok())
                .map(str::to_owned)
                .collect()
        };
        // The tracked files are listed in the checks' round (ls-files runs
        // nothing from the worktree).
        let (checks, tracked) = self.checks(&p.root, Some((&["ls-files", "-z", "--", dir], 65536)));
        if !checks.top || !checks.safe {
            return None;
        }
        let tracked = names(tracked?);
        let prefix = format!("{dir}/");
        // Index or worktree changes. Untracked files are never tracked, so
        // Git's collapsed untracked directories change nothing here.
        let changed: std::collections::BTreeSet<String> = self
            .status(&p.root)?
            .paths
            .into_iter()
            .filter(|path| path.starts_with(&prefix))
            .collect();
        Some(
            tracked
                .into_iter()
                .filter(|f| !changed.contains(f))
                .filter_map(|f| {
                    f.strip_prefix(&prefix)?
                        .strip_suffix(".md")
                        .filter(|id| !id.contains('/'))
                        .map(str::to_owned)
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};
    fn git_test(root: &Path, args: &[&str]) {
        let result = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success(), "synthetic Git setup failed");
    }
    fn repo() -> precept_test_support::TempDir {
        let dir = precept_test_support::tempdir().unwrap();
        git_test(dir.path(), &["init", "-q"]);
        git_test(dir.path(), &["config", "core.autocrlf", "false"]);
        git_test(dir.path(), &["config", "user.name", "Synthetic"]);
        git_test(
            dir.path(),
            &["config", "user.email", "synthetic@example.invalid"],
        );
        fs::write(dir.path().join("tracked.txt"), b"initial\n").unwrap();
        fs::write(dir.path().join("binary.bin"), [0, 1, 255, 0]).unwrap();
        git_test(dir.path(), &["add", "."]);
        git_test(dir.path(), &["commit", "-qm", "synthetic"]);
        dir
    }
    fn project(root: &Path) -> Project {
        Project {
            name: "synthetic".into(),
            root: root.to_owned(),
        }
    }
    #[test]
    fn claim_inspection_uses_one_status_and_only_diffs_dirty_checkouts() {
        use crate::diagnostics::{Diagnostics, Phase};
        let dir = repo();
        let root = dir.path();
        let mut clean = Diagnostics::default();
        SPAWNED.with(|n| n.set(0));
        assert_eq!(claim_state(root, &mut clean).as_deref(), Some("clean"));
        assert_eq!(SPAWNED.with(|n| n.get()), 3);
        assert!(!clean.phases.contains_key(&Phase::Fingerprint));
        for content in ["one", "two"] {
            fs::write(root.join("untracked.txt"), content).unwrap();
            let expected = format!("dirty:{}", observed(root).unwrap());
            SPAWNED.with(|n| n.set(0));
            let mut dirty = Diagnostics::default();
            assert_eq!(claim_state(root, &mut dirty), Some(expected));
            assert_eq!(SPAWNED.with(|n| n.get()), 4);
            assert_eq!(dirty.phases.len(), 3);
        }
        git_test(root, &["config", "filter.example.clean", "unused"]);
        assert_eq!(claim_state(root, &mut Diagnostics::default()), None);
    }
    fn observed(root: &Path) -> Option<String> {
        GitInspector::default()
            .inspect(&project(root), true)
            .unwrap()
            .worktree_fingerprint
    }
    /// Whether a fresh inspector would ask Git for `status` here.
    fn safe_git_config(root: &Path) -> bool {
        GitInspector::default().checks(root, None).0.safe
    }
    fn git_text(root: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }
    /// What the separate commands answered before one status served them all.
    fn separately(root: &Path) -> (Option<String>, Option<String>, u64) {
        let head = git_text(root, &["rev-parse", "--verify", "-q", "HEAD"]);
        let lines = git_text(
            root,
            &["status", "--porcelain=v1", "--untracked-files=normal"],
        );
        (
            (!head.is_empty()).then_some(head),
            Some(git_text(root, &["branch", "--show-current"])),
            lines.lines().count() as u64,
        )
    }
    fn answered(root: &Path) -> (Option<String>, Option<String>, u64) {
        let tree = GitInspector::default()
            .inspect(&project(root), false)
            .unwrap();
        (tree.head, tree.branch, tree.change_count.unwrap())
    }
    #[test]
    fn linked_checkout_registry_and_git_inspector_agree() {
        use precept_core::{git_head, repo_fs::Repository};
        let dir = repo();
        // Canonical already, and plain on Windows as `git worktree add` needs.
        let main = dir.path().to_path_buf();
        let linked = main.join("linked");
        git_test(
            &main,
            &[
                "worktree",
                "add",
                "-qb",
                "linked-testing",
                linked.to_str().unwrap(),
            ],
        );
        fs::write(linked.join("tracked.txt"), "linked commit\n").unwrap();
        git_test(&linked, &["commit", "-qam", "linked revision"]);
        let repository = Repository::open(&main).unwrap();
        let checkout = git_head::resolve_worktree(&repository, &linked).unwrap();
        assert_ne!(checkout.head, git_head::head(&repository));
        let tree = GitInspector::default()
            .inspect(&project(&checkout.root), true)
            .unwrap();
        assert_eq!(tree.head, checkout.head);
        assert_eq!(tree.branch, checkout.branch);
        assert_eq!(tree.dirty, Some(false));
        fs::write(linked.join("tracked.txt"), "uncommitted\n").unwrap();
        assert_eq!(
            GitInspector::default()
                .inspect(&project(&checkout.root), true)
                .unwrap()
                .dirty,
            Some(true)
        );
        git_test(
            &main,
            &["worktree", "remove", "--force", linked.to_str().unwrap()],
        );
        assert!(git_head::resolve_worktree(&repository, &linked).is_none());
    }

    #[test]
    fn one_status_answers_like_separate_commands_in_two_rounds_of_processes() {
        let dir = repo();
        let root = dir.path();
        let rules = root.join(".precept/rules");
        fs::create_dir_all(&rules).unwrap();
        for id in ["kept", "edited", "moved"] {
            fs::write(rules.join(format!("{id}.md")), id).unwrap();
        }
        git_test(root, &["add", "."]);
        git_test(root, &["commit", "-qm", "rules"]);
        assert_eq!(answered(root), separately(root));
        // Edited, staged new, renamed and untracked rules; an untracked folder.
        fs::write(rules.join("edited.md"), "changed").unwrap();
        fs::write(rules.join("staged.md"), "new").unwrap();
        git_test(root, &["add", ".precept/rules/staged.md"]);
        git_test(
            root,
            &["mv", ".precept/rules/moved.md", ".precept/rules/renamed.md"],
        );
        fs::write(rules.join("untracked.md"), "loose").unwrap();
        fs::create_dir_all(root.join("loose/deeper")).unwrap();
        fs::write(root.join("loose/deeper/a.txt"), "a").unwrap();
        fs::write(root.join("loose/b.txt"), "b").unwrap();
        assert_eq!(answered(root), separately(root));
        // A request reads the reviewed rules, then the repository facts.
        SPAWNED.with(|n| n.set(0));
        let git = GitInspector::default();
        let reviewed = git.reviewed(&project(root), ".precept/rules").unwrap();
        let tree = git.inspect(&project(root), false).unwrap();
        assert_eq!(reviewed, ["kept".to_owned()].into_iter().collect());
        assert_eq!(tree.dirty, Some(true));
        // toplevel, config and ls-files together, then one status.
        assert_eq!(SPAWNED.with(|n| n.get()), 4);
        // Detached and unborn heads read as before.
        git_test(root, &["add", "."]);
        git_test(root, &["commit", "-qm", "all"]);
        git_test(root, &["checkout", "--detach", "-q"]);
        assert_eq!(answered(root), separately(root));
        assert_eq!(answered(root).1.as_deref(), Some(""));
        let unborn = precept_test_support::tempdir().unwrap();
        git_test(unborn.path(), &["init", "-q"]);
        assert_eq!(answered(unborn.path()), separately(unborn.path()));
        assert_eq!(answered(unborn.path()).0, None);
    }
    #[test]
    fn v1_clean_staged_unstaged_binary_rename_unicode_and_head_branch() {
        let dir = repo();
        let root = dir.path();
        let clean = observed(root).unwrap();
        assert_eq!(
            clean,
            "869b578b87029f73beda1c4cf4a76a19645cf0b93a1d4f5aa324c4e5b49c6e1b"
        );
        let snapshot = GitInspector::default()
            .inspect(&project(root), false)
            .unwrap();
        assert!(snapshot.worktree_fingerprint.is_none());
        fs::write(root.join("tracked.txt"), b"unstaged\n").unwrap();
        let first = observed(root).unwrap();
        assert_ne!(clean, first);
        git_test(root, &["add", "tracked.txt"]);
        let staged = observed(root).unwrap();
        assert_ne!(first, staged);
        fs::write(root.join("tracked.txt"), b"different unstaged\n").unwrap();
        assert_ne!(first, observed(root).unwrap());
        let unstaged = observed(root).unwrap();
        fs::write(root.join("binary.bin"), [0, 5, 255, 3, 0]).unwrap();
        let binary = observed(root).unwrap();
        assert_ne!(unstaged, binary);
        git_test(root, &["mv", "tracked.txt", "renamed.txt"]);
        let renamed = observed(root).unwrap();
        assert_ne!(binary, renamed);
        fs::write(root.join("中文-🚀.txt"), "合成内容").unwrap();
        assert_ne!(renamed, observed(root).unwrap());
        git_test(root, &["add", "."]);
        git_test(root, &["commit", "-qm", "changed"]);
        assert_eq!(clean, observed(root).unwrap());
        git_test(root, &["checkout", "-qb", "synthetic-other"]);
        assert_eq!(clean, observed(root).unwrap());
        git_test(root, &["checkout", "--detach", "-q"]);
        assert_eq!(clean, observed(root).unwrap());
    }
    #[test]
    fn v1_untracked_same_name_count_changed_bytes_and_modes() {
        let dir = repo();
        let root = dir.path();
        let file = root.join("new.txt");
        fs::write(&file, b"first bytes").unwrap();
        let first = observed(root).unwrap();
        fs::write(&file, b"other bytes").unwrap();
        assert_ne!(first, observed(root).unwrap());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
            let executable = observed(root).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
            assert_ne!(executable, observed(root).unwrap());
        }
        for name in ["tool.exe", "UPPER.CMD", "plain"] {
            let before = observed(root).unwrap();
            fs::write(root.join(name), b"synthetic").unwrap();
            assert_ne!(before, observed(root).unwrap());
        }
        let writable = observed(root).unwrap();
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
        assert_ne!(writable, observed(root).unwrap());
        #[cfg(windows)]
        {
            let mut permissions = fs::metadata(&file).unwrap().permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            // Windows-only restoration of this owned fixture.
            permissions.set_readonly(false);
            fs::set_permissions(&file, permissions).unwrap();
        }
    }
    #[test]
    fn v1_aggregate_file_count_limits_and_missing_head() {
        let dir = repo();
        let root = dir.path();
        let status = git_bytes(
            root,
            &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
            MAX_BYTES,
            Duration::from_secs(6),
        )
        .unwrap();
        assert!(status.is_empty());
        fs::write(root.join("large"), vec![b'x'; MAX_BYTES]).unwrap();
        assert_eq!(observed(root), None);
        fs::remove_file(root.join("large")).unwrap();
        for i in 0..501 {
            fs::write(root.join(format!("file-{i:03}")), b"x").unwrap();
        }
        assert_eq!(observed(root), None);
        fs::remove_file(root.join("file-500")).unwrap();
        observed(root).unwrap();
        let empty = precept_test_support::tempdir().unwrap();
        git_test(empty.path(), &["init", "-q"]);
        assert_eq!(observed(empty.path()), None);
        let no_git = precept_test_support::tempdir().unwrap();
        assert_eq!(observed(no_git.path()), None);
    }
    #[cfg(unix)]
    #[test]
    fn v1_non_utf8_symlink_targets_and_unsafe_parent_do_not_read_outside() {
        use std::os::unix::{ffi::OsStrExt, fs::symlink};
        let dir = repo();
        let root = dir.path();
        let outside = precept_test_support::tempdir().unwrap();
        fs::write(outside.path().join("private"), b"OUTSIDE_MARKER").unwrap();
        symlink(outside.path().join("private"), root.join("link")).unwrap();
        let link = observed(root).unwrap();
        fs::write(outside.path().join("private"), b"CHANGED_OUTSIDE_MARKER").unwrap();
        assert_eq!(link, observed(root).unwrap());
        fs::write(
            root.join(std::ffi::OsStr::from_bytes(b"invalid-\xff")),
            b"raw bytes",
        )
        .unwrap();
        observed(root).unwrap();
        symlink(
            std::ffi::OsStr::from_bytes(b"target-\xfe"),
            root.join("raw-link"),
        )
        .unwrap();
        observed(root).unwrap();
        symlink(outside.path(), root.join("unsafe-parent")).unwrap();
        assert!(confined_file(root, Path::new("unsafe-parent/private")).is_none());
        assert!(confined_file(root, Path::new("../private")).is_none());
    }
    #[cfg(windows)]
    #[test]
    fn v1_windows_symlink_targets_modes_and_outside_parent() {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let dir = repo();
        let root = dir.path();
        let outside = precept_test_support::tempdir().unwrap();
        fs::write(outside.path().join("private"), b"OUTSIDE_MARKER").unwrap();
        symlink_file(outside.path().join("private"), root.join("link")).unwrap();
        observed(root).unwrap();
        symlink_file("tracked.txt", root.join("relative.exe")).unwrap();
        observed(root).unwrap();
        symlink_dir(outside.path(), root.join("unsafe-parent")).unwrap();
        assert!(confined_file(root, Path::new("unsafe-parent/private")).is_none());
        observed(root).unwrap();
    }
    #[test]
    fn configured_external_filter_is_refused_without_execution() {
        let dir = repo();
        let root = dir.path();
        git_test(
            root,
            &[
                "config",
                "filter.synthetic.clean",
                "UNTRUSTED_EXECUTABLE_MUST_NOT_RUN",
            ],
        );
        assert!(!safe_git_config(root));
        let snapshot = GitInspector::default()
            .inspect(&project(root), true)
            .unwrap();
        assert!(snapshot.worktree_fingerprint.is_none() && snapshot.dirty.is_none());
        git_test(root, &["config", "--unset", "filter.synthetic.clean"]);
        fs::write(
            root.join(".gitmodules"),
            b"synthetic unsupported submodules",
        )
        .unwrap();
        assert!(!safe_git_config(root));
        fs::remove_file(root.join(".gitmodules")).unwrap();
        git_test(root, &["config", "submodule.synthetic.active", "true"]);
        assert!(!safe_git_config(root));
    }
    #[test]
    fn a_local_file_reads_as_not_ignored_ignored_or_tracked() {
        let dir = repo();
        let root = dir.path();
        let file = ".qoder/settings.local.json";
        // Asked before the file exists, as a preview does.
        assert_eq!(local_file_git_state(root, file), Some("not_ignored"));
        fs::create_dir_all(root.join(".qoder")).unwrap();
        fs::write(root.join(file), b"{}\n").unwrap();
        assert_eq!(local_file_git_state(root, file), Some("not_ignored"));
        fs::write(
            root.join(".git/info/exclude"),
            b"/.qoder/settings.local.json\n",
        )
        .unwrap();
        assert_eq!(local_file_git_state(root, file), Some("ignored"));
        git_test(root, &["add", "-f", file]);
        assert_eq!(local_file_git_state(root, file), Some("tracked"));
        let plain = precept_test_support::tempdir().unwrap();
        assert_eq!(local_file_git_state(plain.path(), file), None);
    }

    #[test]
    fn git_output_overflow_deadline_and_stderr_are_bounded_and_reaped() {
        let dir = repo();
        let root = dir.path();
        assert!(git_bytes(root, &["log", "--oneline"], 1, Duration::from_secs(4)).is_none());
        // Tokio may poll an already-ready child before its expired timer.
        // A zero budget may therefore return the real result; it must never be corrupt.
        let expected = git_bytes(root, &["status"], 65536, Duration::from_secs(4)).unwrap();
        let immediate = git_bytes(root, &["status"], 65536, Duration::ZERO);
        assert!(immediate.is_none_or(|raw| raw == expected));
        // An endless built-in read exercises actual timeout/kill/reap without a
        // scheduler race, shell, executable fixture or repository mutation.
        #[cfg(unix)]
        assert!(
            git_bytes(
                root,
                &["hash-object", "/dev/zero"],
                65536,
                Duration::from_millis(30)
            )
            .is_none()
        );
        assert!(git_bytes(root, &["not-a-command"], 65536, Duration::from_secs(4)).is_none());
        assert!(git_bytes(root, &["rev-parse", "HEAD"], 65536, Duration::from_secs(4)).is_some());
    }
}
