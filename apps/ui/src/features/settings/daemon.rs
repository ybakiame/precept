use super::{note, word};
use crate::*;
use precept_ui_core::{
    DaemonSettings, SessionCapsDraft, i18n::Msg, operator::SessionCaps, projects::active_entry,
};
use tokens::palette;
use ui::{button, scale, setting_row, surface};

/// Reads daemon-held settings (`settings.get`) including agent-maintain state and
/// active agent-confirmed counts per scope.
pub(crate) fn load_daemon_settings(model: Signal<Model>) {
    let m = model.get_untracked();
    if !m.live || m.daemon_settings.busy {
        return;
    }
    let epoch = m.epoch;
    model.update(|m| m.daemon_settings.busy = true);
    crate::features::profile::call(
        model,
        "settings.get",
        serde_json::json!({}),
        move |_, m, r| {
            m.daemon_settings.busy = false;
            if m.epoch != epoch {
                return;
            }
            if let Ok(v) = r
                && let Ok(mut parsed) = serde_json::from_value::<DaemonSettings>(v)
            {
                let dirty_draft = m.daemon_settings.session_caps_draft
                    != SessionCapsDraft::from_caps(m.daemon_settings.session_caps);
                parsed.session_caps_draft = if dirty_draft {
                    m.daemon_settings.session_caps_draft.clone()
                } else {
                    SessionCapsDraft::from_caps(parsed.session_caps)
                };
                m.daemon_settings = parsed;
                m.daemon_settings.loaded_epoch = Some(epoch);
                m.daemon_settings.busy = false;
            }
        },
    );
}

/// Read once on entering a policy surface or invalidating its observed epoch.
/// A failed read stays unknown until the next entry or refresh.
pub(crate) fn watch(model: Signal<Model>) {
    let entry = computed(move || {
        model.with(|m| {
            let needed = match shell::current(m) {
                shell::Destination::Settings => {
                    m.settings_tab == precept_ui_core::SettingsTab::Daemon
                }
                shell::Destination::ProjectAccess => true,
                shell::Destination::GlobalRules => {
                    m.global_rules_tab == precept_ui_core::GlobalRulesTab::Personal
                }
                shell::Destination::Onboarding => {
                    m.onboarding_step == precept_ui_core::OnboardingStep::Agents
                }
                _ => false,
            };
            (needed && m.live && !observed(m)).then_some(m.epoch)
        })
    });
    effect(move || {
        if entry.get().is_some() {
            untracked(|| load_daemon_settings(model));
        }
    });
}

pub(crate) fn set_agent_maintain_personal(model: Signal<Model>, enabled: bool) {
    let m = model.get_untracked();
    if !observed(&m)
        || m.daemon_settings.busy
        || m.daemon_settings.agent_maintain_personal == enabled
    {
        return;
    }
    model.update(|m| m.daemon_settings.busy = true);
    crate::features::profile::call(
        model,
        "settings.agent_maintain_personal",
        serde_json::json!({ "enabled": enabled }),
        move |model, m, r| {
            m.daemon_settings.busy = false;
            match r {
                Ok(_) => {
                    m.daemon_settings.agent_maintain_personal = enabled;
                    m.daemon_settings.loaded_epoch = None;
                    ui::notify(
                        ui::Tone::Success,
                        m.word(if enabled {
                            Msg::ToastAgentMaintainPersonalOn
                        } else {
                            Msg::ToastAgentMaintainPersonalOff
                        }),
                    );
                }
                Err(code) => ui::notify(ui::Tone::Error, code),
            }
            spawn(async move { load_daemon_settings(model) });
        },
    );
}

pub(crate) fn set_agent_maintain_project(model: Signal<Model>, name: String, enabled: bool) {
    let m = model.get_untracked();
    if !m.live
        || m.agents.busy
        || m.daemon_settings.busy
        || !active_entry(&m)
            .is_some_and(|e| e.name == name && e.agents && e.propose && e.agent_maintain != enabled)
    {
        return;
    }
    model.update(|m| {
        m.agents.busy = true;
        m.daemon_settings.busy = true;
    });
    crate::features::profile::call(
        model,
        "project.agent_maintain",
        serde_json::json!({ "name": name, "enabled": enabled }),
        move |model, m, r| {
            m.agents.busy = false;
            m.daemon_settings.busy = false;
            match r {
                Ok(_) => {
                    m.daemon_settings.loaded_epoch = None;
                    ui::notify(
                        ui::Tone::Success,
                        m.word(if enabled {
                            Msg::ToastAgentMaintainProjectOn
                        } else {
                            Msg::ToastAgentMaintainProjectOff
                        }),
                    );
                }
                Err(code) => m.agents.error = Some(code.into()),
            }
            spawn(async move {
                crate::load(model);
                load_daemon_settings(model);
            });
        },
    );
}

/// Operator switches for letting agents create new advisory rules as
/// confirmed (off by default; not recommended).
pub(crate) fn personal_trust(model: Signal<Model>) -> impl IntoElement {
    let content = move || {
        let personal_row = setting_row(
            model,
            word(model, Msg::AgentMaintainPersonalTitle),
            ui::switch_id(
                model,
                "global.agent-maintain.personal",
                word(model, Msg::AgentMaintainPersonalTitle),
                move || model.get().daemon_settings.agent_maintain_personal,
                move || {
                    let m = model.get();
                    !observed(&m) || m.daemon_settings.busy
                },
                move |enabled| set_agent_maintain_personal(model, enabled),
            ),
        )
        .help(word(model, Msg::AgentMaintainPersonalHelp))
        .divided(false);

        let personal_meta = dynamic(move || {
            let m = model.get();
            let count_text = m.word(Msg::AgentMaintainCount).replace(
                "{n}",
                &m.daemon_settings
                    .agent_maintained_personal_count
                    .to_string(),
            );
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .pb_2()
                .child(
                    ui::badge(model, m.word(Msg::AgentMaintainNotRecommended))
                        .variant(ui::BadgeVariant::Warning),
                )
                .child(
                    text(count_text)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .into_element()
        });

        view().child(personal_row).child(personal_meta)
    };
    surface(model)
        .title_fn(word(model, Msg::PersonalTrust))
        .child(when(move || model.with(observed), content))
        .child(when(
            move || !model.with(observed),
            move || note(model, Msg::DoctorNotRead),
        ))
}
pub(crate) fn observed(m: &Model) -> bool {
    m.live && m.daemon_settings.loaded_epoch == Some(m.epoch)
}
pub(super) fn agent_trust_surface(model: Signal<Model>) -> impl IntoElement {
    let summary = move |project: bool| {
        let target = if project {
            shell::Destination::ProjectAccess
        } else {
            shell::Destination::GlobalRules
        };
        let label = move || {
            let m = model.get();
            if project {
                format!(
                    "{} · {}",
                    m.word(Msg::AgentMaintainProjectTitle),
                    m.selected_project
                        .as_ref()
                        .map(|name| m.display_name(name))
                        .unwrap_or_default()
                )
                .into()
            } else {
                m.word(Msg::AgentMaintainPersonalTitle).into()
            }
        };
        setting_row(
            model,
            label,
            button(model, "")
                .test_id(if project {
                    "settings.trust.project"
                } else {
                    "settings.trust.personal"
                })
                .label_fn(word(model, Msg::ManageTrust))
                .on_press(move || shell::go(model, target)),
        )
        .help(move || {
            let m = model.get();
            let d = &m.daemon_settings;
            if !observed(&m) {
                return m.word(Msg::DoctorNotRead).into();
            }
            let (on, n) = if project {
                let Some(e) = active_entry(&m) else {
                    return m.word(Msg::DoctorNotRead).into();
                };
                (
                    e.agent_maintain,
                    d.agent_maintained_project_counts
                        .get(&e.name)
                        .copied()
                        .unwrap_or(0),
                )
            } else {
                (d.agent_maintain_personal, d.agent_maintained_personal_count)
            };
            format!(
                "{} · {}",
                m.word(if on { Msg::BuiltinOn } else { Msg::BuiltinOff }),
                m.word(Msg::AgentMaintainCount)
                    .replace("{n}", &n.to_string())
            )
            .into()
        })
        .divided(project)
    };
    surface(model)
        .title_fn(word(model, Msg::AgentTrustHeading))
        .child(summary(false))
        .child(when(
            move || active_entry(&model.get()).is_some(),
            move || summary(true),
        ))
}

pub(crate) fn save_session_caps(model: Signal<Model>) {
    let m = model.get_untracked();
    if !observed(&m) || m.daemon_settings.busy {
        return;
    }
    let Some(caps) = m.daemon_settings.session_caps_draft.parse() else {
        return;
    };
    model.update(|m| m.daemon_settings.busy = true);
    crate::features::profile::call(
        model,
        "settings.session_caps",
        serde_json::to_value(caps).unwrap_or_default(),
        move |model, m, r| {
            m.daemon_settings.busy = false;
            match r {
                Ok(_) => {
                    m.daemon_settings.session_caps = caps;
                    m.daemon_settings.session_caps_draft = SessionCapsDraft::from_caps(caps);
                    m.daemon_settings.loaded_epoch = None;
                    ui::notify(ui::Tone::Success, m.word(Msg::ToastSessionCapsSaved));
                }
                Err(code) => ui::notify(ui::Tone::Error, code),
            }
            spawn(async move { load_daemon_settings(model) });
        },
    );
}

pub(crate) fn reset_session_caps(model: Signal<Model>) {
    let m = model.get_untracked();
    if !observed(&m) || m.daemon_settings.busy {
        return;
    }
    model.update(|m| m.daemon_settings.busy = true);
    crate::features::profile::call(
        model,
        "settings.session_caps",
        serde_json::json!({ "reset": true }),
        move |model, m, r| {
            m.daemon_settings.busy = false;
            match r {
                Ok(_) => {
                    let defaults = SessionCaps::default();
                    m.daemon_settings.session_caps = defaults;
                    m.daemon_settings.session_caps_draft = SessionCapsDraft::from_caps(defaults);
                    m.daemon_settings.loaded_epoch = None;
                    ui::notify(ui::Tone::Success, m.word(Msg::ToastSessionCapsReset));
                }
                Err(code) => ui::notify(ui::Tone::Error, code),
            }
            spawn(async move { load_daemon_settings(model) });
        },
    );
}

fn cap_row(
    model: Signal<Model>,
    label: Msg,
    id: &'static str,
    divided: bool,
    read: impl Fn(&SessionCapsDraft) -> &str + Copy + 'static,
    write: impl Fn(&mut SessionCapsDraft, String) + Copy + 'static,
) -> impl IntoElement {
    setting_row(
        model,
        word(model, label),
        view().w(px(96.0)).child(
            ui::input(model, "")
                .test_id(id)
                .label_fn(word(model, label))
                .value(move || read(&model.get().daemon_settings.session_caps_draft).to_owned())
                .disabled(move || {
                    let m = model.get();
                    !observed(&m) || m.daemon_settings.busy
                })
                .on_change(move |v: &str| {
                    model.update(|m| write(&mut m.daemon_settings.session_caps_draft, v.into()))
                }),
        ),
    )
    .divided(divided)
}

/// Configurable daemon work-session limits.
pub(super) fn session_caps_surface(model: Signal<Model>) -> impl IntoElement {
    let rows = view()
        .gap_0()
        .child(cap_row(
            model,
            Msg::SessionCapsSessions,
            "settings.session-caps.sessions",
            false,
            |d| &d.max_sessions,
            |d, v| d.max_sessions = v,
        ))
        .child(cap_row(
            model,
            Msg::SessionCapsItems,
            "settings.session-caps.items",
            true,
            |d| &d.max_items,
            |d, v| d.max_items = v,
        ))
        .child(cap_row(
            model,
            Msg::SessionCapsClaims,
            "settings.session-caps.claims",
            true,
            |d| &d.max_claims,
            |d, v| d.max_claims = v,
        ))
        .child(cap_row(
            model,
            Msg::SessionCapsConstraints,
            "settings.session-caps.constraints",
            true,
            |d| &d.max_constraints,
            |d, v| d.max_constraints = v,
        ))
        .child(cap_row(
            model,
            Msg::SessionCapsTakeovers,
            "settings.session-caps.takeovers",
            true,
            |d| &d.max_takeovers,
            |d, v| d.max_takeovers = v,
        ))
        .child(cap_row(
            model,
            Msg::SessionCapsDecisions,
            "settings.session-caps.decisions",
            true,
            |d| &d.max_decisions,
            |d, v| d.max_decisions = v,
        ))
        .child(cap_row(
            model,
            Msg::SessionCapsInactiveDecisions,
            "settings.session-caps.inactive-decisions",
            true,
            |d| &d.max_inactive_decisions,
            |d, v| d.max_inactive_decisions = v,
        ));

    let invalid = dynamic(move || {
        let m = model.get();
        if m.daemon_settings.session_caps_draft.parse().is_some() {
            return crate::ui::nothing();
        }
        text(m.word(Msg::SessionCapsInvalid))
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).error)
            .into_element()
    });

    let actions = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            button(model, "")
                .test_id("settings.session-caps.save")
                .label_fn(word(model, Msg::SessionCapsSave))
                .variant(ui::ButtonVariant::Primary)
                .disabled(move || {
                    let m = model.get();
                    !observed(&m)
                        || m.daemon_settings.busy
                        || m.daemon_settings
                            .session_caps_draft
                            .parse()
                            .is_none_or(|parsed| parsed == m.daemon_settings.session_caps)
                })
                .on_press(move || save_session_caps(model)),
        )
        .child(
            button(model, "")
                .test_id("settings.session-caps.reset")
                .label_fn(word(model, Msg::SessionCapsReset))
                .disabled(move || {
                    let m = model.get();
                    !observed(&m)
                        || m.daemon_settings.busy
                        || (m.daemon_settings.session_caps.is_default()
                            && m.daemon_settings.session_caps_draft == SessionCapsDraft::default())
                })
                .on_press(move || reset_session_caps(model)),
        );

    surface(model)
        .title_fn(word(model, Msg::SessionCapsHeading))
        .child(note(model, Msg::SessionCapsHelp))
        .child(rows)
        .child(invalid)
        .child(actions)
}
