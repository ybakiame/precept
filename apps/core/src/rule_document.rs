//! Shared Desktop rule draft and destination-specific request data.
use crate::operator::{Enforcement, ExportTarget, Origin, PreferenceRecord, RuleExport, Scope};
use precept_core::operator::{AppliesTo, RuleOptions};
pub use precept_core::operator::{PRIORITY_MAX, PRIORITY_MIN};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    #[default]
    Personal,
    Project,
    Repository,
}

impl Destination {
    pub fn for_scope(scope: &Scope) -> Self {
        match scope {
            Scope::Global => Self::Personal,
            Scope::Project { .. } => Self::Project,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct RuleDocument {
    pub open: bool,
    pub generation: u64,
    pub draft: Draft,
    pub revision: Option<PreferenceRecord>,
    pub export: Option<ExportTarget>,
    pub busy: bool,
    pub attempted: bool,
    pub error: Option<&'static str>,
    pub preview: Option<(RuleExport, Value)>,
}

impl RuleDocument {
    pub fn open(&mut self, draft: Draft) {
        *self = Self {
            open: true,
            generation: self.generation + 1,
            draft,
            ..Self::default()
        };
    }

    pub fn close(&mut self) {
        *self = Self {
            generation: self.generation + 1,
            ..Self::default()
        };
    }
}

/// One selector kind in a rule's `applies_to` list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppliesKind {
    Path,
    Language,
    Agent,
    TaskTag,
}

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub destination: Destination,
    pub title: String,
    pub key: String,
    pub manual_key: bool,
    pub body: String,
    pub tags: Vec<String>,
    pub tag_input: String,
    pub origin: Origin,
    pub agents: String,
    pub languages: String,
    pub paths: String,
    pub task_tags: String,
    pub priority: String,
    pub enforcement: Enforcement,
    pub shell_deny: String,
    pub write_paths: String,
}

pub fn record_title(key: &str, body: &str) -> String {
    precept_core::contracts::heading_title(body).unwrap_or_else(|| key.to_owned())
}

impl Draft {
    pub fn from_record(record: &PreferenceRecord) -> Self {
        Self {
            destination: Destination::for_scope(&record.scope),
            title: record_title(&record.key, &record.value),
            key: record.key.clone(),
            manual_key: true,
            body: record.value.clone(),
            tags: record.tags.clone(),
            agents: record.rule.applies_to.agents.join(", "),
            languages: record.rule.applies_to.languages.join(", "),
            paths: record.rule.applies_to.paths.join(", "),
            task_tags: record.rule.applies_to.task_tags.join(", "),
            priority: record.rule.priority.to_string(),
            enforcement: record.rule.enforcement,
            ..Self::default()
        }
    }

    pub fn set_title(&mut self, title: &str) {
        self.title = title.to_owned();
        if !self.manual_key {
            self.key.clear();
            for word in title
                .split(|ch: char| !ch.is_alphanumeric() && !matches!(ch, '_' | '.'))
                .filter(|word| !word.is_empty())
            {
                if !self.key.is_empty() {
                    self.key.push('-');
                }
                self.key.extend(word.chars().flat_map(char::to_lowercase));
            }
            self.key.truncate(self.key.floor_char_boundary(120));
            self.key = self.key.trim_matches(['-', '.']).to_owned();
        }
    }

    pub fn set_key(&mut self, key: &str) {
        self.key = key.to_owned();
        self.manual_key = true;
    }

    pub fn add_tag(&mut self, raw: &str) -> bool {
        let Some(tag) = crate::operator::normalize_tag(raw) else {
            return false;
        };
        if !self.tags.contains(&tag) {
            if self.tags.len() >= crate::operator::MAX_TAGS {
                return false;
            }
            self.tags.push(tag);
            self.tags.sort();
        }
        true
    }

    pub fn applies_entries(&self) -> Vec<(AppliesKind, String)> {
        fn split(
            kind: AppliesKind,
            text: &str,
        ) -> impl Iterator<Item = (AppliesKind, String)> + '_ {
            text.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(move |s| (kind, s.to_owned()))
        }
        split(AppliesKind::Path, &self.paths)
            .chain(split(AppliesKind::Language, &self.languages))
            .chain(split(AppliesKind::Agent, &self.agents))
            .chain(split(AppliesKind::TaskTag, &self.task_tags))
            .collect()
    }

    pub fn add_applies(&mut self, kind: AppliesKind, raw: &str) -> bool {
        let added: Vec<&str> = raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if added.is_empty() {
            return false;
        }
        let mut candidate = self.clone();
        let target = match kind {
            AppliesKind::Path => &mut candidate.paths,
            AppliesKind::Language => &mut candidate.languages,
            AppliesKind::Agent => &mut candidate.agents,
            AppliesKind::TaskTag => &mut candidate.task_tags,
        };
        for item in added {
            if !target.trim().is_empty() {
                target.push_str(", ");
            }
            target.push_str(item);
        }
        let Some(canonical) = candidate.applies_to() else {
            return false;
        };
        self.paths = canonical.paths.join(", ");
        self.languages = canonical.languages.join(", ");
        self.agents = canonical.agents.join(", ");
        self.task_tags = canonical.task_tags.join(", ");
        true
    }

    pub fn remove_applies(&mut self, kind: AppliesKind, value: &str) {
        let field = match kind {
            AppliesKind::Path => &mut self.paths,
            AppliesKind::Language => &mut self.languages,
            AppliesKind::Agent => &mut self.agents,
            AppliesKind::TaskTag => &mut self.task_tags,
        };
        let remaining: Vec<&str> = field
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != value)
            .collect();
        *field = remaining.join(", ");
    }

    pub fn step_priority(&mut self, delta: i64) {
        let current = self.priority().unwrap_or(0);
        self.set_priority_value(current.saturating_add(delta));
    }

    pub fn set_priority_value(&mut self, value: i64) {
        let clamped = value.clamp(
            precept_core::operator::PRIORITY_MIN,
            precept_core::operator::PRIORITY_MAX,
        );
        self.priority = clamped.to_string();
    }

    pub fn applies_to(&self) -> Option<AppliesTo> {
        fn split(text: &str) -> Vec<String> {
            text.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        }
        AppliesTo {
            agents: split(&self.agents),
            languages: split(&self.languages),
            paths: split(&self.paths),
            task_tags: split(&self.task_tags),
        }
        .canonical()
    }

    pub fn priority(&self) -> Option<i64> {
        let priority = match self.priority.trim() {
            "" => 0,
            value => value.replace('−', "-").parse().ok()?,
        };
        (precept_core::operator::PRIORITY_MIN..=precept_core::operator::PRIORITY_MAX)
            .contains(&priority)
            .then_some(priority)
    }

    pub fn options(&self) -> Option<RuleOptions> {
        Some(RuleOptions {
            applies_to: self.applies_to()?,
            priority: self.priority()?,
            enforcement: self.enforcement,
        })
    }

    pub fn valid_title(&self) -> bool {
        let title = self.title.trim();
        title.len() <= 200 && !title.chars().any(char::is_control)
    }

    pub fn repository_id(&self) -> String {
        precept_core::contracts::id_for(self.key.trim())
    }

    pub fn valid_shell_patterns(&self) -> bool {
        self.destination != Destination::Repository
            || self.enforcement != Enforcement::Hard
            || self
                .shell_deny
                .lines()
                .map(str::trim)
                .all(|pattern| pattern.len() <= 512 && !pattern.chars().any(char::is_control))
    }

    pub fn valid_key(&self) -> bool {
        precept_core::contracts::valid_key(self.key.trim())
    }

    pub fn valid_body(&self) -> bool {
        let body = self.body.trim();
        !body.is_empty()
            && (self.destination != Destination::Repository
                || body.len() <= precept_core::contracts::MAX_BYTES)
    }

    pub fn valid_write_paths(&self) -> bool {
        self.destination != Destination::Repository
            || self.enforcement != Enforcement::Hard
            || self
                .write_paths
                .lines()
                .map(str::trim)
                .filter(|path| !path.is_empty())
                .all(precept_core::contracts::relative_path)
    }

    pub fn repository_params(&self, project: &str) -> Option<Value> {
        fn patterns(value: &str, enabled: bool) -> Vec<&str> {
            if enabled {
                value
                    .lines()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect()
            } else {
                Vec::new()
            }
        }
        let rule = self.options()?;
        let hard = rule.enforcement == Enforcement::Hard;
        Some(json!({
            "project": project,
            "id": self.repository_id(),
            "key": self.key.trim(),
            "title": self.title.trim(),
            "enforcement": rule.enforcement,
            "priority": rule.priority,
            "tags": self.tags,
            "applies_to": rule.applies_to,
            "shell_deny": patterns(&self.shell_deny, hard),
            "write_paths": patterns(&self.write_paths, hard),
            "body": self.body,
        }))
    }
}

impl std::fmt::Debug for RuleDocument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RuleDocument")
            .field("open", &self.open)
            .field("busy", &self.busy)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_derives_key_until_the_key_is_edited() {
        let mut draft = Draft::default();
        draft.set_title("Keep LF Line_endings");
        assert_eq!(draft.key, "keep-lf-line_endings");
        assert!(!draft.manual_key);

        draft.set_key("shell-line-endings");
        draft.set_title("A different title");
        assert_eq!(draft.key, "shell-line-endings");
        assert!(draft.manual_key);
    }

    #[test]
    fn repository_preview_uses_the_existing_request_fields() {
        let mut draft = Draft {
            destination: Destination::Repository,
            agents: "codex, claude".into(),
            languages: "Rust".into(),
            paths: "scripts/".into(),
            task_tags: "build".into(),
            tags: vec!["tooling".into()],
            priority: "10".into(),
            enforcement: Enforcement::Hard,
            shell_deny: "example --blocked".into(),
            write_paths: "scripts/local.sh".into(),
            body: "Use **small** changes.  \n\n".into(),
            ..Draft::default()
        };
        draft.set_title("Small Changes");
        assert_eq!(
            draft.repository_params("alpha").unwrap(),
            json!({
                "project": "alpha",
                "id": "small-changes",
                "key": "small-changes",
                "title": "Small Changes",
                "enforcement": "hard",
                "priority": 10,
                "tags": ["tooling"],
                "applies_to": {
                    "agents": ["claude", "codex"],
                    "languages": ["rust"],
                    "paths": ["scripts/"],
                    "task_tags": ["build"]
                },
                "shell_deny": ["example --blocked"],
                "write_paths": ["scripts/local.sh"],
                "body": "Use **small** changes.  \n\n"
            })
        );
        draft.enforcement = Enforcement::Verify;
        let preview = draft.repository_params("alpha").unwrap();
        assert_eq!(preview["shell_deny"], json!([]));
        assert_eq!(preview["write_paths"], json!([]));
    }

    #[test]
    fn applies_entries_add_remove_and_validate() {
        let mut draft = Draft::default();
        assert!(draft.applies_entries().is_empty());
        assert!(draft.add_applies(AppliesKind::Path, "tools/"));
        assert!(draft.add_applies(AppliesKind::Language, "Rust"));
        assert!(!draft.add_applies(AppliesKind::Path, "../escape"));
        assert_eq!(
            draft.applies_entries(),
            vec![
                (AppliesKind::Path, "tools/".into()),
                (AppliesKind::Language, "rust".into()),
            ]
        );
        draft.remove_applies(AppliesKind::Path, "tools/");
        assert_eq!(
            draft.applies_entries(),
            vec![(AppliesKind::Language, "rust".into())]
        );
    }

    #[test]
    fn priority_stepper_clamps_to_valid_range() {
        let mut draft = Draft::default();
        assert_eq!(draft.priority(), Some(0));
        draft.step_priority(10);
        assert_eq!(draft.priority(), Some(10));
        draft.step_priority(200);
        assert_eq!(draft.priority(), Some(100));
        draft.step_priority(-300);
        assert_eq!(draft.priority(), Some(-100));
    }
}
