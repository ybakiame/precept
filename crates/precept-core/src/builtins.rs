//! Curated built-in rules shipped with Precept: explicitly enabled per
//! project by the operator, never auto-enabled. Committed repository rules and
//! confirmed preferences of the same key outrank them.
use crate::{
    contracts::{self, Guard, GuardTool, RuleFile},
    operator::{AppliesTo, Enforcement},
};
use serde::{Deserialize, Serialize};

/// Broad domain of a built-in rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Workflow,
    Safety,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Workflow => "workflow",
            Self::Safety => "safety",
        }
    }
}

/// Static guard declaration attached to a hard built-in rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinGuard {
    Shell(&'static str),
    Write(&'static [&'static str]),
}

/// One curated, toggleable built-in rule definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinRule {
    pub id: &'static str,
    pub key: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub category: Category,
    pub enforcement: Enforcement,
    pub tags: &'static [&'static str],
    pub recommended: bool,
    pub guards: &'static [BuiltinGuard],
    pub body: &'static str,
}

const RETRY_MEMORY_BODY: &str = "\
# Repeated failure memory discipline

After two materially identical failed attempts in one work session, stop retrying variations. Record one concise `attempt` note with a stable title, the symptom, attempted actions, observed outcomes, and the next hypothesis. Do not create a new note for every retry.

After a verified fix, update the same note or record a `lesson` that states the working approach and the evidence that verified it. Keep the note bounded and useful to a future agent.

Never include secrets, credentials, raw conversations, private paths, preference values, or Handoff bodies. Use project memory only where the operator allows Agent writes. If memory writes are unavailable, record the blocker in the work session and tell the operator instead of retrying the write.";

const VERIFICATION_HONESTY_BODY: &str = "\
# Honest verification reporting

Never claim a check, build, or test passed unless you actually executed it on the current revision and observed all reported cases pass.

- Report the exact commands run, the scope covered, and honest PASS, FAIL, BLOCKED, or NOT_RUN outcomes.
- Never infer runtime, native UI, device, or hosted CI verification from compilation, headless tests, or historical logs.
- Distinguish agent-reported claims from independent verification.";

const SESSION_HANDOFF_BODY: &str = "\
# Structured session and handoff tracking

For multi-step work, open or resume a Precept work session with structured milestone and task items before editing.

- Update items atomically as work progresses and claim each check with the commit it ran on.
- Close as `done` only when no open or blocked items remain.
- If work cannot finish in this session, close as `handover` with concrete blockers and next steps.";

const SCOPED_HYGIENE_BODY: &str = "\
# Scoped changes and clean diffs

Keep edits strictly within the requested scope and inspect the full diff before finishing.

- Remove dead code, debug leftovers, and temporary files from tracked paths.
- Keep commits atomic and focused on one coherent change.
- Preserve existing unrelated documentation, comments, and behavior.";

const DESTRUCTIVE_GIT_BODY: &str = "\
# Block destructive Git history rewrites

Never rewrite shared Git history or destructively discard uncommitted work through an agent shell call.

- Do not run `git push --force`, `git push -f`, `git push --force-with-lease`, `git reset --hard`, `git clean -fd`, `git clean -fdx`, or `git checkout -- .`.
- If history rewriting or resetting is genuinely required, stop and ask the developer to run it explicitly outside the agent.";

const DESTRUCTIVE_SHELL_BODY: &str = "\
# Block destructive shell and pipe-to-shell commands

Never execute recursive deletion against filesystem root, home, or the workspace root, and never pipe remote downloads directly into a shell interpreter.

- Do not run `rm -rf /`, `rm -rf ~`, `rm -rf .`, or pipe commands into `sh` or `bash`.
- Inspect downloaded scripts or ask the developer to review destructive cleanup first.";

const SENSITIVE_FILES_BODY: &str = "\
# Protect local secret and Git metadata files

Never write directly to local environment secret files (`.env`, `.env.local`, `.env.production`) or Git internal metadata under `.git/`.

- Ask the developer to review and apply credential, environment secret, or Git metadata changes explicitly.";

/// Curated catalog of built-in rules, in display order.
pub const ALL: &[BuiltinRule] = &[
    BuiltinRule {
        id: "retry-memory-discipline",
        key: "retry-memory-discipline",
        title: "Repeated failure memory discipline",
        summary: "Stop retrying after two identical failures; record an attempt note and later resolve it with a verified lesson.",
        category: Category::Workflow,
        enforcement: Enforcement::Advisory,
        tags: &["debugging", "memory"],
        recommended: true,
        guards: &[],
        body: RETRY_MEMORY_BODY,
    },
    BuiltinRule {
        id: "verification-honesty",
        key: "verification-honesty",
        title: "Honest verification reporting",
        summary: "Only report checks actually run on the current revision with exact commands and honest PASS/FAIL/BLOCKED/NOT_RUN outcomes.",
        category: Category::Workflow,
        enforcement: Enforcement::Advisory,
        tags: &["review", "testing"],
        recommended: true,
        guards: &[],
        body: VERIFICATION_HONESTY_BODY,
    },
    BuiltinRule {
        id: "session-handoff-discipline",
        key: "session-handoff-discipline",
        title: "Structured session and handoff tracking",
        summary: "Track multi-step work in Precept sessions, stamp checks by commit, and close as done only when nothing remains open.",
        category: Category::Workflow,
        enforcement: Enforcement::Advisory,
        tags: &["sessions", "workflow"],
        recommended: true,
        guards: &[],
        body: SESSION_HANDOFF_BODY,
    },
    BuiltinRule {
        id: "scoped-change-hygiene",
        key: "scoped-change-hygiene",
        title: "Scoped changes and clean diffs",
        summary: "Keep edits within scope, inspect the diff before finishing, and leave no dead code or stray temporary files.",
        category: Category::Workflow,
        enforcement: Enforcement::Advisory,
        tags: &["git", "review"],
        recommended: true,
        guards: &[],
        body: SCOPED_HYGIENE_BODY,
    },
    BuiltinRule {
        id: "destructive-git-guard",
        key: "destructive-git-guard",
        title: "Block destructive Git history rewrites",
        summary: "Deny force pushes, hard resets, and destructive Git clean/checkout commands through the pre-tool gate.",
        category: Category::Safety,
        enforcement: Enforcement::Hard,
        tags: &["git", "safety"],
        recommended: true,
        guards: &[
            BuiltinGuard::Shell("git push --force"),
            BuiltinGuard::Shell("git push -f"),
            BuiltinGuard::Shell("git push --force-with-lease"),
            BuiltinGuard::Shell("git reset --hard"),
            BuiltinGuard::Shell("git clean -fd"),
            BuiltinGuard::Shell("git clean -fdx"),
            BuiltinGuard::Shell("git checkout -- ."),
        ],
        body: DESTRUCTIVE_GIT_BODY,
    },
    BuiltinRule {
        id: "destructive-shell-guard",
        key: "destructive-shell-guard",
        title: "Block destructive shell and pipe-to-shell commands",
        summary: "Deny recursive deletion of root/home/workspace-root and piping commands directly into sh or bash.",
        category: Category::Safety,
        enforcement: Enforcement::Hard,
        tags: &["safety", "shell"],
        recommended: true,
        guards: &[
            BuiltinGuard::Shell("rm -rf /"),
            BuiltinGuard::Shell("rm -rf ~"),
            BuiltinGuard::Shell("rm -rf ."),
            BuiltinGuard::Shell("| sh"),
            BuiltinGuard::Shell("| bash"),
        ],
        body: DESTRUCTIVE_SHELL_BODY,
    },
    BuiltinRule {
        id: "sensitive-files-guard",
        key: "sensitive-files-guard",
        title: "Protect local secret and Git metadata files",
        summary: "Deny direct file writes to .env secret files and .git/ internal metadata through the pre-tool gate.",
        category: Category::Safety,
        enforcement: Enforcement::Hard,
        tags: &["safety", "security"],
        recommended: true,
        guards: &[BuiltinGuard::Write(&[
            ".env",
            ".env.local",
            ".env.production",
            ".git/",
        ])],
        body: SENSITIVE_FILES_BODY,
    },
];

/// Look up a built-in rule by its stable id.
pub fn get(id: &str) -> Option<&'static BuiltinRule> {
    ALL.iter().find(|rule| rule.id == id)
}

/// Every recommended built-in rule id, in catalog order.
pub fn recommended_ids() -> Vec<&'static str> {
    ALL.iter()
        .filter(|rule| rule.recommended)
        .map(|rule| rule.id)
        .collect()
}

/// Convert a built-in rule into a repository [`RuleFile`] suitable for
/// rendering or diff-previewed export into `.precept/rules/<id>.md`.
pub fn to_rule_file(rule: &BuiltinRule) -> RuleFile {
    RuleFile {
        id: rule.id.to_owned(),
        key: rule.key.to_owned(),
        title: Some(rule.title.to_owned()),
        allowed: vec![],
        enforcement: rule.enforcement,
        priority: 0,
        tags: rule.tags.iter().map(|t| (*t).to_owned()).collect(),
        applies_to: AppliesTo::default(),
        checks: vec![],
        guards: rule
            .guards
            .iter()
            .map(|guard| match guard {
                BuiltinGuard::Shell(deny) => Guard {
                    tool: GuardTool::Shell,
                    deny: Some((*deny).to_owned()),
                    paths: vec![],
                },
                BuiltinGuard::Write(paths) => Guard {
                    tool: GuardTool::Write,
                    deny: None,
                    paths: paths.iter().map(|p| (*p).to_owned()).collect(),
                },
            })
            .collect(),
        body: rule.body.to_owned(),
    }
}

/// Render a built-in rule as a valid `.precept/rules/<id>.md` file.
pub fn render(rule: &BuiltinRule) -> String {
    contracts::render(&to_rule_file(rule))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, fs};

    #[test]
    fn all_builtins_are_unique_valid_and_lint_clean() {
        let mut ids = BTreeSet::new();
        let temp = tempfile::tempdir().unwrap();
        let rules_dir = temp.path().join(contracts::DIR);
        fs::create_dir_all(&rules_dir).unwrap();

        for rule in ALL {
            assert!(ids.insert(rule.id), "duplicate id: {}", rule.id);
            assert_eq!(rule.id, rule.key, "id and key must match for {}", rule.id);
            assert!(contracts::valid_id(rule.id), "invalid id: {}", rule.id);
            assert!(!rule.summary.trim().is_empty());
            assert!(!rule.body.trim().is_empty());

            let rendered = render(rule);
            let parsed = contracts::parse(rule.id, rendered.as_bytes())
                .unwrap_or_else(|_| panic!("failed to parse rendered {}", rule.id));
            assert_eq!(parsed.id, rule.id);
            assert_eq!(parsed.key, rule.key);
            assert_eq!(parsed.enforcement, rule.enforcement);
            assert_eq!(parsed.guards.len(), rule.guards.len());

            fs::write(rules_dir.join(format!("{}.md", rule.id)), rendered).unwrap();
        }

        let report = contracts::Snapshot::read(temp.path()).lint();
        assert_eq!(report.summary.errors, 0, "{report:?}");
        assert_eq!(report.summary.warnings, 0, "{report:?}");
        assert_eq!(report.summary.files, ALL.len());
    }

    #[test]
    fn lookup_and_recommended_helpers_match_catalog() {
        assert!(get("retry-memory-discipline").is_some());
        assert!(get("unknown-rule").is_none());
        let rec = recommended_ids();
        assert_eq!(rec.len(), 7);
        assert!(rec.contains(&"destructive-git-guard"));
    }
}
