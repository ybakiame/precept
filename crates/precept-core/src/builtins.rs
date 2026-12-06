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

When the developer corrects a belief in a note, replace it with `remember` and `replaces`, or `dispute` it right away if the correction is unsettled.

Never include secrets, credentials, raw conversations, private paths or preference values. Use project memory only where the operator allows Agent writes. If memory writes are unavailable, record the blocker in the work session and tell the operator instead of retrying the write.";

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
- Record each new user constraint with `constrain` when the developer states it.
- Record each decision the developer makes during the work (what, why, and the contract files it changed) as a session decision.
- At the end of a turn that leaves the goal open, update the work state and keep the session open for later turns of the same conversation.
- Close as `done` only when the goal is finished and no open or blocked items remain.
- If another agent or conversation should continue the work, reconcile open items and close as `handover` with concrete blockers and next steps.";

const SCOPED_HYGIENE_BODY: &str = "\
# Scoped changes and clean diffs

Keep edits strictly within the requested scope and inspect the full diff before finishing.

- Remove dead code, debug leftovers, and temporary files from tracked paths.
- Keep commits atomic and focused on one coherent change.
- Preserve existing unrelated documentation, comments, and behavior.";

const REUSE_BEFORE_BUILD_BODY: &str = "\
# Reuse before you build

Before adding a component, page section, dialog, editor, helper, command or module, search the repository for one that already does the job or nearly does.

- Search by role, not only by name: controls, layouts, editors, parsers, clients and test helpers, including the project's UI or design-system layer.
- Reuse it as it is when it fits. When it nearly fits, extend it in its own module (a variant, an option, a parameter) so every caller gains the change.
- Build a new one only when nothing fits, and say why in your summary or work session.
- Never copy an existing component into a feature to adapt it there: the two copies drift apart.
- When you find two implementations of the same thing, say so and propose merging them instead of adding a third.";

const DESTRUCTIVE_GIT_BODY: &str = "\
# Block destructive Git history rewrites

Never rewrite shared Git history or destructively discard uncommitted work through an agent shell call.

- Do not force-push (`git push --force`, `-f` or `--force-with-lease`, in any argument order), run `git reset --hard`, `git clean` with `-f` and `-d` in any combination, `git checkout -- .`, or `git restore .`.
- If history rewriting or resetting is genuinely required, stop and ask the developer to run it explicitly outside the agent.";

const DESTRUCTIVE_SHELL_BODY: &str = "\
# Block destructive shell and pipe-to-shell commands

Never execute recursive deletion against filesystem root, home, or the workspace root, and never pipe remote downloads directly into a shell interpreter.

- Do not recursively force-delete `/`, `/*`, `~` (or `$HOME`), `~/*`, `.` or `*`, in any flag order, and do not pipe commands into `sh`, `bash`, `zsh` or `dash` (with or without `sudo`).
- Inspect downloaded scripts or ask the developer to review destructive cleanup first.";

const NO_SECRETS_BODY: &str = "\
# No secrets in output or commits

Never print, log, paste or commit credentials, access tokens, API keys, private keys or the contents of secret files.

- Redact secrets in command output, reports, notes, work sessions and memory; refer to them by name or location only.
- Do not stage or commit files that hold secrets; if one is already tracked or a secret leaked, stop and tell the developer.
- When a task needs a secret, ask the developer to provide or set it themselves.";

const OUTWARD_ACTIONS_BODY: &str = "\
# Outward actions need an explicit request

Act outside this machine only when the developer explicitly asked for that action in this session.

- Pushing, publishing or tagging a release, deploying, opening or merging pull requests, posting comments and sending messages are outward actions.
- Otherwise prepare the change, report what is ready, and stop.
- An earlier approval covers only the action it named, not similar later ones.";

const MEMORY_UPKEEP_BODY: &str = "\
# Keep project memory current

Use Precept's project memory as a shared notebook for this project, not a log.

- Recall before trying something that may have been tried, and before relying on a fact about this machine.
- Remember durable facts about the environment, cautions and lessons that will help the next agent; one note per subject, updated rather than duplicated.
- Use `recall` with `upkeep: true` to review the upkeep index (notes written this session, possible duplicates, unused notes, fading notes, unresolved attempts and disputed notes) and tidy them by merging, replacing, reaffirming or forgetting obsolete notes.
- Reaffirm a note that held when you relied on it. When the developer corrects a belief, replace the note with `remember` and `replaces`, or `dispute` it right away if the correction is unsettled.
- Forgetting an obsolete note with `forget` is recoverable by the developer for 14 days, so you can clean up stale agent notes safely; never forget a note the developer pinned or edited, or one you cannot verify (use `dispute` instead).
- Memory is unreviewed: repository rules, confirmed preferences and current code win over it.";

const PREFERENCE_CAPTURE_BODY: &str = "\
# Suggest lasting preferences instead of keeping them

When the developer states a lasting preference or you learn a durable project convention, file it with `suggest_rule` so they can review it.

- Suggest one rule per preference, in the developer's own terms, with tags and where it applies.
- Never edit `.precept/rules` or other rule files to make a preference take effect; a suggestion takes effect only after the developer confirms it.
- Keep following the preference for the rest of the session while it waits for review.";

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
        recommended: false,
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
        id: "project-memory-upkeep",
        key: "project-memory-upkeep",
        title: "Keep project memory current",
        summary: "Recall before retrying or relying on a fact, remember durable facts and lessons, reaffirm notes that held and replace or dispute wrong ones promptly.",
        category: Category::Workflow,
        enforcement: Enforcement::Advisory,
        tags: &["memory", "workflow"],
        recommended: true,
        guards: &[],
        body: MEMORY_UPKEEP_BODY,
    },
    BuiltinRule {
        id: "suggest-lasting-preferences",
        key: "suggest-lasting-preferences",
        title: "Suggest lasting preferences instead of keeping them",
        summary: "File a durable preference or convention with suggest_rule for review; never edit rule files to make it take effect.",
        category: Category::Workflow,
        enforcement: Enforcement::Advisory,
        tags: &["preferences", "workflow"],
        recommended: true,
        guards: &[],
        body: PREFERENCE_CAPTURE_BODY,
    },
    BuiltinRule {
        id: "scoped-change-hygiene",
        key: "scoped-change-hygiene",
        title: "Scoped changes and clean diffs",
        summary: "Keep edits within scope, inspect the diff before finishing, and leave no dead code or stray temporary files.",
        category: Category::Workflow,
        enforcement: Enforcement::Advisory,
        tags: &["git", "review"],
        recommended: false,
        guards: &[],
        body: SCOPED_HYGIENE_BODY,
    },
    BuiltinRule {
        id: "reuse-before-build",
        key: "reuse-before-build",
        title: "Reuse before you build",
        summary: "Search for an existing component or helper before writing a new one; extend it instead of forking a copy.",
        category: Category::Workflow,
        enforcement: Enforcement::Advisory,
        tags: &["architecture", "review"],
        recommended: false,
        guards: &[],
        body: REUSE_BEFORE_BUILD_BODY,
    },
    BuiltinRule {
        id: "outward-actions-need-request",
        key: "outward-actions-need-request",
        title: "Outward actions need an explicit request",
        summary: "Push, publish, deploy, open pull requests or send messages only when the developer asked for that action in this session.",
        category: Category::Safety,
        enforcement: Enforcement::Advisory,
        tags: &["safety", "workflow"],
        recommended: false,
        guards: &[],
        body: OUTWARD_ACTIONS_BODY,
    },
    BuiltinRule {
        id: "no-secrets-in-output",
        key: "no-secrets-in-output",
        title: "No secrets in output or commits",
        summary: "Never print, log, paste or commit credentials, tokens or private keys; redact them and ask the developer to handle them.",
        category: Category::Safety,
        enforcement: Enforcement::Advisory,
        tags: &["safety", "security"],
        recommended: false,
        guards: &[],
        body: NO_SECRETS_BODY,
    },
    BuiltinRule {
        id: "destructive-git-guard",
        key: "destructive-git-guard",
        title: "Block destructive Git history rewrites",
        summary: "Deny force pushes, hard resets, and destructive Git clean/checkout/restore commands, in any argument order, through the pre-tool gate.",
        category: Category::Safety,
        enforcement: Enforcement::Hard,
        tags: &["git", "safety"],
        recommended: false,
        guards: &[
            BuiltinGuard::Shell("git push --force"),
            BuiltinGuard::Shell("git push -f"),
            BuiltinGuard::Shell("git push --force-with-lease"),
            BuiltinGuard::Shell("git reset --hard"),
            BuiltinGuard::Shell("git clean -fd"),
            BuiltinGuard::Shell("git checkout -- ."),
            BuiltinGuard::Shell("git restore ."),
        ],
        body: DESTRUCTIVE_GIT_BODY,
    },
    BuiltinRule {
        id: "destructive-shell-guard",
        key: "destructive-shell-guard",
        title: "Block destructive shell and pipe-to-shell commands",
        summary: "Deny recursive deletion of root, home or the workspace, in any flag order, and piping commands into a shell.",
        category: Category::Safety,
        enforcement: Enforcement::Hard,
        tags: &["safety", "shell"],
        recommended: false,
        guards: &[
            BuiltinGuard::Shell("rm -rf /"),
            BuiltinGuard::Shell("rm -rf /*"),
            BuiltinGuard::Shell("rm -rf ~"),
            BuiltinGuard::Shell("rm -rf ~/*"),
            BuiltinGuard::Shell("rm -rf ."),
            BuiltinGuard::Shell("rm -rf *"),
            BuiltinGuard::Shell("| sh"),
            BuiltinGuard::Shell("| bash"),
            BuiltinGuard::Shell("| zsh"),
            BuiltinGuard::Shell("| dash"),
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
        recommended: false,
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
        let temp = precept_test_support::tempdir().unwrap();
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
        assert_eq!(
            rec,
            [
                "retry-memory-discipline",
                "session-handoff-discipline",
                "project-memory-upkeep",
                "suggest-lasting-preferences",
            ]
        );
    }
}
