//! Visual `.precept/rules/<id>.md` rule authoring state and validation.
use crate::{
    i18n::{Locale, Msg, tr},
    operator::RuleExport,
};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuthorStep {
    #[default]
    Edit,
    Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthorPreset {
    Blank,
    Convention,
    SafetyGuard,
    DocWorkflow,
}

impl AuthorPreset {
    pub const ALL: [Self; 4] = [
        Self::Blank,
        Self::Convention,
        Self::SafetyGuard,
        Self::DocWorkflow,
    ];

    pub fn label(self) -> Msg {
        match self {
            Self::Blank => Msg::RuleAuthorPresetBlank,
            Self::Convention => Msg::RuleAuthorPresetConvention,
            Self::SafetyGuard => Msg::RuleAuthorPresetSafety,
            Self::DocWorkflow => Msg::RuleAuthorPresetDocs,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleAuthorState {
    pub open: bool,
    pub step: AuthorStep,
    pub id: String,
    pub id_manual: bool,
    pub key: String,
    pub title: String,
    /// `"advisory"`, `"verify"`, or `"hard"`.
    pub enforcement: String,
    pub priority: String,
    pub tags: String,
    pub paths: String,
    pub shell_deny: String,
    pub write_paths: String,
    pub body: String,
    pub busy: bool,
    pub error: Option<String>,
    pub preview: Option<RuleExport>,
}

/// Derive a repository rule file id from `key` (matches `contracts::id_for`).
pub fn slug_id(key: &str) -> String {
    precept_core::contracts::id_for(key)
}

fn split_csv(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn split_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

impl RuleAuthorState {
    pub fn reset_for_open(&mut self) {
        *self = Self {
            open: true,
            enforcement: "advisory".into(),
            priority: "0".into(),
            ..Default::default()
        };
    }

    pub fn close(&mut self) {
        self.open = false;
        self.busy = false;
        self.error = None;
        self.preview = None;
    }

    pub fn apply_preset(&mut self, preset: AuthorPreset, locale: Locale) {
        self.step = AuthorStep::Edit;
        self.id_manual = false;
        self.error = None;
        self.preview = None;
        match preset {
            AuthorPreset::Blank => {
                self.key.clear();
                self.id.clear();
                self.title.clear();
                self.enforcement = "advisory".into();
                self.priority = "0".into();
                self.tags.clear();
                self.paths.clear();
                self.shell_deny.clear();
                self.write_paths.clear();
                self.body.clear();
            }
            AuthorPreset::Convention => {
                self.key = "code-convention".into();
                self.id = slug_id(&self.key);
                self.title = tr(locale, Msg::RuleAuthorPresetConvention).to_owned();
                self.enforcement = "verify".into();
                self.priority = "10".into();
                self.tags = "style, review".into();
                self.paths = "src/".into();
                self.shell_deny.clear();
                self.write_paths.clear();
                self.body = "# Shared code convention\n\n- Keep modules small and single-purpose.\n- Run the formatter and test suite before handoff.".into();
            }
            AuthorPreset::SafetyGuard => {
                self.key = "protect-sensitive-paths".into();
                self.id = slug_id(&self.key);
                self.title = tr(locale, Msg::RuleAuthorPresetSafety).to_owned();
                self.enforcement = "hard".into();
                self.priority = "50".into();
                self.tags = "safety, security".into();
                self.paths.clear();
                self.shell_deny = "git push --force".into();
                self.write_paths = ".env\n.github/workflows/".into();
                self.body = "# Protected files and branches\n\nNever bypass branch protection or write local secret files directly.".into();
            }
            AuthorPreset::DocWorkflow => {
                self.key = "docs-sync".into();
                self.id = slug_id(&self.key);
                self.title = tr(locale, Msg::RuleAuthorPresetDocs).to_owned();
                self.enforcement = "verify".into();
                self.priority = "20".into();
                self.tags = "docs".into();
                self.paths = "docs/, README.md".into();
                self.shell_deny.clear();
                self.write_paths.clear();
                self.body = "# Keep contract docs synchronized\n\nWhen CLI flags, IPC endpoints, or UI workflows change, update docs/ in the same change.".into();
            }
        }
    }

    pub fn effective_id(&self) -> String {
        if self.id.trim().is_empty() {
            slug_id(&self.key)
        } else {
            self.id.trim().to_owned()
        }
    }

    pub fn validate(&self) -> Result<(), Msg> {
        let id = self.effective_id();
        if !precept_core::contracts::valid_id(&id) {
            return Err(Msg::RuleAuthorErrId);
        }
        let key = self.key.trim();
        if key.is_empty() || !precept_core::contracts::valid_key(key) {
            return Err(Msg::RuleAuthorErrKey);
        }
        if self.body.trim().is_empty() {
            return Err(Msg::RuleAuthorErrBody);
        }
        let prio_str = self.priority.trim();
        let prio: i64 = if prio_str.is_empty() {
            0
        } else {
            prio_str.parse().map_err(|_| Msg::RuleAuthorErrPriority)?
        };
        if !(-1000..=1000).contains(&prio) {
            return Err(Msg::RuleAuthorErrPriority);
        }
        Ok(())
    }

    pub fn to_rpc_params(&self, project: &str) -> Value {
        let priority: i64 = self.priority.trim().parse().unwrap_or(0);
        let paths = split_csv(&self.paths);
        let applies_to = if paths.is_empty() {
            json!({})
        } else {
            json!({ "paths": paths })
        };
        let is_hard = self.enforcement == "hard";
        json!({
            "project": project,
            "id": self.effective_id(),
            "key": self.key.trim(),
            "title": if self.title.trim().is_empty() { Value::Null } else { json!(self.title.trim()) },
            "enforcement": if self.enforcement.is_empty() { "advisory" } else { self.enforcement.as_str() },
            "priority": priority,
            "tags": split_csv(&self.tags),
            "applies_to": applies_to,
            "shell_deny": if is_hard { split_lines(&self.shell_deny) } else { Vec::new() },
            "write_paths": if is_hard { split_lines(&self.write_paths) } else { Vec::new() },
            "body": self.body.trim(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_validate_and_serialize_expected_rpc_payload() {
        let mut s = RuleAuthorState::default();
        s.reset_for_open();
        assert_eq!(s.validate(), Err(Msg::RuleAuthorErrKey));

        s.apply_preset(AuthorPreset::SafetyGuard, Locale::En);
        assert_eq!(s.effective_id(), "protect-sensitive-paths");
        assert_eq!(s.validate(), Ok(()));

        let payload = s.to_rpc_params("alpha");
        assert_eq!(payload["project"], "alpha");
        assert_eq!(payload["id"], "protect-sensitive-paths");
        assert_eq!(payload["enforcement"], "hard");
        assert_eq!(payload["shell_deny"], json!(["git push --force"]));
        assert_eq!(
            payload["write_paths"],
            json!([".env", ".github/workflows/"])
        );
    }

    #[test]
    fn invalid_priority_and_empty_body_refuse() {
        let mut s = RuleAuthorState::default();
        s.reset_for_open();
        s.key = "commit-style".into();
        s.body = "Keep commits atomic".into();
        s.priority = "not-a-number".into();
        assert_eq!(s.validate(), Err(Msg::RuleAuthorErrPriority));

        s.priority = "0".into();
        s.body = "   ".into();
        assert_eq!(s.validate(), Err(Msg::RuleAuthorErrBody));
    }
}
