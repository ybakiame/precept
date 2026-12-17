//! Global Command Palette (`Ctrl+K`) index and matching over pages,
//! registered workspaces, active rules, and quick actions.
use crate::{
    Model,
    i18n::{self, Msg},
};

const MAX_RESULTS: usize = 36;
const MAX_RULE_RESULTS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteCategory {
    Pages,
    Workspaces,
    Rules,
    Actions,
}

impl PaletteCategory {
    pub fn heading(self) -> Msg {
        match self {
            Self::Pages => Msg::PaletteCategoryPages,
            Self::Workspaces => Msg::PaletteCategoryWorkspaces,
            Self::Rules => Msg::PaletteCategoryRules,
            Self::Actions => Msg::PaletteCategoryActions,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteDestination {
    Dashboard,
    Sessions,
    Assess,
    Memory,
    Review,
    RulesEffective,
    RulesBuiltin,
    GlobalPersonal,
    GlobalDefaults,
    ProjectAccess,
    SettingsApplication,
    SettingsDaemon,
    RulesProject,
    RuntimeChecks,
    Workspaces,
    Agents,
    PersonalSync,
    Diagnostics,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaletteAction {
    GoPage(PaletteDestination),
    SwitchProject(usize),
    OpenPreference(usize),
    OpenRepoRule(usize),
    OpenBuiltin(String),
    Reconnect,
    ToggleTheme,
    ToggleLanguage,
    OpenShortcuts,
    ToggleSidebar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteItem {
    pub category: PaletteCategory,
    pub title: String,
    pub subtitle: Option<String>,
    pub action: PaletteAction,
    pub shortcut: Option<String>,
    keywords: String,
}

impl PaletteItem {
    fn matches(&self, needle: &str) -> bool {
        if needle.is_empty() {
            return true;
        }
        self.title.to_ascii_lowercase().contains(needle)
            || self.title.to_lowercase().contains(needle)
            || self
                .subtitle
                .as_deref()
                .is_some_and(|s| s.to_lowercase().contains(needle))
            || self.keywords.to_lowercase().contains(needle)
    }
}

fn page_item(
    m: &Model,
    title: Msg,
    subtitle: Option<String>,
    dest: PaletteDestination,
    shortcut_id: Option<&str>,
    extra_kw: &str,
) -> PaletteItem {
    let en = i18n::tr(i18n::Locale::En, title);
    PaletteItem {
        category: PaletteCategory::Pages,
        title: m.word(title).to_owned(),
        subtitle,
        action: PaletteAction::GoPage(dest),
        shortcut: shortcut_id.and_then(|id| m.keymap.primary(id)),
        keywords: format!("{en} {extra_kw}"),
    }
}

/// Search across destinations, workspaces, active project rules, and global actions.
pub fn search(m: &Model, query: &str) -> Vec<PaletteItem> {
    let needle = query.trim().to_lowercase();
    let mut out = Vec::new();

    let pages = [
        page_item(
            m,
            Msg::Dashboard,
            None,
            PaletteDestination::Dashboard,
            Some("go.dashboard"),
            "overview home",
        ),
        page_item(
            m,
            Msg::ActivityTabSessions,
            Some(m.word(Msg::ActivityDestination).to_owned()),
            PaletteDestination::Sessions,
            None,
            "activity sessions work",
        ),
        page_item(
            m,
            Msg::ActivityTabAssess,
            Some(m.word(Msg::ActivityDestination).to_owned()),
            PaletteDestination::Assess,
            None,
            "activity assess levels evidence",
        ),
        page_item(
            m,
            Msg::MemoryDestination,
            None,
            PaletteDestination::Memory,
            None,
            "memory notes",
        ),
        page_item(
            m,
            Msg::ReviewHub,
            None,
            PaletteDestination::Review,
            Some("go.review"),
            "review suggestions inbox",
        ),
        page_item(
            m,
            Msg::RulesDestination,
            Some(m.word(Msg::RulesTabEffective).to_owned()),
            PaletteDestination::RulesEffective,
            Some("go.preferences"),
            "rules effective contracts preferences",
        ),
        page_item(
            m,
            Msg::RulesTabBuiltIn,
            Some(m.word(Msg::RulesDestination).to_owned()),
            PaletteDestination::RulesBuiltin,
            None,
            "builtin starter rules safety",
        ),
        page_item(
            m,
            Msg::GlobalRules,
            Some(m.word(Msg::PersonalPreferencesTab).to_owned()),
            PaletteDestination::GlobalPersonal,
            None,
            "personal preferences rules",
        ),
        page_item(
            m,
            Msg::ReviewTabConventions,
            Some(m.word(Msg::RulesDestination).to_owned()),
            PaletteDestination::RulesProject,
            None,
            "project conventions rules",
        ),
        page_item(
            m,
            Msg::RuntimeChecks,
            None,
            PaletteDestination::RuntimeChecks,
            None,
            "connection profile daemon setup",
        ),
        page_item(
            m,
            Msg::Projects,
            None,
            PaletteDestination::Workspaces,
            Some("go.workspaces"),
            "workspaces projects",
        ),
        page_item(
            m,
            Msg::DefaultsTab,
            Some(m.word(Msg::GlobalRules).into()),
            PaletteDestination::GlobalDefaults,
            None,
            "global rules built-in defaults",
        ),
        page_item(
            m,
            Msg::ProjectAccess,
            None,
            PaletteDestination::ProjectAccess,
            None,
            "share permissions gate repository agents",
        ),
        page_item(
            m,
            Msg::Harnesses,
            None,
            PaletteDestination::Agents,
            None,
            "agents harnesses mcp hooks",
        ),
        page_item(
            m,
            Msg::SyncDestination,
            None,
            PaletteDestination::PersonalSync,
            None,
            "sync age export import",
        ),
        page_item(
            m,
            Msg::Diagnostics,
            None,
            PaletteDestination::Diagnostics,
            Some("go.diagnostics"),
            "doctor lint diagnostics",
        ),
        page_item(
            m,
            Msg::ApplicationTab,
            Some(m.word(Msg::Settings).into()),
            PaletteDestination::SettingsApplication,
            None,
            "settings updates shortcuts",
        ),
        page_item(
            m,
            Msg::DaemonTab,
            Some(m.word(Msg::Settings).into()),
            PaletteDestination::SettingsDaemon,
            None,
            "settings daemon limits trust",
        ),
        page_item(
            m,
            Msg::Settings,
            Some(m.word(Msg::Appearance).into()),
            PaletteDestination::Settings,
            Some("go.settings"),
            "theme language appearance",
        ),
    ];
    for item in pages {
        if item.matches(&needle) {
            out.push(item);
        }
    }

    for (index, name) in m.project_names.iter().enumerate() {
        let display = m.display_name(name);
        let item = PaletteItem {
            category: PaletteCategory::Workspaces,
            title: display.clone(),
            subtitle: (display != *name).then(|| name.clone()),
            action: PaletteAction::SwitchProject(index),
            shortcut: None,
            keywords: format!("workspace project {name}"),
        };
        if item.matches(&needle) {
            out.push(item);
        }
    }

    let mut rule_hits = 0usize;
    if let Some(project) = m.project() {
        for (idx, pref) in project.context.preferences.iter().enumerate() {
            if rule_hits >= MAX_RULE_RESULTS {
                break;
            }
            let kind_word = if pref.scope == "global" {
                m.word(Msg::PaletteRulePersonal)
            } else {
                m.word(Msg::PaletteRuleProject)
            };
            let item = PaletteItem {
                category: PaletteCategory::Rules,
                title: pref.key.clone(),
                subtitle: Some(kind_word.to_owned()),
                action: PaletteAction::OpenPreference(idx),
                shortcut: None,
                keywords: format!("{} {}", pref.tags.join(" "), pref.value),
            };
            if item.matches(&needle) {
                out.push(item);
                rule_hits += 1;
            }
        }
        for (idx, repo_rule) in project.context.repository_rules.iter().enumerate() {
            if rule_hits >= MAX_RULE_RESULTS {
                break;
            }
            let title = repo_rule
                .title
                .clone()
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| repo_rule.key.clone());
            let item = PaletteItem {
                category: PaletteCategory::Rules,
                title,
                subtitle: Some(format!(
                    "{} · {}",
                    m.word(Msg::PaletteRuleRepository),
                    repo_rule.file
                )),
                action: PaletteAction::OpenRepoRule(idx),
                shortcut: None,
                keywords: format!(
                    "{} {} {}",
                    repo_rule.id,
                    repo_rule.key,
                    repo_rule.tags.join(" ")
                ),
            };
            if item.matches(&needle) {
                out.push(item);
                rule_hits += 1;
            }
        }
    }
    for builtin in crate::builtins::ALL {
        if rule_hits >= MAX_RULE_RESULTS {
            break;
        }
        let localized_title = i18n::builtin_words(builtin.id)
            .map(|(t, _)| m.word(t).to_owned())
            .unwrap_or_else(|| builtin.title.to_owned());
        let item = PaletteItem {
            category: PaletteCategory::Rules,
            title: localized_title,
            subtitle: Some(format!(
                "{} · {}",
                m.word(Msg::PaletteRuleBuiltin),
                builtin.id
            )),
            action: PaletteAction::OpenBuiltin(builtin.id.to_owned()),
            shortcut: None,
            keywords: format!("{} {} {}", builtin.id, builtin.key, builtin.tags.join(" ")),
        };
        if item.matches(&needle) {
            out.push(item);
            rule_hits += 1;
        }
    }

    let actions = [
        PaletteItem {
            category: PaletteCategory::Actions,
            title: m.word(Msg::Reconnect).to_owned(),
            subtitle: None,
            action: PaletteAction::Reconnect,
            shortcut: m.keymap.primary("reconnect"),
            keywords: "reconnect refresh reload".into(),
        },
        PaletteItem {
            category: PaletteCategory::Actions,
            title: m.word(Msg::KeyDarkLight).to_owned(),
            subtitle: None,
            action: PaletteAction::ToggleTheme,
            shortcut: m.keymap.primary("appearance.toggle"),
            keywords: "theme dark light appearance".into(),
        },
        PaletteItem {
            category: PaletteCategory::Actions,
            title: m.word(Msg::KeyLanguage).to_owned(),
            subtitle: None,
            action: PaletteAction::ToggleLanguage,
            shortcut: m.keymap.primary("language.toggle"),
            keywords: "language locale english chinese".into(),
        },
        PaletteItem {
            category: PaletteCategory::Actions,
            title: m.word(Msg::KeyShortcutsOpen).to_owned(),
            subtitle: None,
            action: PaletteAction::OpenShortcuts,
            shortcut: m.keymap.primary("shortcuts.open"),
            keywords: "shortcuts keys help".into(),
        },
        PaletteItem {
            category: PaletteCategory::Actions,
            title: m.word(Msg::KeySidebar).to_owned(),
            subtitle: None,
            action: PaletteAction::ToggleSidebar,
            shortcut: m.keymap.primary("sidebar.toggle"),
            keywords: "sidebar collapse expand".into(),
        },
    ];
    for item in actions {
        if item.matches(&needle) {
            out.push(item);
        }
    }

    out.truncate(MAX_RESULTS);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rules_access_and_settings_page_is_indexed_once() {
        use PaletteDestination::*;
        let m = Model::fixture();
        let items = search(&m, "");
        for d in [
            RulesEffective,
            RulesBuiltin,
            RulesProject,
            GlobalPersonal,
            GlobalDefaults,
            ProjectAccess,
            Agents,
            Settings,
            SettingsApplication,
            SettingsDaemon,
        ] {
            assert_eq!(
                items
                    .iter()
                    .filter(|i| i.action == PaletteAction::GoPage(d))
                    .count(),
                1,
                "{d:?}"
            );
        }
    }
    #[test]
    fn empty_query_returns_grouped_items_and_filters_by_id_or_locale() {
        let mut m = Model::fixture();
        let all = search(&m, "");
        assert!(all.iter().any(|i| i.category == PaletteCategory::Pages));
        assert!(
            all.iter()
                .any(|i| i.category == PaletteCategory::Workspaces)
        );
        assert!(all.iter().any(|i| i.category == PaletteCategory::Rules));
        assert!(all.iter().any(|i| i.category == PaletteCategory::Actions));

        let git = search(&m, "destructive-git-guard");
        assert!(git.iter().any(
            |i| matches!(&i.action, PaletteAction::OpenBuiltin(id) if id == "destructive-git-guard")
        ));

        m.locale = i18n::Locale::ZhCn;
        let zh = search(&m, "内置");
        assert!(
            zh.iter()
                .any(|i| i.action == PaletteAction::GoPage(PaletteDestination::RulesBuiltin))
        );
    }
}
