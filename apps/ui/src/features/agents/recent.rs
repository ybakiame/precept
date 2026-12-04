use super::*;
use precept_ui_core::presentation::relative_ms;
use ui::{ButtonSize, list, list_row, section_fn, time_label_mono, time_text};

/// One event: relative time (absolute UTC in tooltip), what happened,
/// deduplicated actor, and exception-only outcome badge.
pub(crate) fn activity_row(
    model: Signal<Model>,
    m: &Model,
    e: &precept_ui_core::activity::Event,
) -> ui::ListRow {
    let when = relative_ms(m.locale, e.at_ms);
    let mut r = list_row(model)
        .compact()
        .child(
            view()
                .w(px(88.0))
                .flex_shrink_0()
                .child(time_label_mono(model, when)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(180.0))
                .gap_0p5()
                .child(text(m.activity_summary(e)))
                .child(
                    text(m.activity_who(e))
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        );
    if let Some((word, tone)) = m.activity_outcome(e) {
        r = r.trailing(badge(model, word).variant(match tone {
            precept_ui_core::activity::Tone::Neutral => BadgeVariant::Neutral,
            precept_ui_core::activity::Tone::Warning => BadgeVariant::Warning,
            precept_ui_core::activity::Tone::Danger => BadgeVariant::Danger,
        }));
    }
    r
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
        .child(
            text(move || {
                let m = model.get();
                let chain = m
                    .agents
                    .activity
                    .page
                    .as_ref()
                    .and_then(|p| p.chain.clone());
                match chain {
                    Some(c) if !c.ok => m
                        .word(Msg::ChainBroken)
                        .replace("{n}", &c.broken_at.unwrap_or(0).to_string()),
                    Some(c) => m
                        .word(if c.dropped > 0 {
                            Msg::ChainOkDropped
                        } else {
                            Msg::ChainOk
                        })
                        .replace("{n}", &c.entries.to_string()),
                    None => String::new(),
                }
            })
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        )
        .child(
            button(model, "")
                .test_id("activity.refresh")
                .label_fn(word(model, Msg::RefreshList))
                .spoken(word(model, Msg::ActivityRefresh))
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Ghost)
                .icon(ui::icons::RESET)
                .loading(move || model.get().agents.activity.busy)
                .on_press(move || {
                    if let Some(name) = model.get().selected_project.clone() {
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
                    .text_size(px(scale::text::CAPTION))
                    .text_color(move || palette(model).error)
                    .into_element();
            }
            let Some(page) = a.page else {
                return view().into_element();
            };
            if page.events.is_empty() {
                return surface(model)
                    .child(ui::empty(model, m.word(Msg::ActivityEmpty)).icon(ui::icons::AGENTS))
                    .into_element();
            }
            let headline: AnyElement = match page.last_read() {
                Some(e) => {
                    let when = relative_ms(m.locale, e.at_ms);
                    let line = m
                        .word(Msg::ActivityLastRead)
                        .replace("{time}", &when.relative)
                        .replace("{client}", &m.activity_who(e));
                    time_text(model, line, when.absolute)
                }
                None => text(m.word(Msg::ActivityNeverRead))
                    .text_size(px(scale::text::CAPTION))
                    .text_color(move || palette(model).muted)
                    .into_element(),
            };
            let mut rows = list(model).test_id("activity.list");
            for e in page.events.iter().take(SHOWN) {
                rows = rows.row(activity_row(model, &m, e));
            }
            view().gap_2().child(headline).child(rows).into_element()
        }))
}
