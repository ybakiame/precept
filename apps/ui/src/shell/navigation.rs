use crate::*;
use features::{connection, profile, review};
use precept_ui_core::{OnboardingStep, Section, SetupTab, i18n::Msg, operator::ReviewMode};

/// Every top-level sidebar destination: flat, unambiguous, mutually exclusive.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Destination {
    Onboarding,
    Dashboard,
    ProjectAccess,
    GlobalRules,
    Rules,
    Agents,
    /// Agents' work sessions.
    Sessions,
    /// Agents' project memory.
    Memory,
    /// Achieved levels by commit.
    Assess,
    Review,
    RuntimeChecks,
    Workspaces,
    PersonalSync,
    Diagnostics,
    Settings,
}

impl Destination {
    pub(crate) fn test_id(self) -> &'static str {
        match self {
            Self::Onboarding => "nav.onboarding",
            Self::Dashboard => "nav.dashboard",
            Self::GlobalRules => "nav.global-rules",
            Self::ProjectAccess => "nav.project-access",
            Self::Rules => "nav.rules",
            Self::Agents => "nav.agents",
            Self::Sessions => "nav.sessions",
            Self::Memory => "nav.memory",
            Self::Assess => "nav.assess",
            Self::Review => "nav.review",
            Self::RuntimeChecks => "nav.runtime-checks",
            Self::Workspaces => "nav.workspaces",
            Self::PersonalSync => "nav.personal-sync",
            Self::Diagnostics => "nav.diagnostics",
            Self::Settings => "nav.settings",
        }
    }
}

pub(crate) fn current(m: &Model) -> Destination {
    if m.onboarding_open {
        Destination::Onboarding
    } else if m.operator.open {
        if m.operator.mode == ReviewMode::Inbox {
            Destination::Review
        } else if m.operator.mode == ReviewMode::Personal {
            Destination::GlobalRules
        } else {
            Destination::Rules
        }
    } else if m.setup_open {
        if m.setup_tab == SetupTab::Workspaces {
            Destination::Workspaces
        } else {
            Destination::RuntimeChecks
        }
    } else if m.sync_open {
        Destination::PersonalSync
    } else if m.project_access_page {
        Destination::ProjectAccess
    } else if m.global_rules_tab == precept_ui_core::GlobalRulesTab::Builtins {
        Destination::GlobalRules
    } else if m.agents_page {
        Destination::Agents
    } else if m.sessions_page {
        Destination::Sessions
    } else if m.memory_page {
        Destination::Memory
    } else if m.assess_page {
        Destination::Assess
    } else if m.settings {
        Destination::Settings
    } else {
        match m.section {
            Section::Dashboard => Destination::Dashboard,
            Section::Projects => Destination::Workspaces,
            Section::Rules => Destination::Rules,
            Section::Diagnostics => Destination::Diagnostics,
        }
    }
}

fn leave_workspaces(m: &mut Model) {
    m.onboarding_open = false;
    m.rules_builtin_open = false;
    m.palette_open = false;
    m.rule_document.close();
    m.operator.open = false;
    m.operator.review = None;
    m.operator.delete_arm = None;
    m.settings = false;
    m.setup_open = false;
    m.sync_open = false;
    m.agents_page = false;
    m.project_access_page = false;
    m.global_rules_tab = Default::default();
    m.sessions_page = false;
    m.memory_page = false;
    m.assess_page = false;
}

/// Opens Runtime checks directly on `tab` (Connection, Profile, or Workspaces).
pub(crate) fn go_setup(model: Signal<Model>, tab: SetupTab) {
    if model.get_untracked().onboarding_open {
        let step = match tab {
            SetupTab::Connection => OnboardingStep::Connection,
            SetupTab::Profile => OnboardingStep::Profile,
            SetupTab::Workspaces => OnboardingStep::Workspace,
        };
        go_onboarding(model, step);
    } else {
        model.update(|m| {
            leave_workspaces(m);
            m.setup_open = true;
            m.setup_tab = tab;
        });
    }
    if tab == SetupTab::Connection {
        connection::opened(model);
    }
}

/// Moves inside the launch guide without opening the normal workspace shell.
/// The same observed prerequisites guard rail presses and footer continuation.
pub(crate) fn go_onboarding(model: Signal<Model>, step: OnboardingStep) {
    let allowed = match step {
        OnboardingStep::Connection => true,
        OnboardingStep::Profile => {
            model.get_untracked().live
                && features::setup::step_done(&model.get_untracked(), SetupTab::Connection)
        }
        OnboardingStep::Workspace => {
            model.get_untracked().live
                && features::setup::step_done(&model.get_untracked(), SetupTab::Profile)
        }
        OnboardingStep::Agents | OnboardingStep::Complete => {
            model.get_untracked().live
                && [
                    SetupTab::Connection,
                    SetupTab::Profile,
                    SetupTab::Workspaces,
                ]
                .into_iter()
                .all(|tab| features::setup::step_done(&model.get_untracked(), tab))
        }
    };
    if !allowed {
        return;
    }
    let tab = match step {
        OnboardingStep::Connection => SetupTab::Connection,
        OnboardingStep::Profile => SetupTab::Profile,
        OnboardingStep::Workspace | OnboardingStep::Agents | OnboardingStep::Complete => {
            SetupTab::Workspaces
        }
    };
    model.update(|m| {
        leave_workspaces(m);
        m.onboarding_open = true;
        m.onboarding_step = step;
        m.setup_tab = tab;
        m.section = Section::Dashboard;
    });
    if step == OnboardingStep::Connection {
        connection::opened(model);
    }
}

/// Closes the launch guide without disabling automatic opening on future launches.
pub(crate) fn close_onboarding(model: Signal<Model>) {
    model.update(|m| {
        leave_workspaces(m);
        m.section = Section::Dashboard;
    });
}

/// Completes or permanently dismisses the launch guide so it stops auto-opening.
pub(crate) fn dismiss_onboarding(model: Signal<Model>) {
    model.update(|m| {
        leave_workspaces(m);
        m.launch_guide_dismissed = true;
        m.section = Section::Dashboard;
    });
}

/// Reopens the guide from Runtime checks at the first incomplete required step.
pub(crate) fn reopen_onboarding(model: Signal<Model>) {
    let step = if !features::setup::step_done(&model.get_untracked(), SetupTab::Connection) {
        OnboardingStep::Connection
    } else if !features::setup::step_done(&model.get_untracked(), SetupTab::Profile) {
        OnboardingStep::Profile
    } else if !features::setup::step_done(&model.get_untracked(), SetupTab::Workspaces) {
        OnboardingStep::Workspace
    } else {
        OnboardingStep::Agents
    };
    go_onboarding(model, step);
}

/// Opens Context directly on the pending queue or a reviewed record scope.
pub(crate) fn go_review(model: Signal<Model>, mode: ReviewMode) {
    review::open_mode(model, mode);
}

pub(crate) fn global_defaults(model: Signal<Model>) {
    model.update(|m| {
        leave_workspaces(m);
        m.global_rules_tab = precept_ui_core::GlobalRulesTab::Builtins;
    });
}

/// Goes to `destination` (each opener keeps its own reads and guards).
pub(crate) fn go(model: Signal<Model>, destination: Destination) {
    match destination {
        Destination::Onboarding => reopen_onboarding(model),
        Destination::Review => review::open(model),
        Destination::RuntimeChecks => {
            let tab = model.get().setup_tab;
            go_setup(
                model,
                if tab == SetupTab::Workspaces {
                    SetupTab::Connection
                } else {
                    tab
                },
            );
        }
        Destination::Workspaces => go_setup(model, SetupTab::Workspaces),
        Destination::PersonalSync => {
            let need_read = model.get_untracked().profile_info.is_none();
            model.update(|m| {
                leave_workspaces(m);
                m.sync_open = true;
            });
            if need_read {
                profile::read(model);
            }
        }
        Destination::ProjectAccess => model.update(|m| {
            leave_workspaces(m);
            m.project_access_page = true;
        }),
        Destination::GlobalRules => go_review(model, ReviewMode::Personal),
        Destination::Settings => model.update(|m| {
            leave_workspaces(m);
            m.settings = true;
        }),
        Destination::Agents => model.update(|m| {
            leave_workspaces(m);
            m.agents_page = true;
        }),
        Destination::Sessions => model.update(|m| {
            leave_workspaces(m);
            m.sessions_page = true;
        }),
        Destination::Memory => model.update(|m| {
            leave_workspaces(m);
            m.memory_page = true;
        }),
        Destination::Assess => model.update(|m| {
            leave_workspaces(m);
            m.assess_page = true;
        }),
        Destination::Dashboard => model.update(|m| {
            leave_workspaces(m);
            m.set_section(Section::Dashboard);
        }),
        Destination::Rules => model.update(|m| {
            leave_workspaces(m);
            m.set_section(Section::Rules);
        }),
        Destination::Diagnostics => model.update(|m| {
            leave_workspaces(m);
            m.set_section(Section::Diagnostics);
        }),
    }
}

pub(super) fn title_key(destination: Destination) -> Msg {
    match destination {
        Destination::Onboarding => Msg::LaunchGuide,
        Destination::Dashboard => Msg::Dashboard,
        Destination::Rules => Msg::RulesDestination,
        Destination::GlobalRules => Msg::GlobalRules,
        Destination::ProjectAccess => Msg::ProjectAccess,
        Destination::Agents => Msg::Harnesses,
        Destination::Memory => Msg::MemoryDestination,
        Destination::Sessions | Destination::Assess => Msg::ActivityDestination,
        Destination::Review => Msg::ReviewHub,
        Destination::RuntimeChecks => Msg::RuntimeChecks,
        Destination::Workspaces => Msg::Projects,
        Destination::PersonalSync => Msg::SyncDestination,
        Destination::Diagnostics => Msg::Diagnostics,
        Destination::Settings => Msg::Settings,
    }
}

/// Whether the current destination has a copyable read-only snapshot page.
pub(crate) fn copyable_destination(d: Destination) -> bool {
    matches!(
        d,
        Destination::Dashboard | Destination::Rules | Destination::Diagnostics
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_automation_ids_are_stable_and_unique() {
        let destinations = [
            Destination::Onboarding,
            Destination::Dashboard,
            Destination::Rules,
            Destination::GlobalRules,
            Destination::ProjectAccess,
            Destination::Agents,
            Destination::Sessions,
            Destination::Memory,
            Destination::Assess,
            Destination::Review,
            Destination::RuntimeChecks,
            Destination::Workspaces,
            Destination::PersonalSync,
            Destination::Diagnostics,
            Destination::Settings,
        ];
        let ids = destinations.map(Destination::test_id);
        assert_eq!(
            ids,
            [
                "nav.onboarding",
                "nav.dashboard",
                "nav.rules",
                "nav.global-rules",
                "nav.project-access",
                "nav.agents",
                "nav.sessions",
                "nav.memory",
                "nav.assess",
                "nav.review",
                "nav.runtime-checks",
                "nav.workspaces",
                "nav.personal-sync",
                "nav.diagnostics",
                "nav.settings",
            ]
        );
        for (index, id) in ids.iter().enumerate() {
            assert!(!ids[..index].contains(id), "duplicate automation id {id}");
        }
    }
}
