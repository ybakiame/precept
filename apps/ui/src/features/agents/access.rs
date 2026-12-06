use super::configuration::gate_row;
use super::state::{active_entry, set_propose, set_shared, word};
use super::*;
use precept_ui_core::presentation::{sanitize, shorten_home};
use ui::{list, list_row, section};

/// Access toggles for the currently selected workspace, rendered as one
/// hairline list under a muted section heading (no nested cards).
pub(super) fn project_access(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || {
        let m = model.get();
        (active_entry(&m), m.locale)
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

        let share_row = list_row(model)
            .child(
                view()
                    .flex_1()
                    .min_w(px(160.0))
                    .gap_0p5()
                    .child(text(m.word(Msg::AgentsAccessReadTitle)).font_weight(FontWeight::MEDIUM))
                    .child(
                        text(read_body)
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    ),
            )
            .child(ui::switch_id(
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
            ));

        section(model, heading)
            .child(
                list(model)
                    .row(share_row)
                    .row(suggest_row(model, &entry))
                    .row(agent_maintain_row(model, &entry))
                    .row(gate_row(model)),
            )
            .into_element()
    })
}

/// Whether agents may add new advisory project conventions as confirmed (off by
/// default; not recommended).
fn agent_maintain_row(model: Signal<Model>, entry: &ProjectEntry) -> impl IntoElement {
    let m = model.get_untracked();
    let on = entry.agent_maintain;
    let name = entry.name.clone();
    let active_count = m
        .daemon_settings
        .agent_maintained_project_counts
        .get(&entry.name)
        .copied()
        .unwrap_or(0);
    let count_text = m
        .word(Msg::AgentMaintainCount)
        .replace("{n}", &active_count.to_string());
    let can_toggle = entry.agents && entry.propose;
    let mut left = view()
        .flex_1()
        .min_w(px(160.0))
        .gap_0p5()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .child(
                    text(word(model, Msg::AgentMaintainProjectTitle))
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    ui::badge(model, m.word(Msg::AgentMaintainNotRecommended))
                        .variant(ui::BadgeVariant::Warning),
                ),
        )
        .child(
            text(m.word(Msg::AgentMaintainProjectHelp))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(
            text(count_text)
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    if !can_toggle {
        left = left.child(
            text(m.word(Msg::AgentMaintainRequiresPropose))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );
    }
    list_row(model).child(left).child(ui::switch_id(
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
    ))
}

/// Whether the project's agents may suggest rules (`suggest_rule`).
pub(super) fn suggest_row(model: Signal<Model>, entry: &ProjectEntry) -> impl IntoElement {
    let m = model.get_untracked();
    let on = entry.propose;
    let name = entry.name.clone();
    let spoken = entry.label.clone().unwrap_or_else(|| entry.name.clone());
    list_row(model)
        .child(
            view()
                .flex_1()
                .min_w(px(160.0))
                .gap_0p5()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .child(
                            text(word(model, Msg::SuggestRowTitle)).font_weight(FontWeight::MEDIUM),
                        )
                        .child(ui::info(
                            model,
                            word(model, Msg::SuggestRowTitle),
                            word(model, Msg::SuggestHelp),
                        )),
                )
                .child(
                    text(m.word(if on { Msg::SuggestOn } else { Msg::SuggestOff }))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        )
        .child(ui::switch_id(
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
        ))
}

pub(super) fn entry_shared(m: &Model) -> bool {
    active_entry(m).is_some_and(|e| e.agents)
}
