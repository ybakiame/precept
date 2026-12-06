use super::word;
use crate::*;
use precept_ui_core::{DaemonSettings, i18n::Msg, projects::active_entry};
use tokens::palette;
use ui::{scale, setting_row, surface};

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
                && let Ok(parsed) = serde_json::from_value::<DaemonSettings>(v)
            {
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
