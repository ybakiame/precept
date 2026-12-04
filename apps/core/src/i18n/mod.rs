//! Exhaustive UI catalog. Repository/user values and protocol evidence are never translated.

macro_rules! msg_keys {
    ($($key:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Msg { $($key),* }
        impl Msg { pub const ALL: &'static [Self] = &[$(Self::$key),*]; }
    };
}

macro_rules! text_catalog {
    ($($key:ident => $value:literal),* $(,)?) => {
        pub(super) fn text(message: Msg) -> &'static str {
            match message { $(Msg::$key => $value,)* }
        }
    };
}

mod en;
mod types;
mod zh_cn;

pub use types::{Locale, Msg};

pub fn tr(locale: Locale, message: Msg) -> &'static str {
    match locale {
        Locale::En => en::text(message),
        Locale::ZhCn => zh_cn::text(message),
    }
}

/// Localized `(title, summary)` message keys for a curated built-in rule id.
pub fn builtin_words(id: &str) -> Option<(Msg, Msg)> {
    Some(match id {
        "retry-memory-discipline" => (Msg::BuiltinRetryTitle, Msg::BuiltinRetrySummary),
        "verification-honesty" => (
            Msg::BuiltinVerificationTitle,
            Msg::BuiltinVerificationSummary,
        ),
        "session-handoff-discipline" => (Msg::BuiltinSessionTitle, Msg::BuiltinSessionSummary),
        "scoped-change-hygiene" => (Msg::BuiltinHygieneTitle, Msg::BuiltinHygieneSummary),
        "reuse-before-build" => (Msg::BuiltinReuseTitle, Msg::BuiltinReuseSummary),
        "destructive-git-guard" => (Msg::BuiltinGitGuardTitle, Msg::BuiltinGitGuardSummary),
        "destructive-shell-guard" => (Msg::BuiltinShellGuardTitle, Msg::BuiltinShellGuardSummary),
        "sensitive-files-guard" => (
            Msg::BuiltinSensitiveGuardTitle,
            Msg::BuiltinSensitiveGuardSummary,
        ),
        "project-memory-upkeep" => (Msg::BuiltinMemoryTitle, Msg::BuiltinMemorySummary),
        "suggest-lasting-preferences" => {
            (Msg::BuiltinPreferenceTitle, Msg::BuiltinPreferenceSummary)
        }
        "outward-actions-need-request" => (Msg::BuiltinOutwardTitle, Msg::BuiltinOutwardSummary),
        "no-secrets-in-output" => (Msg::BuiltinSecretsTitle, Msg::BuiltinSecretsSummary),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_builtin_rule_has_a_title_and_summary() {
        for rule in precept_core::builtins::ALL {
            assert!(builtin_words(rule.id).is_some(), "{}", rule.id);
        }
    }
    #[test]
    fn both_catalogs_are_complete_and_controls_are_not_in_translations() {
        for locale in [Locale::En, Locale::ZhCn] {
            for key in Msg::ALL {
                let text = tr(locale, *key);
                assert!(!text.is_empty());
                assert!(!text.chars().any(char::is_control));
            }
        }
        assert_eq!(Locale::parse("zh-CN"), Some(Locale::ZhCn));
        assert_eq!(Locale::parse("en"), Some(Locale::En));
        assert_eq!(Locale::parse("../../profile"), None);
    }
}
