use super::formatting::{channel_word, decision_word};
use super::*;
use precept_ui_core::presentation::relative_rfc3339;

/// The History section inside the record sheet: bounded decision rows for the
/// inspected id, rendered as a quiet hairline list without nested cards.
pub(super) fn history_tab(model: Signal<Model>) -> AnyElement {
    let m = model.get();
    let Some(inspect) = m
        .operator
        .inspect
        .as_ref()
        .filter(|i| m.operator.selected_id == Some(i.record.id))
    else {
        return crate::ui::nothing();
    };
    let heading = text(m.word(Msg::ReviewHistoryTab))
        .role(AccessibilityRole::Header)
        .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || palette(model).muted);
    if inspect.decisions.is_empty() {
        return view()
            .gap_1p5()
            .flex_shrink_0()
            .child(heading)
            .child(
                text(m.word(Msg::ReviewHistoryEmpty))
                    .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            )
            .into_element();
    }
    let mut rows = ui::list(model);
    for d in inspect.decisions.iter().take(8) {
        let mut detail = format!(
            "{} · r{}→r{} · {} · {} {}",
            decision_word(m.locale, d.action),
            d.from_revision,
            d.to_revision,
            channel_word(m.locale, d.channel),
            m.word(Msg::ReviewCommit),
            d.receipt_commit_sequence
        );
        if let Some(by) = d.replaced_by {
            detail.push_str(&format!(
                " · {}",
                m.word(Msg::ReplacedBy).replace("{id}", &by.to_string())
            ));
        }
        let note = d.note.as_deref().map(|n| sanitize(n, 500));
        let decided = relative_rfc3339(m.locale, &d.decided_at);
        let mut copy = view().flex_1().min_w_0().gap_0p5().child(
            text(detail)
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).text),
        );
        if let Some(note) = note {
            copy = copy.child(
                text(note)
                    .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            );
        }
        rows = rows.row(
            ui::list_row(model)
                .compact()
                .align_start()
                .child(copy)
                .child(ui::time_label(model, decided)),
        );
    }
    view()
        .gap_1p5()
        .flex_shrink_0()
        .child(heading)
        .child(
            text(m.word(Msg::ReviewChannelNote))
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(rows)
        .into_element()
}
