//! How each rule of the selected project resolves (`context.resolve`): for
//! every key its agents could receive, each Profile rule and repository rule
//! file with whether it reaches them and why. Read-only; it never decides
//! anything, and its words come from the daemon's fixed reason codes.
use crate::i18n::Msg;
use crate::presentation::sanitize;
use serde::Deserialize;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum RulesScopeFilter {
    #[default]
    All,
    Repository,
    Project,
    Personal,
    Builtin,
}

impl RulesScopeFilter {
    pub fn matches(self, source: &str, scope: Option<&str>) -> bool {
        match self {
            Self::All => true,
            Self::Repository => source == "repository",
            Self::Builtin => source == "built_in",
            Self::Personal => source == "profile" && matches!(scope, Some("global" | "personal")),
            Self::Project => source == "profile" && scope == Some("project"),
        }
    }
    pub fn includes(self, rule: &Rule) -> bool {
        self.matches(&rule.source, rule.scope.as_deref())
    }
}

/// One rule of a key as the daemon explains it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Rule {
    /// `profile` or `repository`.
    pub source: String,
    /// A Profile rule's number.
    #[serde(default)]
    pub id: Option<serde_json::Value>,
    /// A Profile rule's `personal` or `project`.
    #[serde(default)]
    pub scope: Option<String>,
    /// A repository rule's file.
    #[serde(default)]
    pub file: Option<String>,
    /// `delivered` or `not_delivered`.
    pub outcome: String,
    pub reason: String,
    #[serde(default)]
    pub detail: String,
}

impl Rule {
    /// A Profile rule's number.
    pub fn profile_id(&self) -> Option<i64> {
        (self.source == "profile")
            .then(|| self.id.as_ref().and_then(serde_json::Value::as_i64))
            .flatten()
    }
    /// A repository rule's id (its file and key).
    pub fn repository_id(&self) -> Option<&str> {
        (self.source == "repository")
            .then(|| self.id.as_ref().and_then(serde_json::Value::as_str))
            .flatten()
    }
    /// A built-in rule's id.
    pub fn builtin_id(&self) -> Option<&str> {
        (self.source == "built_in")
            .then(|| self.id.as_ref().and_then(serde_json::Value::as_str))
            .flatten()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Key {
    pub key: String,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Resolved {
    pub keys: Vec<Key>,
    /// False when the daemon stopped describing rules at its bound.
    #[serde(default = "yes")]
    pub complete: bool,
}

fn yes() -> bool {
    true
}

impl Resolved {
    /// Parses and bounds a daemon reply.
    pub fn parse(value: serde_json::Value) -> Result<Self, &'static str> {
        let mut r: Self = serde_json::from_value(value).map_err(|_| "Unavailable")?;
        if r.keys.iter().map(|k| k.rules.len()).sum::<usize>() > 2000 {
            return Err("Unavailable");
        }
        for k in &mut r.keys {
            k.key = sanitize(&k.key, 120);
            for rule in &mut k.rules {
                rule.detail = sanitize(&rule.detail, 240);
                rule.file = rule.file.as_deref().map(|f| sanitize(f, 160));
            }
        }
        Ok(r)
    }
    /// How a Profile rule resolves, with the other rules of its key.
    pub fn profile(&self, id: i64) -> Option<(&Key, &Rule)> {
        self.keys.iter().find_map(|k| {
            k.rules
                .iter()
                .find(|r| r.profile_id() == Some(id))
                .map(|r| (k, r))
        })
    }
    /// How a repository rule resolves, with the other rules of its key.
    pub fn repository(&self, id: &str) -> Option<(&Key, &Rule)> {
        self.keys.iter().find_map(|k| {
            k.rules
                .iter()
                .find(|r| r.repository_id() == Some(id))
                .map(|r| (k, r))
        })
    }
    /// How an enabled built-in rule resolves, with the other rules of its key.
    pub fn builtin(&self, id: &str) -> Option<(&Key, &Rule)> {
        self.keys.iter().find_map(|k| {
            k.rules
                .iter()
                .find(|r| r.builtin_id() == Some(id))
                .map(|r| (k, r))
        })
    }
    /// How many rules end in each state, in [`STATES`] order, leaving out
    /// suggestions (they belong to Review) and empty states.
    pub fn counts(&self) -> Vec<(State, usize)> {
        STATES
            .iter()
            .map(|s| {
                let n = self
                    .keys
                    .iter()
                    .flat_map(|k| &k.rules)
                    .filter(|r| r.reason != "not_confirmed" && State::of(&r.reason) == *s)
                    .count();
                (*s, n)
            })
            .filter(|(_, n)| *n > 0)
            .collect()
    }
}

/// What a rule's resolution means to the operator, from the most to the
/// least in need of a decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Two rules disagree and nothing decides between them.
    Conflict,
    /// A repository file has uncommitted changes, so it is not served.
    Uncommitted,
    /// A repository rule allows other values than this one.
    NotAllowed,
    /// It reaches agents.
    Applies,
    /// It reaches agents as the allowed values of its key.
    Limits,
    /// Another rule of its key wins.
    Outranked,
    /// A repository rule decides its key.
    Replaced,
    /// The operator switched it off.
    Off,
    /// It applies only to other agents, languages, paths or tasks.
    Elsewhere,
    /// Not confirmed yet.
    Suggested,
}

pub const STATES: [State; 10] = [
    State::Conflict,
    State::Uncommitted,
    State::NotAllowed,
    State::Applies,
    State::Limits,
    State::Outranked,
    State::Replaced,
    State::Off,
    State::Elsewhere,
    State::Suggested,
];

/// How a state is marked: a decision waiting, a reached rule, or a quiet fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Attention,
    Reached,
    Quiet,
}

impl State {
    pub fn of(reason: &str) -> Self {
        match reason {
            "delivered" => Self::Applies,
            "constrains_values" => Self::Limits,
            "conflict" => Self::Conflict,
            "uncommitted" => Self::Uncommitted,
            "value_not_allowed" => Self::NotAllowed,
            "outranked" => Self::Outranked,
            "replaced_by_repository_rule" => Self::Replaced,
            "switched_off" => Self::Off,
            "not_confirmed" => Self::Suggested,
            _ => Self::Elsewhere,
        }
    }
    pub fn word(self) -> Msg {
        match self {
            Self::Conflict => Msg::ResolveConflict,
            Self::Uncommitted => Msg::ResolveUncommitted,
            Self::NotAllowed => Msg::ResolveNotAllowed,
            Self::Applies => Msg::ResolveApplies,
            Self::Limits => Msg::ResolveLimits,
            Self::Outranked => Msg::ResolveOutranked,
            Self::Replaced => Msg::ResolveReplaced,
            Self::Off => Msg::ResolveOff,
            Self::Elsewhere => Msg::ResolveElsewhere,
            Self::Suggested => Msg::ResolveSuggested,
        }
    }
    pub fn tone(self) -> Tone {
        match self {
            Self::Conflict | Self::Uncommitted | Self::NotAllowed => Tone::Attention,
            Self::Applies | Self::Limits => Tone::Reached,
            _ => Tone::Quiet,
        }
    }
}

/// Filter chip selection on the Rules → Effective view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RulesStateFilter {
    #[default]
    Applies,
    Off,
    Overridden,
}

/// The Rules page's resolution state for the selected project.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolution {
    /// The project the loaded resolution belongs to.
    pub project: Option<String>,
    pub data: Option<Resolved>,
    pub busy: bool,
    /// The last refusal (a fixed code).
    pub error: Option<String>,
    /// Cache key `(data_ptr, project, commit_seq)` for `data`.
    pub loaded_key: Option<(usize, String, Option<i64>)>,
}

impl crate::Model {
    /// Why a rule resolves as it does, in the operator's words, from the other
    /// rules of its key; nothing for a rule that simply reaches agents.
    pub fn resolution_reason(&self, key: &Key, rule: &Rule) -> Option<String> {
        let reached = |source: &str| {
            key.rules
                .iter()
                .find(|r| r.source == source && r.outcome == "delivered")
        };
        let file = |r: Option<&Rule>| r.and_then(|r| r.file.clone()).unwrap_or_default();
        Some(match State::of(&rule.reason) {
            State::Applies => return None,
            State::Outranked => match reached("profile").and_then(Rule::profile_id) {
                Some(id) => self
                    .word(Msg::ResolveWhyOutrankedBy)
                    .replace("{id}", &id.to_string()),
                None => self.word(Msg::ResolveWhyOutranked).to_owned(),
            },
            State::Replaced => self
                .word(Msg::ResolveWhyReplaced)
                .replace("{file}", &file(reached("repository"))),
            State::NotAllowed => self
                .word(Msg::ResolveWhyNotAllowed)
                .replace("{file}", &file(reached("repository"))),
            State::Conflict => self.word(Msg::ResolveWhyConflict).to_owned(),
            State::Uncommitted => self.word(Msg::ResolveWhyUncommitted).to_owned(),
            State::Limits => self.word(Msg::ResolveWhyLimits).to_owned(),
            State::Off => self.word(Msg::ResolveWhyOff).to_owned(),
            State::Elsewhere => self.word(Msg::ResolveWhyElsewhere).to_owned(),
            State::Suggested => self.word(Msg::ResolveWhySuggested).to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample() -> Resolved {
        Resolved::parse(json!({"contract_status":"ready","complete":true,"keys":[
            {"key":"style","rules":[
                {"source":"profile","id":7,"scope":"project","priority":10,"outcome":"delivered","reason":"delivered","detail":""},
                {"source":"profile","id":3,"scope":"personal","priority":0,"outcome":"not_delivered","reason":"outranked",
                 "detail":"rule #7 wins this key (project before personal, then priority, then newest)"},
                {"source":"profile","id":9,"scope":"personal","priority":0,"outcome":"not_delivered","reason":"not_confirmed","detail":"its status is suggested"}
            ]},
            {"key":"release","rules":[
                {"source":"repository","id":".precept/rules/release.md#release","file":".precept/rules/release.md",
                 "outcome":"not_delivered","reason":"uncommitted","detail":"the file has changes that are not committed"}
            ]}
        ]}))
        .unwrap()
    }

    #[test]
    fn scope_matches_only_its_source_and_both_personal_wire_names() {
        use RulesScopeFilter::*;
        for (source, scope, want) in [
            ("repository", None, Repository),
            ("built_in", None, Builtin),
            ("profile", Some("personal"), Personal),
            ("profile", Some("global"), Personal),
            ("profile", Some("project"), Project),
        ] {
            for filter in [All, Repository, Builtin, Personal, Project] {
                assert_eq!(
                    filter.matches(source, scope),
                    filter == All || filter == want
                );
            }
        }
        assert!(!Project.matches("profile", None));
        assert!(!Personal.matches("unknown", Some("global")));
    }
    #[test]
    fn rules_resolve_by_id_and_count_by_state() {
        let r = sample();
        let (key, rule) = r.profile(3).unwrap();
        assert_eq!(key.key, "style");
        assert_eq!(State::of(&rule.reason), State::Outranked);
        let (_, file) = r.repository(".precept/rules/release.md#release").unwrap();
        assert_eq!(State::of(&file.reason), State::Uncommitted);
        assert_eq!(State::Uncommitted.tone(), Tone::Attention);
        // A suggestion is counted in Review, not here.
        assert_eq!(
            r.counts(),
            vec![
                (State::Uncommitted, 1),
                (State::Applies, 1),
                (State::Outranked, 1)
            ]
        );
    }

    #[test]
    fn reasons_are_words_and_a_reached_rule_needs_none() {
        let r = sample();
        let m = crate::Model::fixture();
        let (key, won) = r.profile(7).unwrap();
        assert_eq!(m.resolution_reason(key, won), None);
        let (key, lost) = r.profile(3).unwrap();
        assert_eq!(
            m.resolution_reason(key, lost).unwrap(),
            "Rule #7 wins this key: project before personal, then priority, then newest"
        );
        let (key, file) = r.repository(".precept/rules/release.md#release").unwrap();
        assert!(
            m.resolution_reason(key, file)
                .unwrap()
                .starts_with("The file has uncommitted")
        );
    }

    #[test]
    fn oversized_replies_are_refused() {
        let rules: Vec<_> = (0..2001)
            .map(|i| json!({"source":"profile","id":i,"outcome":"delivered","reason":"delivered"}))
            .collect();
        assert!(Resolved::parse(json!({"keys":[{"key":"k","rules":rules}]})).is_err());
    }

    #[test]
    fn builtin_rules_resolve_by_id_and_surface_override_reasons() {
        let r = Resolved::parse(json!({"contract_status":"ready","complete":true,"keys":[
            {"key":"retry-memory-discipline","rules":[
                {"source":"built_in","id":"retry-memory-discipline","outcome":"delivered","reason":"delivered","detail":""}
            ]},
            {"key":"destructive-git-guard","rules":[
                {"source":"repository","id":"destructive-git-guard","file":".precept/rules/destructive-git-guard.md","outcome":"delivered","reason":"delivered","detail":""},
                {"source":"built_in","id":"destructive-git-guard","outcome":"not_delivered","reason":"replaced_by_repository_rule","detail":".precept/rules/destructive-git-guard.md decides this key"}
            ]}
        ]}))
        .unwrap();
        let (_, active) = r.builtin("retry-memory-discipline").unwrap();
        assert_eq!(State::of(&active.reason), State::Applies);
        let (key, overridden) = r.builtin("destructive-git-guard").unwrap();
        assert_eq!(State::of(&overridden.reason), State::Replaced);
        let m = crate::Model::fixture();
        assert_eq!(
            m.resolution_reason(key, overridden).unwrap(),
            ".precept/rules/destructive-git-guard.md decides this key."
        );
    }
}
