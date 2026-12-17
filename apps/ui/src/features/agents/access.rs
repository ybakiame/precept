use super::configuration::gate_row;
use super::state::{active_entry, set_propose, set_shared, word};
use super::*;
use precept_ui_core::presentation::{sanitize, shorten_home};
use ui::{list, section, setting_row};

/// Project permissions and the independent pre-tool gate.
pub(super) fn project_access(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || {
        let m = model.get();
        (
            active_entry(&m).filter(|e| m.selected_project.as_ref() == Some(&e.name)),
            m.locale,
        )
    });
    dynamic(move || {
        let (Some(entry), _) = state.get() else {
            return crate::ui::nothing();
        };
        let m = model.get_untracked();
        let name = entry.name.clone();
        let shared = entry.agents;
        let toggle_name = name.clone();
        let spoken_name = entry.label.clone().unwrap_or_else(|| name.clone());
        let workspace = sanitize(&spoken_name, 64);
        let root = shorten_home(&entry.root);
        let heading = m
            .word(Msg::AgentsAccessHeading)
            .replace("{workspace}", &workspace);
        let read_body = m.word(Msg::AgentsAccessReadBody).replace("{root}", &root);

        let share_row = setting_row(
            model,
            word(model, Msg::AgentsAccessReadTitle),
            ui::switch_id(
                model,
                "agents.access.share",
                move || {
                    model
                        .get()
                        .word(Msg::ShareWithAgents)
                        .replace("{name}", &spoken_name)
                        .into()
                },
                move || shared,
                move || model.get().agents.busy,
                move |on| set_shared(model, toggle_name.clone(), on),
            ),
        )
        .help(move || read_body.clone().into());

        view()
            .gap_3()
            .child(ui::callout(
                model,
                m.word(Msg::AccessScope).replace("{workspace}", &workspace),
            ))
            .child(dynamic(move || {
                let m = model.get();
                let Some(code) = &m.agents.error else {
                    return ui::nothing();
                };
                ui::callout(model, m.failure_words(code))
                    .tone(ui::CalloutTone::Warning)
                    .into_element()
            }))
            .child(
                section(model, heading).child(
                    list(model)
                        .row(share_row)
                        .row(suggest_row(model, &entry))
                        .row(view().pl_4().child(agent_maintain_row(model, &entry))),
                ),
            )
            .child(section(model, m.word(Msg::GateSection)).child(list(model).row(gate_row(model))))
            .into_element()
    })
}

/// Whether agents may add new advisory project conventions as confirmed (off by
/// default; not recommended).
fn agent_maintain_row(model: Signal<Model>, entry: &ProjectEntry) -> impl IntoElement {
    let m = model.get_untracked();
    let on = entry.agent_maintain;
    let name = entry.name.clone();
    let help = if entry.agents && entry.propose {
        m.word(Msg::AgentMaintainProjectHelp).to_owned()
    } else {
        format!(
            "{} {}",
            m.word(Msg::AgentMaintainProjectHelp),
            m.word(Msg::AgentMaintainRequiresPropose)
        )
    };
    setting_row(
        model,
        word(model, Msg::AgentMaintainProjectTitle),
        ui::switch_id(
            model,
            "agents.access.maintain",
            word(model, Msg::AgentMaintainProjectTitle),
            move || on,
            move || {
                let m = model.get();
                m.agents.busy
                    || m.daemon_settings.busy
                    || !active_entry(&m).is_some_and(|e| e.agents && e.propose)
            },
            move |enabled| {
                crate::features::settings::set_agent_maintain_project(model, name.clone(), enabled)
            },
        ),
    )
    .indented(true)
    .help(move || help.clone().into())
    .extra(
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(
                ui::badge(model, m.word(Msg::AgentMaintainNotRecommended))
                    .variant(ui::BadgeVariant::Warning),
            )
            .child(
                text(move || {
                    let m = model.get();
                    if !crate::features::settings::daemon::observed(&m) {
                        return m.word(Msg::DoctorNotRead).to_owned();
                    }
                    let n = active_entry(&m)
                        .and_then(|e| {
                            m.daemon_settings
                                .agent_maintained_project_counts
                                .get(&e.name)
                                .copied()
                        })
                        .unwrap_or(0);
                    m.word(Msg::AgentMaintainCount)
                        .replace("{n}", &n.to_string())
                })
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
            ),
    )
}

/// Whether the project's agents may suggest rules (`suggest_rule`).
pub(super) fn suggest_row(model: Signal<Model>, entry: &ProjectEntry) -> impl IntoElement {
    let on = entry.propose;
    let name = entry.name.clone();
    let spoken = entry.label.clone().unwrap_or_else(|| entry.name.clone());
    setting_row(
        model,
        word(model, Msg::SuggestRowTitle),
        ui::switch_id(
            model,
            "agents.access.propose",
            move || {
                model
                    .get()
                    .word(Msg::SuggestSwitch)
                    .replace("{name}", &spoken)
                    .into()
            },
            move || on,
            move || model.get().agents.busy || !entry_shared(&model.get()),
            move |enabled| set_propose(model, name.clone(), enabled),
        ),
    )
    .indented(true)
    .help(word(
        model,
        if on { Msg::SuggestOn } else { Msg::SuggestOff },
    ))
}

pub(super) fn entry_shared(m: &Model) -> bool {
    active_entry(m).is_some_and(|e| e.agents)
}
