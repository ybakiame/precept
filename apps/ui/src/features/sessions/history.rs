//! Explicit project-scoped decision search and source navigation.
use super::*;
use precept_ui_core::work::history::{Move, Relation};

pub(super) fn read(model: Signal<Model>, direction: Move) {
    let mut request = None;
    model.update(|m| {
        if let Some(project) = m.selected_project.clone()
            && m.sessions.project.as_ref() == Some(&project)
            && m.sessions.history.query.chars().count() <= 120
            && let Some((seq, args)) = m.sessions.history.begin(&project, direction)
        {
            request = Some((m.epoch, project, seq, args));
        }
    });
    if let Some((epoch, project, seq, args)) = request {
        super::super::profile::call(model, "sessions.decisions", args, move |_, m, reply| {
            if m.epoch == epoch
                && m.selected_project.as_ref() == Some(&project)
                && m.sessions.project.as_ref() == Some(&project)
            {
                m.sessions.history.finish(&project, seq, reply);
            }
        });
    }
}

pub(super) fn toggle(model: Signal<Model>) -> impl IntoElement {
    button(model, "")
        .test_id("sessions.history")
        .label_fn(word(model, Msg::HistoryTitle))
        .size(ButtonSize::Small)
        .variant(ButtonVariant::Ghost)
        .selected(move || model.with(|m| m.sessions.history.visible))
        .disabled(move || {
            model.with(|m| m.selected_project.is_none() || m.sessions.project != m.selected_project)
        })
        .on_press(move || {
            let show = model.with(|m| !m.sessions.history.visible);
            model.update(|m| {
                m.sessions.history.clear();
                m.sessions.history.visible = show;
            });
            if show {
                read(model, Move::First);
            }
        })
}

pub(super) fn panel(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || model.with(|m| (m.sessions.history.clone(), m.locale)));
    let controls = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .child(
            view().flex_1().min_w(px(160.)).child(
                ui::input(model, "")
                    .test_id("history.query")
                    .label_fn(word(model, Msg::HistoryPlaceholder))
                    .placeholder_fn(word(model, Msg::HistoryPlaceholder))
                    .value(move || model.with(|m| m.sessions.history.query.clone()))
                    .on_change(move |q: &str| model.update(|m| m.sessions.history.edit(q)))
                    .on_submit(move |_: &str| read(model, Move::First)),
            ),
        )
        .child(
            button(model, "")
                .test_id("history.search")
                .label_fn(word(model, Msg::HistorySearch))
                .disabled(move || model.with(|m| m.sessions.history.query.chars().count() > 120))
                .loading(move || model.with(|m| m.sessions.history.busy))
                .on_press(move || read(model, Move::First)),
        )
        .child(
            button(model, "")
                .test_id("history.all")
                .label_fn(word(model, Msg::HistoryAll))
                .variant(ButtonVariant::Ghost)
                .selected(move || model.with(|m| m.sessions.history.all))
                .on_press(move || {
                    model.update(|m| m.sessions.history.all = !m.sessions.history.all);
                    read(model, Move::First);
                }),
        );
    view().gap_3().child(controls).child(dynamic(move || {
        let (history, _) = state.get();
        let m = model.get_untracked();
        let Some(page) = &history.page else {
            let label = match history.error.as_deref() {
                Some("Conflict") => m.word(Msg::HistoryStale).to_owned(),
                Some(code) => m.failure_words(code),
                None if history.query.chars().count() > 120 => m.word(Msg::HistoryLimit).to_owned(),
                None if history.busy => m.word(Msg::RecordsLoading).to_owned(),
                _ => m.word(Msg::HistoryScope).to_owned(),
            };
            return caption_line(model, label);
        };
        let mut body = view().gap_3();
        if page.excluded_revisions > 0 {
            body = body.child(caption_line(
                model,
                m.word(Msg::HistoryExcluded)
                    .replace("{n}", &page.excluded_revisions.to_string()),
            ));
        }
        if page.decisions.is_empty() {
            return body
                .child(caption_line(model, m.word(Msg::HistoryEmpty).to_owned()))
                .into_element();
        }
        let mut rows = list(model).test_id("history.results");
        for (index, entry) in page.decisions.iter().enumerate() {
            let id = entry.session_id.clone();
            let rev = entry.rev;
            let project = m.sessions.project.clone();
            let relation = m.word(match entry.revision_relation {
                Relation::Same => Msg::HistorySame,
                Relation::Different => Msg::HistoryDifferent,
                Relation::Unknown => Msg::HistoryUnknown,
            });
            let hash = entry
                .head
                .as_deref()
                .map(|h| format!(" {}", &h[..7]))
                .unwrap_or_default();
            let meta = format!(
                "{} · {}{} · {}",
                entry.goal,
                relation,
                hash,
                relative_ms(m.locale, entry.at_ms).relative
            );
            let mut content = view()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(text(entry.text.clone()).font_weight(FontWeight::SEMIBOLD));
            if let Some(reason) = &entry.reason {
                content = content.child(text(reason.clone()));
            }
            let spoken = format!(
                "{} {} {meta}",
                entry.text,
                entry.reason.as_deref().unwrap_or_default()
            );
            rows = rows.row(
                list_row(model)
                    .align_start()
                    .test_id(
                        [
                            "history.source.1",
                            "history.source.2",
                            "history.source.3",
                            "history.source.4",
                            "history.source.5",
                        ][index],
                    )
                    .spoken(move || spoken.clone().into())
                    .on_press(move || {
                        model.update(|m| {
                            if m.selected_project != project || m.sessions.project != project {
                                return;
                            }
                            if m.sessions.list.as_ref().is_some_and(|items| {
                                items.iter().any(|s| s.id == id && s.rev == rev)
                            }) {
                                m.sessions.open = Some(id.clone());
                            } else {
                                ui::notify(ui::Tone::Info, m.word(Msg::HistorySourceMissing));
                            }
                        })
                    })
                    .child(content.child(caption_line(model, meta))),
            );
        }
        let range = m
            .word(Msg::HistoryRange)
            .replace("{from}", &(history.offset() + 1).to_string())
            .replace(
                "{to}",
                &(history.offset() + page.decisions.len()).to_string(),
            )
            .replace("{total}", &page.total.to_string());
        let first = history.offset() == 0;
        let last = !history.has_next();
        let mut footer = view()
            .flex_row()
            .items_center()
            .gap_2()
            .child(caption_line(model, range));
        if !first || !last {
            for (id, label, dir, disabled) in [
                (
                    "history.previous",
                    Msg::HistoryPrevious,
                    Move::Previous,
                    first,
                ),
                ("history.next", Msg::HistoryNext, Move::Next, last),
            ] {
                footer = footer.child(
                    button(model, "")
                        .test_id(id)
                        .label_fn(word(model, label))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Small)
                        .disabled(move || disabled)
                        .on_press(move || read(model, dir)),
                );
            }
        }
        body.child(caption_line(model, m.word(Msg::HistoryScope).to_owned()))
            .child(rows)
            .child(footer)
            .into_element()
    }))
}
