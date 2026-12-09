use super::*;
use precept_ui_core::presentation::relative_ms;
use ui::{ButtonSize, list, list_row, section_fn};

/// One line per event, with the exact time and stamp available on the row.
pub(crate) fn activity_row(
    model: Signal<Model>,
    m: &Model,
    e: &precept_ui_core::activity::Event,
) -> ui::ListRow {
    let when = relative_ms(m.locale, e.at_ms);
    let actor = m.activity_actor(e);
    let summary = m.activity_summary(e);
    let detail = format!("{summary} · {} · {}", when.absolute, m.activity_who(e));
    let mut r = list_row(model)
        .compact()
        .test_id("activity.event")
        .child(
            text(when.relative)
                .w(px(scale::layout::LIST_TIME))
                .flex_shrink_0()
                .font_family(ui::fonts::UI_MONO)
                .tabular_nums()
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .truncate(),
        )
        .child(text(summary).flex_1().min_w_0().truncate());
    if let Some((word, tone)) = m.activity_outcome(e) {
        r = r.trailing(badge(model, word).variant(match tone {
            precept_ui_core::activity::Tone::Neutral => BadgeVariant::Neutral,
            precept_ui_core::activity::Tone::Warning => BadgeVariant::Warning,
            precept_ui_core::activity::Tone::Danger => BadgeVariant::Danger,
        }));
    }
    r.child(
        text(actor)
            .w(px(scale::layout::LIST_ACTOR))
            .flex_shrink_0()
            .text_right()
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).muted)
            .truncate(),
    )
    .details(detail)
}

/// The most events listed (the daemon keeps more; Refresh reads the newest).
const SHOWN: usize = 50;

/// Recent agent activity of the selected project, with its chain status
/// (shown on the Sessions page).
pub(crate) fn activity(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || {
        let m = model.get();
        (m.agents.activity.clone(), m.locale)
    });
    let trailing = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(dynamic(move || {
            let (activity, _) = state.get();
            let Some(page) = activity.page else {
                return ui::nothing();
            };
            let m = model.get_untracked();
            let last_read = match page.last_read() {
                Some(event) => {
                    let when = relative_ms(m.locale, event.at_ms);
                    m.word(Msg::ActivityLastRead)
                        .replace("{time}", &when.relative)
                        .replace("{client}", &m.activity_actor(event))
                }
                None => m.word(Msg::ActivityNeverRead).into(),
            };
            let Some(chain) = page.chain else {
                return text(last_read)
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted)
                    .into_element();
            };
            let summary = if chain.ok {
                m.word(if chain.dropped > 0 {
                    Msg::ChainOkDropped
                } else {
                    Msg::ChainOk
                })
                .replace("{n}", &chain.entries.to_string())
            } else {
                m.word(Msg::ChainBroken)
                    .replace("{n}", &chain.broken_at.unwrap_or(0).to_string())
            };
            view()
                .accessible(true)
                .label(summary.clone())
                .accessibility_description(last_read.clone())
                .focusable(true)
                .focus_visible(move |s| s.ring(px(2.0)).ring_color(palette(model).primary))
                .child(
                    text(summary)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .tooltip(ui::tooltip(
                    model,
                    text(last_read).text_size(scale::text::sized(scale::text::CAPTION)),
                ))
                .into_element()
        }))
        .child(
            button(model, "")
                .test_id("activity.refresh")
                .label_fn(word(model, Msg::RefreshList))
                .spoken(word(model, Msg::ActivityRefresh))
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Ghost)
                .icon(ui::icons::RESET)
                .loading(move || model.with(|m| m.agents.activity.busy || m.sessions.busy))
                .on_press(move || {
                    if let Some(name) = model.get().selected_project.clone() {
                        crate::features::sessions::load(model, name.clone());
                        load_activity(model, name);
                    }
                }),
        );

    section_fn(model, word(model, Msg::ActivityTitle))
        .trailing(trailing)
        .child(dynamic(move || {
            let (a, _) = state.get();
            let m = model.get_untracked();
            if let Some(code) = a.error {
                return text(m.failure_words(&code))
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).error)
                    .into_element();
            }
            let Some(page) = a.page else {
                return crate::ui::nothing();
            };
            if page.events.is_empty() {
                return surface(model)
                    .child(ui::empty(model, m.word(Msg::ActivityEmpty)).icon(ui::icons::AGENTS))
                    .into_element();
            }
            let counts = page.binding_counts();
            let mut details = Vec::new();
            for count in counts {
                let mut sources = Vec::new();
                for (n, source) in [
                    (count.roots, "roots"),
                    (count.cwd, "cwd"),
                    (count.config, "config"),
                ] {
                    if n > 0 {
                        sources.push(format!("{n} {source}"));
                    }
                }
                if let Some(agent) = count.agent {
                    details.push(format!("{}: {}", agent.label, sources.join(", ")));
                }
            }
            let mut rows = list(model).test_id("activity.list");
            for e in page.events.iter().take(SHOWN) {
                rows = rows.row(activity_row(model, &m, e));
            }
            if details.is_empty() {
                rows.into_element()
            } else {
                view()
                    .gap_2()
                    .child(
                        text(
                            m.word(Msg::ActivityBindingCounts)
                                .replace("{details}", &details.join(" · ")),
                        )
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                    )
                    .child(rows)
                    .into_element()
            }
        }))
}
