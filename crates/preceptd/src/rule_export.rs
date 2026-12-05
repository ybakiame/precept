//! A confirmed project convention written as a repository rule file
//! (`.precept/rules/<id>.md`), only on an explicit Operator action after a
//! preview of the exact text (and, for an existing file, of the change).
//! Updating an existing file keeps what only the file holds (allowed values,
//! checks, guards); a file that does not parse is never touched. Removal
//! takes back only a file still exactly as Precept would write it. Nothing
//! is committed: the operator reviews and commits the file.
use precept_core::{
    Preference, Scope, Status,
    contracts::{self, MAX_BYTES},
    operator::{AppliesTo, Enforcement, PRIORITY_MAX, PRIORITY_MIN, canonical_tags},
    pointer::digest,
    repo_fs::{FileRead, Repository},
};
use precept_ipc::Error;
use serde::Deserialize;
use serde_json::{Value, json};
#[cfg(test)]
use std::fs;
use std::path::Path;

/// The confirmed project convention `id` of `project`, or `NotFound`.
pub fn convention(prefs: Vec<Preference>, project: &str, id: u64) -> Result<Preference, Error> {
    prefs
        .into_iter()
        .find(|p| {
            p.id == id
                && p.status == Status::Confirmed
                && p.scope == Scope::Project
                && p.project.as_deref() == Some(project)
        })
        .ok_or(Error::NotFound)
}

fn rule_id(p: &Preference) -> String {
    contracts::id_for(&p.key)
}
/// The file text Precept writes for `p`: the record's key, title (its
/// text's heading), tags, options and text, over what `existing` (a file
/// already there that parses) alone declares.
pub fn render(p: &Preference, existing: Option<&contracts::RuleFile>) -> String {
    contracts::render(&contracts::RuleFile {
        id: rule_id(p),
        key: p.key.clone(),
        title: contracts::heading_title(&p.value),
        allowed: existing.map(|e| e.allowed.clone()).unwrap_or_default(),
        enforcement: p.rule.enforcement,
        priority: p.rule.priority,
        tags: p.tags.clone(),
        applies_to: p.rule.applies_to.clone(),
        checks: existing.map(|e| e.checks.clone()).unwrap_or_default(),
        guards: existing.map(|e| e.guards.clone()).unwrap_or_default(),
        body: p.value.clone(),
    })
}

/// Render a built-in rule over any hand-written `allowed`/`checks` (and
/// `guards` when the built-in itself declares none) in `existing`.
fn render_builtin(
    b: &precept_core::builtins::BuiltinRule,
    existing: Option<&contracts::RuleFile>,
) -> String {
    let mut rule = precept_core::builtins::to_rule_file(b);
    if let Some(e) = existing {
        rule.allowed = e.allowed.clone();
        rule.checks = e.checks.clone();
        if rule.guards.is_empty() {
            rule.guards = e.guards.clone();
        }
    }
    contracts::render(&rule)
}

/// The parsed file at `id`'s path, when its text parses.
fn parsed(id: &str, text: &str) -> Option<contracts::RuleFile> {
    contracts::parse(id, text.as_bytes()).ok()
}

/// The rule file's current text: absent, or UTF-8 text. A link, a directory
/// anywhere on the path or an oversized file is refused.
fn read(root: &Repository, relative: &str) -> Result<Option<String>, Error> {
    let raw = match root.read_file(Path::new(relative), MAX_BYTES, MAX_BYTES) {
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

/// Draft payload for authoring a `.precept/rules/<id>.md` file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthorDraft {
    pub id: String,
    pub key: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub enforcement: Enforcement,
    #[serde(default)]
    pub priority: i64,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub applies_to: AppliesTo,
    #[serde(default)]
    pub shell_deny: Vec<String>,
    #[serde(default)]
    pub write_paths: Vec<String>,
    pub body: String,
}

impl AuthorDraft {
    /// Validate bounds and render into a checked [`contracts::RuleFile`].
    pub fn into_rule_file(self) -> Result<contracts::RuleFile, Error> {
        let id = self.id.trim().to_owned();
        let key = self.key.trim().to_owned();
        let body = self.body.trim().replace("\r\n", "\n");
        let title = self
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned);
        if !contracts::valid_id(&id)
            || !contracts::valid_key(&key)
            || body.is_empty()
            || body.len() > MAX_BYTES
            || title
                .as_deref()
                .is_some_and(|t| t.len() > 200 || t.chars().any(char::is_control))
            || !(PRIORITY_MIN..=PRIORITY_MAX).contains(&self.priority)
        {
            return Err(Error::InvalidRequest);
        }
        let tags = if self.tags.is_empty() {
            vec![]
        } else {
            canonical_tags(&self.tags).ok_or(Error::InvalidRequest)?
        };
        let applies_to = self.applies_to.canonical().ok_or(Error::InvalidRequest)?;
        let mut guards = Vec::new();
        for cmd in self.shell_deny {
            let trimmed = cmd.trim().to_owned();
            if trimmed.is_empty() {
                continue;
            }
            guards.push(contracts::Guard {
                tool: contracts::GuardTool::Shell,
                deny: Some(trimmed),
                paths: Vec::new(),
            });
        }
        let write_paths: Vec<String> = self
            .write_paths
            .into_iter()
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty())
            .collect();
        if !write_paths.is_empty() {
            guards.push(contracts::Guard {
                tool: contracts::GuardTool::Write,
                deny: None,
                paths: write_paths,
            });
        }
        if self.enforcement != Enforcement::Hard && !guards.is_empty() {
            return Err(Error::InvalidRequest);
        }
        let rule = contracts::RuleFile {
            id: id.clone(),
            key,
            title,
            allowed: Vec::new(),
            enforcement: self.enforcement,
            priority: self.priority,
            tags,
            applies_to,
            checks: Vec::new(),
            guards,
            body,
        };
        let rendered = contracts::render(&rule);
        contracts::parse(&id, rendered.as_bytes()).map_err(|_| Error::InvalidRequest)
    }
}

fn render_authored(rule: &contracts::RuleFile, existing: Option<&contracts::RuleFile>) -> String {
    let mut merged = rule.clone();
    if let Some(e) = existing {
        merged.allowed = e.allowed.clone();
        merged.checks = e.checks.clone();
    }
    contracts::render(&merged)
}

/// Preview writing or updating an operator-authored repository rule file.
pub fn preview_author(root: &Repository, draft: AuthorDraft) -> Result<Value, Error> {
    let rule = draft.into_rule_file()?;
    preview_rendered(root, &rule.id, |existing| render_authored(&rule, existing))
}

/// Write (`enabled`) or remove an authored rule file, guarded by previewed digest.
pub fn apply_author(
    root: &Repository,
    draft: AuthorDraft,
    enabled: bool,
    expected: Option<&str>,
) -> Result<Value, Error> {
    let rule = draft.into_rule_file()?;
    apply_rendered(root, &rule.id, enabled, expected, |existing| {
        render_authored(&rule, existing)
    })
}

/// What writing `p` would do: the path, the text, the current text, and
/// whether the file is absent, already the same, different (an update) or
/// invalid (not a rule file Precept can update).
pub fn preview(root: &Repository, p: &Preference) -> Result<Value, Error> {
    let id = rule_id(p);
    preview_rendered(root, &id, |existing| render(p, existing))
}

/// What writing built-in rule `b` would do.
pub fn preview_builtin(
    root: &Repository,
    b: &precept_core::builtins::BuiltinRule,
) -> Result<Value, Error> {
    preview_rendered(root, b.id, |existing| render_builtin(b, existing))
}

fn preview_rendered(
    root: &Repository,
    id: &str,
    render_fn: impl FnOnce(Option<&contracts::RuleFile>) -> String,
) -> Result<Value, Error> {
    let path = contracts::file_of(id);
    let current = read(root, &path)?;
    let existing = current.as_deref().and_then(|c| parsed(id, c));
    let text = render_fn(existing.as_ref());
    let state = match (&current, &existing) {
        (None, _) => "absent",
        (Some(c), _) if *c == text => "same",
        (Some(_), Some(_)) => "different",
        (Some(_), None) => "invalid",
    };
    // The rendered file must read back as a valid rule.
    let valid = contracts::parse(id, text.as_bytes()).is_ok();
    Ok(json!({
        "path": path,
        "text": text,
        "current": current,
        "state": state,
        "valid": valid,
        "sha256": current.as_ref().map(|c| digest(c.as_bytes())),
    }))
}

/// Write (`enabled`) or take back the rule file of `p`, if the file is still
/// the one the operator previewed (`expected` digest, `None` for absent).
pub fn apply(
    root: &Repository,
    p: &Preference,
    enabled: bool,
    expected: Option<&str>,
) -> Result<Value, Error> {
    let id = rule_id(p);
    apply_rendered(root, &id, enabled, expected, |existing| render(p, existing))
}

/// Write (`enabled`) or take back the rule file of built-in rule `b`.
pub fn apply_builtin(
    root: &Repository,
    b: &precept_core::builtins::BuiltinRule,
    enabled: bool,
    expected: Option<&str>,
) -> Result<Value, Error> {
    apply_rendered(root, b.id, enabled, expected, |existing| {
        render_builtin(b, existing)
    })
}

fn apply_rendered(
    root: &Repository,
    id: &str,
    enabled: bool,
    expected: Option<&str>,
    render_fn: impl FnOnce(Option<&contracts::RuleFile>) -> String,
) -> Result<Value, Error> {
    let path = contracts::file_of(id);
    let current = read(root, &path)?;
    if current.as_ref().map(|c| digest(c.as_bytes())).as_deref() != expected {
        return Err(Error::Conflict);
    }
    let existing = current.as_deref().and_then(|c| parsed(id, c));
    let text = render_fn(existing.as_ref());
    if contracts::parse(id, text.as_bytes()).is_err() {
        return Err(Error::InvalidRequest);
    }
    let action = match (enabled, current.as_deref()) {
        (true, Some(c)) if c == text => "unchanged",
        // Not a rule file Precept can merge into: left to the operator.
        (true, Some(_)) if existing.is_none() => return Err(Error::Conflict),
        (true, Some(_)) => {
            write(root, &path, &text, current.as_deref())?;
            "updated"
        }
        (true, None) => {
            write(root, &path, &text, current.as_deref())?;
            "created"
        }
        (false, None) => "unchanged",
        (false, Some(c)) if c == text => {
            root.remove_file(Path::new(&path))
                .map_err(|_| Error::Unavailable)?;
            "deleted"
        }
        // Edited since Precept wrote it: the operator's file now.
        (false, Some(_)) => return Err(Error::Conflict),
    };
    Ok(json!({"action":action,"path":path}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use precept_core::operator::Enforcement;

    fn convention() -> Preference {
        let mut p = Preference {
            rule: Default::default(),
            enabled: true,
            id: 7,
            key: "Commit style".into(),
            value: "# Small commits\n\nOne change each.".into(),
            scope: Scope::Project,
            project: Some("alpha".into()),
            status: Status::Confirmed,
            tags: vec!["git".into()],
        };
        p.rule.enforcement = Enforcement::Verify;
        p
    }

    #[test]
    fn writes_once_previewed_updates_keeping_hand_written_parts_and_takes_back_its_own() {
        let temp = precept_test_support::tempdir().unwrap();
        let root = temp.path();
        let repository = Repository::open(root).unwrap();
        let mut p = convention();
        let v = preview(&repository, &p).unwrap();
        assert_eq!(v["state"], "absent");
        assert_eq!(v["path"], ".precept/rules/commit-style.md");
        assert_eq!(v["valid"], true);
        assert!(
            v["text"]
                .as_str()
                .unwrap()
                .contains("title = \"Small commits\"")
        );
        // A stale preview (the file appeared since) is refused.
        assert_eq!(
            apply(&repository, &p, true, Some(&"0".repeat(64))),
            Err(Error::Conflict)
        );
        assert_eq!(
            apply(&repository, &p, true, None).unwrap()["action"],
            "created"
        );
        let path = root.join(".precept/rules/commit-style.md");
        let written = fs::read_to_string(&path).unwrap();
        let parsed = contracts::parse("commit-style", written.as_bytes()).unwrap();
        assert_eq!(parsed.key, "Commit style");
        assert_eq!(parsed.enforcement, Enforcement::Verify);
        let same = preview(&repository, &p).unwrap();
        assert_eq!(same["state"], "same");
        let d = same["sha256"].as_str().unwrap().to_owned();
        assert_eq!(
            apply(&repository, &p, true, Some(&d)).unwrap()["action"],
            "unchanged"
        );
        // The operator adds a check by hand; the record's text changes.
        let with_check =
            written.replacen("+++\n\n", "\n[[check]]\nfile = \"README.md\"\n+++\n\n", 1);
        fs::write(&path, &with_check).unwrap();
        p.value = "# Small commits\n\nOne change each, with tests.".into();
        let update = preview(&repository, &p).unwrap();
        assert_eq!(update["state"], "different");
        assert_eq!(update["current"], with_check);
        let d = update["sha256"].as_str().unwrap().to_owned();
        assert_eq!(
            apply(&repository, &p, true, Some(&d)).unwrap()["action"],
            "updated"
        );
        let updated = contracts::parse(
            "commit-style",
            fs::read_to_string(&path).unwrap().as_bytes(),
        )
        .unwrap();
        assert_eq!(
            updated.body,
            "# Small commits\n\nOne change each, with tests."
        );
        assert_eq!(updated.checks.len(), 1, "the hand-written check stays");
        // A file that does not parse is neither updated nor removed.
        fs::write(&path, "not a rule").unwrap();
        let broken = preview(&repository, &p).unwrap();
        assert_eq!(broken["state"], "invalid");
        let d = broken["sha256"].as_str().unwrap().to_owned();
        assert_eq!(apply(&repository, &p, true, Some(&d)), Err(Error::Conflict));
        assert_eq!(
            apply(&repository, &p, false, Some(&d)),
            Err(Error::Conflict)
        );
        // Its own file, exactly as it would write it, is taken back.
        let own = render(&p, None);
        fs::write(&path, &own).unwrap();
        let d = digest(own.as_bytes());
        assert_eq!(
            apply(&repository, &p, false, Some(&d)).unwrap()["action"],
            "deleted"
        );
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_are_refused() {
        let temp = precept_test_support::tempdir().unwrap();
        let elsewhere = precept_test_support::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), temp.path().join(".precept")).unwrap();
        let p = convention();
        let repository = Repository::open(temp.path()).unwrap();
        assert_eq!(preview(&repository, &p), Err(Error::UnsafeRuntime));
        assert_eq!(
            apply(&repository, &p, true, None),
            Err(Error::UnsafeRuntime)
        );
        assert!(fs::read_dir(elsewhere.path()).unwrap().next().is_none());
    }
}
