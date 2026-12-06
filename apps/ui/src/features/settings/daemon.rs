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
    if !m.live {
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

/// Keeps daemon settings fresh when the operator opens Settings or Agents on a
/// live daemon connection.
pub(crate) fn watch(model: Signal<Model>) {
    let ready = computed(move || {
        let m = model.get();
        let dest = shell::current(&m);
        let needed = m.settings
            || matches!(
                dest,
                shell::Destination::Settings | shell::Destination::Agents
            );
        (
            needed
                && m.live
                && !m.daemon_settings.busy
                && m.daemon_settings.loaded_epoch != Some(m.epoch),
            m.epoch,
        )
    });
    effect(move || {
        if ready.get().0 {
            untracked(|| load_daemon_settings(model));
        }
    });
}

pub(crate) fn set_agent_maintain_personal(model: Signal<Model>, enabled: bool) {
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
pub(super) fn agent_trust_surface(model: Signal<Model>) -> impl IntoElement {
    let personal_row = setting_row(
        model,
        word(model, Msg::AgentMaintainPersonalTitle),
        ui::switch_id(
            model,
            "settings.agent-maintain.personal",
            word(model, Msg::AgentMaintainPersonalTitle),
            move || model.get().daemon_settings.agent_maintain_personal,
            move || {
                let m = model.get();
                !m.live || m.daemon_settings.busy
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

    let project_block = dynamic(move || {
        let m = model.get();
        let Some(entry) = active_entry(&m) else {
            return crate::ui::nothing();
        };
        let count = m
            .daemon_settings
            .agent_maintained_project_counts
            .get(&entry.name)
            .copied()
            .unwrap_or(0);
        let project_name = entry.name.clone();
        let can_enable = entry.agents && entry.propose;
        let on = entry.agent_maintain;
        let count_text = m
            .word(Msg::AgentMaintainCount)
            .replace("{n}", &count.to_string());
        let mut block = view()
            .gap_0()
            .child(
                setting_row(
                    model,
                    word(model, Msg::AgentMaintainProjectTitle),
                    ui::switch_id(
                        model,
                        "settings.agent-maintain.project",
                        word(model, Msg::AgentMaintainProjectTitle),
                        move || on,
                        move || {
                            let m = model.get();
                            !m.live
                                || m.daemon_settings.busy
                                || m.agents.busy
                                || !active_entry(&m).is_some_and(|e| e.agents && e.propose)
                        },
                        move |enabled| {
                            set_agent_maintain_project(model, project_name.clone(), enabled)
                        },
                    ),
                )
                .help(word(model, Msg::AgentMaintainProjectHelp))
                .divided(true),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .pb_1()
                    .child(
                        ui::badge(model, m.word(Msg::AgentMaintainNotRecommended))
                            .variant(ui::BadgeVariant::Warning),
                    )
                    .child(
                        text(count_text)
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    ),
            );
        if !can_enable {
            block = block.child(
                text(m.word(Msg::AgentMaintainRequiresPropose))
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            );
        }
        block.into_element()
    });

    surface(model)
        .title_fn(word(model, Msg::AgentTrustHeading))
        .child(
            view()
                .gap_1()
                .child(personal_row)
                .child(personal_meta)
                .child(project_block),
        )
}

pub(crate) fn save_session_caps(model: Signal<Model>) {
    let m = model.get_untracked();
    if !m.live || m.daemon_settings.busy {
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
    if !m.live || m.daemon_settings.busy {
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
                    !m.live || m.daemon_settings.busy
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
                    !m.live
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
                    !m.live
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
