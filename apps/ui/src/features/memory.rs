//! Memory: the selected project's memory, as agents keep it (environment,
//! cautions, lessons, attempts), heaviest first within each kind, with why
//! each note weighs what it does. The operator pins, edits (a correction
//! kept in history), restores, deletes or clears notes.
use crate::*;
use precept_ui_core::{
    i18n::Msg,
    memory::{
        Entry, Kind, StateFilter, author, links, matches_filter, matches_filters, prunable_ids,
        usage, why,
    },
    presentation::relative_ms,
};
use tokens::palette;
use ui::{
    BadgeVariant, ButtonSize, ButtonVariant, ChipVariant, badge, button, chip, list_group_header,
    scale, surface, tabs, time_label, time_text,
};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.get().word(key).into()
}

fn kind_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Environment => icons::CODE,
        Kind::Caution => icons::ALERT,
        Kind::Lesson => icons::MEMORY,
        Kind::Attempt => icons::LIST,
    }
}

/// Reads the project's memory.
pub(crate) fn load(model: Signal<Model>, project: String) {
    model.update(|m| {
        let s = &mut m.memory;
        if s.project.as_deref() != Some(project.as_str()) {
            *s = Default::default();
        }
        s.project = Some(project.clone());
        s.busy = true;
        s.error = None;
        s.loaded_key = None;
    });
    let epoch = model.get().epoch;
    let project_name = project.clone();
    super::profile::call(
        model,
        "memories.list",
        serde_json::json!({ "project": project }),
        move |_, m, r| {
            if m.epoch != epoch || m.memory.project.as_deref() != Some(project_name.as_str()) {
                return;
            }
            m.memory.busy = false;
            match r.and_then(precept_ui_core::memory::parse) {
                Ok(list) => {
                    m.memory.list = Some(list);
                    m.memory.loaded_key = Some((epoch, project_name));
                }
                Err(code) => {
                    m.memory.loaded_key = None;
                    m.memory.error = Some(code.into());
                }
            }
        },
    );
}

/// Keeps project memory aligned with the active workspace on Memory, Dashboard
/// (disputed notes & repeated attempts) and Diagnostics (disputed-notes check).
pub(crate) fn watch(model: Signal<Model>) {
    let ready = computed(move || {
        let m = model.get();
        let dest = shell::current(&m);
        let diagnostics = dest == shell::Destination::Diagnostics;
        let active = m.memory_page || diagnostics || dest == shell::Destination::Dashboard;
        (
            active && m.live && m.data.is_some(),
            diagnostics,
            m.epoch,
            m.selected_project.clone(),
        )
    });
    effect(move || {
        let (shown, diagnostics, epoch, project) = ready.get();
        if !shown {
            untracked(|| model.update(|m| m.memory.loaded_key = None));
            return;
        }
        if let Some(project) = project {
            untracked(|| {
                if diagnostics
                    || model.get_untracked().memory.loaded_key.as_ref()
                        != Some(&(epoch, project.clone()))
                {
                    load(model, project);
                }
            });
        }
    });
}

/// One operator call on the project's memory; the list is read again after.
fn change(
    model: Signal<Model>,
    method: &'static str,
    params: serde_json::Value,
    done: impl FnOnce(&mut Model) + 'static,
) {
    let m = model.get_untracked();
    let Some(project) = m
        .memory
        .project
        .clone()
        .filter(|p| Some(p) == m.selected_project.as_ref())
    else {
        return;
    };
    let epoch = m.epoch;
    let mut params = params;
    params["project"] = project.clone().into();
    model.update(|m| {
        m.memory.busy = true;
        m.memory.error = None;
    });
    super::profile::call(model, method, params, move |model, m, r| {
        if m.epoch != epoch || m.selected_project.as_ref() != Some(&project) {
            return;
        }
        m.memory.busy = false;
        match r {
            Ok(_) => done(m),
            Err("Conflict") => m.memory.error = Some(m.word(Msg::MemoryTitleTaken).into()),
            Err(code) => m.memory.error = Some(code.into()),
        }
        spawn(async move {
            let m = model.get_untracked();
            if m.epoch == epoch && m.selected_project.as_ref() == Some(&project) {
                load(model, project);
            }
        });
    });
}

fn set_pin(model: Signal<Model>, id: String, pinned: bool) {
    change(
        model,
        "memories.edit",
        serde_json::json!({ "id": id, "pinned": pinned }),
        |_| {},
    );
}

fn save_edit(model: Signal<Model>) {
    let m = model.get();
    let Some(id) = m.memory.edit.clone() else {
        return;
    };
    let (title, body) = (
        m.memory.title.trim().to_owned(),
        m.memory.body.trim().to_owned(),
    );
    change(
        model,
        "memories.edit",
        serde_json::json!({ "id": id, "title": title, "body": body }),
        |m| {
            m.memory.edit = None;
            ui::notify(ui::Tone::Success, m.word(Msg::ToastMemorySaved));
        },
    );
}

fn restore(model: Signal<Model>, id: String, index: Option<usize>) {
    change(
        model,
        "memories.restore",
        serde_json::json!({ "id": id, "index": index }),
        |m| ui::notify(ui::Tone::Success, m.word(Msg::ToastMemorySaved)),
    );
}

fn delete(model: Signal<Model>) {
    let Some(id) = model.get().memory.delete.clone() else {
        return;
    };
    change(
        model,
        "memories.delete",
        serde_json::json!({ "id": id }),
        |m| {
            m.memory.delete = None;
            m.memory.open = None;
            ui::notify(ui::Tone::Success, m.word(Msg::ToastMemoryDeleted));
        },
    );
}

fn clear(model: Signal<Model>) {
    change(model, "memories.clear", serde_json::json!({}), |m| {
        m.memory.clear = false;
        m.memory.open = None;
        m.memory.selected.clear();
        m.memory.select_mode = false;
        ui::notify(ui::Tone::Success, m.word(Msg::ToastMemoryCleared));
    });
}

fn delete_batch(model: Signal<Model>) {
    let ids: Vec<String> = model.get().memory.selected.iter().cloned().collect();
    if ids.is_empty() {
        model.update(|m| m.memory.delete_batch_open = false);
        return;
    }
    let count = ids.len();
    change(
        model,
        "memories.delete_batch",
        serde_json::json!({ "ids": ids }),
        move |m| {
            m.memory.delete_batch_open = false;
            m.memory.selected.clear();
            m.memory.select_mode = false;
            if m.memory.open.as_ref().is_some_and(|id| ids.contains(id)) {
                m.memory.open = None;
            }
            ui::notify(
                ui::Tone::Success,
                m.word(Msg::ToastMemoryDeletedBatch)
                    .replace("{n}", &count.to_string()),
            );
        },
    );
}

/// Opens Review on this project's conventions with a new draft taken from
/// the note: its title as the key, its text as the value, its kind as the
/// tag. Saving files an ordinary suggestion to confirm; the note stays.
fn propose_rule(model: Signal<Model>, e: &Entry) {
    crate::shell::go_review(model, precept_ui_core::operator::ReviewMode::Project);
    let (key, value, tag) = (
        precept_ui_core::memory::rule_key(&e.title),
        e.body.clone(),
        e.kind.tag().to_owned(),
    );
    model.update(|m| {
        m.memory.open = None;
        m.rule_document.open(precept_ui_core::rule_document::Draft {
            destination: precept_ui_core::rule_document::Destination::Project,
            title: e.title.clone(),
            key,
            manual_key: true,
            body: value,
            tags: vec![tag],
            ..Default::default()
        });
    });
}

fn caption(model: Signal<Model>, t: String) -> AnyElement {
    text(t)
        .text_size(px(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
        .into_element()
}

/// The entry's state badges: pinned, changed often, fading, edited by you.
fn badges(model: Signal<Model>, m: &Model, e: &Entry) -> AnyElement {
    let mut row = view().flex_row().flex_wrap().gap_1();
    for (on, msg, variant) in [
        (e.pinned, Msg::MemoryPinned, BadgeVariant::Info),
        (e.unstable, Msg::MemoryUnstable, BadgeVariant::Warning),
        (e.fading, Msg::MemoryFading, BadgeVariant::Neutral),
        (
            e.edited_by_operator,
            Msg::MemoryEditedByYou,
            BadgeVariant::Neutral,
        ),
        (
            e.proposed.is_some(),
            Msg::MemoryProposed,
            BadgeVariant::Info,
        ),
        (
            e.resolved_by.is_some(),
            Msg::MemoryResolved,
            BadgeVariant::Success,
        ),
        (
            e.disputed.is_some(),
            Msg::MemoryDisputed,
            BadgeVariant::Warning,
        ),
    ] {
        if on {
            row = row.child(badge(model, m.word(msg)).variant(variant));
        }
    }
    row.into_element()
}

/// Compact inline row badges (only the highest-signal tags so rows stay one line).
fn row_badges(model: Signal<Model>, m: &Model, e: &Entry) -> AnyElement {
    let mut row = view().flex_row().items_center().gap_1().flex_shrink_0();
    for (on, msg, variant) in [
        (
            e.disputed.is_some(),
            Msg::MemoryDisputed,
            BadgeVariant::Warning,
        ),
        (e.pinned, Msg::MemoryPinned, BadgeVariant::Info),
        (e.unstable, Msg::MemoryUnstable, BadgeVariant::Warning),
        (e.fading, Msg::MemoryFading, BadgeVariant::Neutral),
        (
            e.proposed.is_some(),
            Msg::MemoryProposed,
            BadgeVariant::Info,
        ),
        (
            e.resolved_by.is_some(),
            Msg::MemoryResolved,
            BadgeVariant::Success,
        ),
    ] {
        if on {
            row = row.child(badge(model, m.word(msg)).variant(variant));
        }
    }
    row.into_element()
}

/// The release and commit the note was written and last confirmed on, when
/// it was kept after stamps existed.
fn stamps(m: &Model, e: &Entry) -> Option<String> {
    use precept_ui_core::presentation::stamp_words;
    let written = e.written_on.as_ref()?;
    let confirmed = e.confirmed_on.as_ref().unwrap_or(written);
    Some(
        m.word(Msg::MemoryStamps)
            .replace("{written}", &stamp_words(written))
            .replace("{confirmed}", &stamp_words(confirmed)),
    )
}

/// Compact weight & recall metric for a one-line row.
fn row_weight_text(m: &Model, e: &Entry) -> String {
    let w = m
        .word(Msg::MemoryWeightShort)
        .replace("{w}", &format!("{}", e.weight.round()));
    let stat = if e.kind == Kind::Attempt && e.resolved_by.is_none() {
        m.word(Msg::MemoryOpenShort).to_owned()
    } else if e.recalls > 0 {
        m.word(Msg::MemoryRecalledShort)
            .replace("{n}", &e.recalls.to_string())
    } else if e.confirmations > 0 {
        usage(m.locale, e)
    } else {
        m.word(Msg::MemoryNeverUsedShort).to_owned()
    };
    format!("{w} · {stat}")
}

fn replacement_link(
    model: Signal<Model>,
    m: &Model,
    e: &Entry,
    in_list: bool,
) -> Option<AnyElement> {
    let id = e.replaced_by.as_ref()?;
    let Some(target) = m.memory.list.iter().flatten().find(|note| note.id == *id) else {
        return Some(caption(
            model,
            m.word(Msg::MemoryReplacementMissing).to_owned(),
        ));
    };
    let id = target.id.clone();
    let template = m.word(Msg::MemoryReplacedBy);
    let spoken = template.replace("{title}", &target.title);
    let title =
        precept_ui_core::presentation::preview_line(&target.title, if in_list { 30 } else { 50 });
    Some(
        button(model, template.replace("{title}", &title))
            .test_id(if in_list {
                "memory.history.open-replacement"
            } else {
                "memory.open-replacement"
            })
            .spoken(move || spoken.clone().into())
            .size(ButtonSize::Small)
            .variant(ButtonVariant::Ghost)
            .on_press(move || model.update(|m| m.memory.open = Some(id.clone())))
            .into_element(),
    )
}

/// One line of the virtualized memory list.
enum Item {
    Heading {
        title: String,
        count: usize,
        trailing: Option<String>,
    },
    Note(Box<Entry>),
}

/// One-line note row (body only in the detail sheet). Disputed notes carry
/// their amber tint, dispute summary and inline Keep / Forget actions.
fn row(model: Signal<Model>, e: &Entry, show_checks: bool) -> AnyElement {
    let m = model.get_untracked();
    let id = e.id.clone();
    let check_id = e.id.clone();
    let toggle_id = e.id.clone();
    let keep_id = e.id.clone();
    let forget_id = e.id.clone();
    let select_label = m.word(Msg::MemorySelectNamed).replace("{title}", &e.title);
    let disputed = e.disputed.is_some();
    let caution_tint = disputed || e.kind == Kind::Caution;
    let updated = relative_ms(m.locale, e.updated_ms);
    let weight_meta = row_weight_text(&m, e);

    let main_line = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x_2p5()
        .gap_y_1()
        .w_full()
        .min_w_0()
        .child(
            view()
                .flex_shrink_0()
                .text_color(move || {
                    let p = palette(model);
                    if caution_tint { p.warning } else { p.muted }
                })
                .child(ui::icon::glyph(kind_icon(e.kind), 14.0)),
        )
        .child(
            text(e.title.clone())
                .flex_1()
                .min_w(px(160.0))
                .font_weight(FontWeight::MEDIUM),
        )
        .child(row_badges(model, &m, e))
        .child(
            text(weight_meta)
                .flex_shrink_0()
                .font_family(ui::fonts::UI_MONO)
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .child(time_label(model, updated));

    let dispute_line = e.disputed.as_ref().map(|dispute| {
        let when = relative_ms(m.locale, dispute.at_ms);
        let text_line = m
            .word(Msg::MemoryDisputeDetail)
            .replace("{time}", &when.relative)
            .replace("{by}", &author(m.locale, dispute.by.as_deref()))
            .replace("{reason}", &dispute.reason);
        view()
            .pl_5()
            .child(time_text(model, text_line, when.absolute))
    });

    let pressable = view()
        .flex_1()
        .min_w_0()
        .role(AccessibilityRole::Button)
        .label(m.word(Msg::MemoryOpenNamed).replace("{title}", &e.title))
        .on_press(move || model.update(|m| m.memory.open = Some(id.clone())))
        .gap_1()
        .focus(move |s| {
            s.ring(px(2.0))
                .ring_color(palette(model).primary.opacity(0.55))
        })
        .child(main_line)
        .children(dispute_line);

    let dispute_actions = disputed.then(|| {
        view()
            .flex_row()
            .items_center()
            .gap_1p5()
            .flex_shrink_0()
            .child(
                button(model, "")
                    .test_id("memory.row.keep")
                    .label_fn(word(model, Msg::MemoryKeep))
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Default)
                    .disabled(move || model.get().memory.busy)
                    .on_press(move || restore(model, keep_id.clone(), None)),
            )
            .child(
                button(model, "")
                    .test_id("memory.row.forget")
                    .label_fn(word(model, Msg::MemoryForget))
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Ghost)
                    .disabled(move || model.get().memory.busy)
                    .on_press(move || model.update(|m| m.memory.delete = Some(forget_id.clone()))),
            )
    });

    view()
        .w_full()
        .flex_row()
        .items_center()
        .gap_2p5()
        .px_4()
        .py_2p5()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .bg(move || {
            if disputed {
                ui::tokens::mix(
                    ui::tokens::canvas_panel(model),
                    palette(model).warning,
                    0.06,
                )
            } else {
                ui::tokens::canvas_panel(model)
            }
        })
        .hover(move |s| {
            s.bg(ui::tokens::mix(
                ui::tokens::canvas_panel(model),
                palette(model).text,
                0.04,
            ))
        })
        .children(show_checks.then(|| {
            ui::checkbox(
                model,
                move || select_label.clone().into(),
                move || model.get().memory.selected.contains(&check_id),
                move || model.get().memory.busy,
                move |on| {
                    let id = toggle_id.clone();
                    model.update(|m| {
                        if on {
                            m.memory.selected.insert(id);
                        } else {
                            m.memory.selected.remove(&id);
                        }
                    });
                },
            )
        }))
        .child(pressable)
        .children(dispute_actions)
        .children(replacement_link(model, &m, e, true))
        .into_element()
}

/// Pinned action footer for the open memory note sheet.
fn detail_footer(model: Signal<Model>) -> impl IntoElement {
    let shown = computed(move || {
        let m = model.get();
        (m.memory.opened().cloned(), m.locale)
    });
    dynamic(move || {
        let _ = shown.get();
        let m = model.get_untracked();
        let Some(e) = m.memory.opened().cloned() else {
            return crate::ui::nothing();
        };
        let edit = e.clone();
        let delete_id = e.id.clone();
        let keep_id = e.id.clone();
        let propose = e.clone();
        let disputed = e.disputed.is_some();

        view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        button(model, "")
                            .test_id("memory.edit")
                            .label_fn(word(model, Msg::MemoryEdit))
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Default)
                            .disabled(move || model.get().memory.busy)
                            .on_press(move || {
                                let e = edit.clone();
                                model.update(|m| {
                                    m.memory.title = e.title.clone();
                                    m.memory.body = e.body.clone();
                                    m.memory.error = None;
                                    m.memory.edit = Some(e.id.clone());
                                })
                            }),
                    )
                    .child(
                        button(model, "")
                            .test_id("memory.propose")
                            .label_fn(word(model, Msg::MemoryPropose))
                            .size(ButtonSize::Small)
                            .variant(ButtonVariant::Ghost)
                            .disabled(move || model.get().memory.busy)
                            .on_press(move || propose_rule(model, &propose)),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .children(disputed.then(|| {
                        button(model, "")
                            .test_id("memory.keep-disputed")
                            .label_fn(word(model, Msg::MemoryKeep))
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Small)
                            .disabled(move || model.get().memory.busy)
                            .on_press(move || restore(model, keep_id.clone(), None))
                    }))
                    .child(
                        button(model, "")
                            .test_id(if disputed {
                                "memory.forget-disputed"
                            } else {
                                "memory.delete"
                            })
                            .label_fn(word(
                                model,
                                if disputed {
                                    Msg::MemoryForget
                                } else {
                                    Msg::MemoryDelete
                                },
                            ))
                            .variant(ButtonVariant::Danger)
                            .size(ButtonSize::Small)
                            .disabled(move || model.get().memory.busy)
                            .on_press(move || {
                                model.update(|m| m.memory.delete = Some(delete_id.clone()))
                            }),
                    ),
            )
            .into_element()
    })
}

/// The open note's detail, in a sheet: body, weight explanation, stamps,
/// dispute/replacement links, pin toggle, history diffs, and pinned actions.
fn detail(model: Signal<Model>) -> impl IntoElement {
    ui::sheet(model)
        .width(480.0)
        .title_fn(move || {
            model
                .get()
                .memory
                .opened()
                .map(|e| e.title.clone())
                .unwrap_or_default()
                .into()
        })
        .subtitle_fn(move || {
            let m = model.get();
            m.memory
                .opened()
                .map(|e| {
                    let when = relative_ms(m.locale, e.updated_ms);
                    format!(
                        "{} · {} · {}",
                        m.word(e.kind.heading()),
                        author(m.locale, e.by.as_deref()),
                        when.relative
                    )
                })
                .unwrap_or_default()
                .into()
        })
        .close_fn(move || model.get().word(Msg::CloseDetail).into())
        .open(move || {
            let m = model.get();
            m.memory_page && m.memory.opened().is_some()
        })
        .on_close(move || model.update(|m| m.memory.open = None))
        .body(move || {
            // Rebuilt when the open note or the language changes only.
            let shown = computed(move || {
                let m = model.get();
                (m.memory.opened().cloned(), m.locale)
            });
            dynamic(move || {
                let _ = shown.get();
                let m = model.get_untracked();
                let Some(e) = m.memory.opened().cloned() else {
                    return crate::ui::nothing();
                };
                let pin_id = e.id.clone();
                let updated = relative_ms(m.locale, e.updated_ms);
                let byline_text = format!(
                    "{} · {}",
                    m.word(Msg::MemoryByline)
                        .replace("{by}", &author(m.locale, e.by.as_deref()))
                        .replace("{time}", &updated.relative),
                    usage(m.locale, &e)
                );

                let mut body = view()
                    .gap_4()
                    .child(
                        view()
                            .gap_1p5()
                            .child(badges(model, &m, &e))
                            .child(time_text(model, byline_text, updated.absolute))
                            .children(e.disputed.as_ref().map(|dispute| {
                                let when = relative_ms(m.locale, dispute.at_ms);
                                let line = m
                                    .word(Msg::MemoryDisputeDetail)
                                    .replace("{time}", &when.relative)
                                    .replace("{by}", &author(m.locale, dispute.by.as_deref()))
                                    .replace("{reason}", &dispute.reason);
                                view()
                                    .p_2p5()
                                    .rounded(px(scale::radius::CONTROL))
                                    .bg(move || palette(model).warning.opacity(0.08))
                                    .border_1()
                                    .border_color(move || palette(model).warning.opacity(0.30))
                                    .child(time_text(model, line, when.absolute))
                            }))
                            .child(caption(model, why(m.locale, &e)))
                            .children(stamps(&m, &e).map(|line| caption(model, line))),
                    )
                    .children(
                        replacement_link(model, &m, &e, false)
                            .map(|link| view().flex_row().child(link)),
                    )
                    // The lesson that resolved this attempt, or the attempts
                    // this lesson resolved; each opens in this sheet.
                    .children(
                        m.memory
                            .list
                            .as_deref()
                            .map(|list| links(list, &e))
                            .unwrap_or_default()
                            .into_iter()
                            .map(|(other, msg)| {
                                let id = other.id.clone();
                                let line = m.word(msg).replace("{title}", &other.title);
                                view()
                                    .flex_row()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .child(text(line.clone()).text_size(px(scale::text::BODY)))
                                    .child(
                                        button(model, "")
                                            .label_fn(word(model, Msg::MemoryOpenLinked))
                                            .spoken(move || line.clone().into())
                                            .size(ButtonSize::Small)
                                            .variant(ButtonVariant::Ghost)
                                            .on_press(move || {
                                                model.update(|m| m.memory.open = Some(id.clone()))
                                            }),
                                    )
                                    .into_element()
                            })
                            .collect::<Vec<_>>(),
                    )
                    .child(ui::markdown_view(model, e.body.clone()))
                    .child(
                        view()
                            .pt_2()
                            .border_t_1()
                            .border_color(move || palette(model).hairline)
                            .flex_row()
                            .items_center()
                            .gap_3()
                            .child(
                                text(word(model, Msg::MemoryPin))
                                    .flex_1()
                                    .text_size(px(scale::text::BODY)),
                            )
                            .child(ui::switch(
                                model,
                                word(model, Msg::MemoryPin),
                                move || model.get().memory.opened().is_some_and(|e| e.pinned),
                                move || model.get().memory.busy,
                                move |on| set_pin(model, pin_id.clone(), on),
                            )),
                    );

                if !e.history.is_empty() {
                    let mut list = view()
                        .pt_2()
                        .border_t_1()
                        .border_color(move || palette(model).hairline)
                        .gap_3()
                        .child(text(m.word(Msg::MemoryHistory)).font_weight(FontWeight::SEMIBOLD));
                    for (i, h) in e.history.iter().enumerate() {
                        let id = e.id.clone();
                        let spoken = m
                            .word(Msg::MemoryRestoreNamed)
                            .replace("{n}", &(i + 1).to_string());
                        let when = relative_ms(m.locale, h.until_ms);
                        let earlier = match &h.written_on {
                            Some(stamp) => format!(
                                "{} · {}",
                                m.word(Msg::MemoryEarlier)
                                    .replace("{by}", &author(m.locale, h.by.as_deref()))
                                    .replace("{time}", &when.relative),
                                precept_ui_core::presentation::stamp_words(stamp)
                            ),
                            None => m
                                .word(Msg::MemoryEarlier)
                                .replace("{by}", &author(m.locale, h.by.as_deref()))
                                .replace("{time}", &when.relative),
                        };
                        list = list.child(
                            view()
                                .gap_1()
                                .child(time_text(model, earlier, when.absolute))
                                .child(ui::text_diff(model, h.body.clone(), e.body.clone()))
                                .child(
                                    view().flex_row().child(
                                        button(model, "")
                                            .label_fn(word(model, Msg::MemoryRestore))
                                            .spoken(move || spoken.clone().into())
                                            .size(ButtonSize::Small)
                                            .variant(ButtonVariant::Ghost)
                                            .icon(ui::icons::UNDO)
                                            .disabled(move || model.get().memory.busy)
                                            .on_press(move || restore(model, id.clone(), Some(i))),
                                    ),
                                ),
                        );
                    }
                    body = body.child(list);
                }
                body.into_element()
            })
            .into_element()
        })
        .footer(move || detail_footer(model).into_element())
}

/// The edit: title and text.
fn edit_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::dialog(model, "")
        .icon(icons::MEMORY, ui::DialogTone::Accent)
        .title_fn(word(model, Msg::MemoryEditTitle))
        .description_fn(word(model, Msg::MemoryEditBody))
        .content_fn(move || {
            view()
                .w_full()
                .gap_3()
                .child(ui::field(
                    model,
                    word(model, Msg::MemoryTitleField),
                    ui::input(model, "")
                        .label_fn(word(model, Msg::MemoryTitleField))
                        .value(move || model.get().memory.title.clone())
                        .on_change(move |v: &str| {
                            model.update(|m| m.memory.title = v.chars().take(120).collect())
                        }),
                ))
                .child(ui::field(
                    model,
                    word(model, Msg::MemoryBodyField),
                    ui::input(model, "")
                        .label_fn(word(model, Msg::MemoryBodyField))
                        .multiline(8)
                        .value(move || model.get().memory.body.clone())
                        .on_change(move |v: &str| {
                            model.update(|m| m.memory.body = v.chars().take(2000).collect())
                        }),
                ))
                .child(
                    text(move || {
                        let m = model.get();
                        m.memory
                            .error
                            .as_deref()
                            .map(|e| m.failure_words(e))
                            .unwrap_or_default()
                    })
                    .text_size(px(scale::text::CAPTION))
                    .text_color(move || palette(model).error),
                )
                .into_element()
        })
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(word(model, Msg::MemorySave))
        .confirm_disabled(move || {
            let m = model.get();
            m.memory.busy || m.memory.title.trim().is_empty() || m.memory.body.trim().is_empty()
        })
        .open(move || model.get().memory.edit.is_some())
        .on_cancel(move || {
            model.update(|m| {
                m.memory.edit = None;
                m.memory.error = None;
            })
        })
        .on_confirm(move || save_edit(model))
}

fn delete_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::alert_dialog(model, "")
        .icon(icons::TRASH, ui::DialogTone::Danger)
        .title_fn(word(model, Msg::MemoryDeleteTitle))
        .description_fn(word(model, Msg::MemoryDeleteBody))
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(word(model, Msg::MemoryDeleteConfirm))
        .confirm_disabled(move || model.get().memory.busy)
        .open(move || model.get().memory.delete.is_some())
        .on_cancel(move || model.update(|m| m.memory.delete = None))
        .on_confirm(move || delete(model))
}

fn clear_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::alert_dialog(model, "")
        .icon(icons::TRASH, ui::DialogTone::Danger)
        .title_fn(word(model, Msg::MemoryClearTitle))
        .description_fn(word(model, Msg::MemoryClearBody))
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(word(model, Msg::MemoryClearConfirm))
        .confirm_disabled(move || model.get().memory.busy)
        .open(move || model.get().memory.clear)
        .on_cancel(move || model.update(|m| m.memory.clear = false))
        .on_confirm(move || clear(model))
}

fn delete_batch_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::alert_dialog(model, "")
        .icon(icons::TRASH, ui::DialogTone::Danger)
        .title_fn(word(model, Msg::MemoryDeleteBatchTitle))
        .description_fn(move || {
            let m = model.get();
            m.word(Msg::MemoryDeleteBatchBody)
                .replace("{n}", &m.memory.selected.len().to_string())
                .into()
        })
        .content_fn(move || {
            let m = model.get();
            let list = m.memory.list.as_deref().unwrap_or(&[]);
            let titles: Vec<String> = list
                .iter()
                .filter(|e| m.memory.selected.contains(&e.id))
                .take(5)
                .map(|e| format!("• {}", e.title))
                .collect();
            titles
                .into_iter()
                .fold(view().w_full().gap_1(), |col, line| {
                    col.child(
                        text(line)
                            .text_size(px(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    )
                })
                .into_element()
        })
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(move || {
            let m = model.get();
            m.word(Msg::MemoryDeleteBatchConfirm)
                .replace("{n}", &m.memory.selected.len().to_string())
                .into()
        })
        .confirm_disabled(move || {
            let m = model.get();
            m.memory.busy || m.memory.selected.is_empty()
        })
        .open(move || model.get().memory.delete_batch_open)
        .on_cancel(move || model.update(|m| m.memory.delete_batch_open = false))
        .on_confirm(move || delete_batch(model))
}

fn kind_segmented_control(model: Signal<Model>) -> impl IntoElement {
    let tab = |id: &'static str, msg: Msg, target: Option<Kind>| {
        (
            id,
            word(model, msg),
            move || model.get().memory.kind_filter == target,
            move || model.update(|m| m.memory.kind_filter = target),
        )
    };
    let (id0, l0, s0, p0) = tab("memory.kind.all", Msg::MemoryKindAll, None);
    let (id1, l1, s1, p1) = tab(
        "memory.kind.environment",
        Msg::MemoryKindEnvironment,
        Some(Kind::Environment),
    );
    let (id2, l2, s2, p2) = tab(
        "memory.kind.caution",
        Msg::MemoryKindCaution,
        Some(Kind::Caution),
    );
    let (id3, l3, s3, p3) = tab(
        "memory.kind.lesson",
        Msg::MemoryKindLesson,
        Some(Kind::Lesson),
    );
    let (id4, l4, s4, p4) = tab(
        "memory.kind.attempt",
        Msg::MemoryKindAttempt,
        Some(Kind::Attempt),
    );
    tabs(model)
        .add_fn_id(id0, l0, s0, p0)
        .add_fn_id(id1, l1, s1, p1)
        .add_fn_id(id2, l2, s2, p2)
        .add_fn_id(id3, l3, s3, p3)
        .add_fn_id(id4, l4, s4, p4)
}

fn filter_controls(model: Signal<Model>, list: &[Entry]) -> impl IntoElement {
    let counts = [
        (
            StateFilter::Current,
            Msg::MemoryFilterCurrent,
            "memory.state.all",
        ),
        (
            StateFilter::Disputed,
            Msg::MemoryDisputed,
            "memory.state.disputed",
        ),
        (
            StateFilter::Fading,
            Msg::MemoryFilterFading,
            "memory.state.fading",
        ),
        (
            StateFilter::History,
            Msg::MemoryFilterHistory,
            "memory.state.resolved",
        ),
        (
            StateFilter::Unstable,
            Msg::MemoryFilterUnstable,
            "memory.state.unstable",
        ),
        (
            StateFilter::Pinned,
            Msg::MemoryFilterPinned,
            "memory.state.pinned",
        ),
    ];
    let prunable_count = prunable_ids(list).len();
    let state_chips = counts.into_iter().fold(
        view().flex_row().flex_wrap().items_center().gap_1p5(),
        |row, (state, msg, id)| {
            let count = list.iter().filter(|e| matches_filter(e, "", state)).count();
            row.child(
                chip(model, "")
                    .variant(ChipVariant::Filter)
                    .test_id(id)
                    .label_fn(move || {
                        let m = model.get();
                        if state == StateFilter::Current {
                            m.word(msg).into()
                        } else {
                            format!("{} ({count})", m.word(msg)).into()
                        }
                    })
                    .selected(move || model.get().memory.state_filter == state)
                    .on_press(move || model.update(|m| m.memory.state_filter = state)),
            )
        },
    );

    let top_row = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(kind_segmented_control(model))
        .child(
            view().w(px(220.0)).min_w(px(160.0)).child(
                ui::input(model, "")
                    .test_id("memory.filter")
                    .label_fn(word(model, Msg::Filter))
                    .placeholder_fn(word(model, Msg::MemoryFilterPlaceholder))
                    .value(move || model.get().memory.filter)
                    .on_change(move |v: &str| {
                        model.update(|m| m.memory.filter = v.chars().take(120).collect());
                    }),
            ),
        );

    let actions = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_1p5()
        .child(
            button(model, "")
                .test_id("memory.select-mode")
                .label_fn(move || {
                    let m = model.get();
                    let active = m.memory.select_mode || !m.memory.selected.is_empty();
                    m.word(if active {
                        Msg::MemorySelectDone
                    } else {
                        Msg::MemorySelectMode
                    })
                    .into()
                })
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Small)
                .on_press(move || {
                    model.update(|m| {
                        if m.memory.select_mode || !m.memory.selected.is_empty() {
                            m.memory.select_mode = false;
                            m.memory.selected.clear();
                        } else {
                            m.memory.select_mode = true;
                        }
                    });
                }),
        )
        .child(
            button(model, "")
                .test_id("memory.select-prunable")
                .label_fn(word(model, Msg::MemorySelectPrunable))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Small)
                .disabled(move || prunable_count == 0 || model.get().memory.busy)
                .on_press(move || {
                    model.update(|m| {
                        m.memory.select_mode = true;
                        if let Some(list) = m.memory.list.as_deref() {
                            for id in prunable_ids(list) {
                                m.memory.selected.insert(id);
                            }
                        }
                    });
                }),
        )
        .child(
            button(model, "")
                .test_id("memory.refresh")
                .label_fn(word(model, Msg::RefreshList))
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Ghost)
                .icon(ui::icons::RESET)
                .loading(move || model.get().memory.busy)
                .on_press(move || {
                    if let Some(p) = model.get().selected_project.clone() {
                        load(model, p);
                    }
                }),
        )
        .child(
            button(model, "")
                .test_id("memory.clear")
                .label_fn(word(model, Msg::MemoryClear))
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Ghost)
                .icon(ui::icons::TRASH)
                .disabled(move || {
                    let m = model.get();
                    m.memory.busy || m.memory.list.as_ref().is_none_or(Vec::is_empty)
                })
                .on_press(move || model.update(|m| m.memory.clear = true)),
        );

    let second_row = view()
        .w_full()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(state_chips)
        .child(actions);

    view().gap_2p5().child(top_row).child(second_row)
}

fn batch_toolbar(model: Signal<Model>) -> impl IntoElement {
    when(
        move || !model.get().memory.selected.is_empty(),
        move || {
            surface(model)
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            text(move || {
                                let m = model.get();
                                m.word(Msg::MemorySelectedCount)
                                    .replace("{n}", &m.memory.selected.len().to_string())
                            })
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(scale::text::BODY)),
                        )
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(
                                    button(model, "")
                                        .test_id("memory.clear-selection")
                                        .label_fn(word(model, Msg::MemoryClearSelection))
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Small)
                                        .on_press(move || {
                                            model.update(|m| {
                                                m.memory.selected.clear();
                                                m.memory.select_mode = false;
                                            })
                                        }),
                                )
                                .child(
                                    button(model, "")
                                        .test_id("memory.delete-selected")
                                        .label_fn(word(model, Msg::MemoryDeleteSelected))
                                        .variant(ButtonVariant::Danger)
                                        .size(ButtonSize::Small)
                                        .disabled(move || model.get().memory.busy)
                                        .on_press(move || {
                                            model.update(|m| m.memory.delete_batch_open = true)
                                        }),
                                ),
                        ),
                )
                .into_element()
        },
    )
}

/// Builds the grouped virtualized item list: Disputed first, Replaced &
/// resolved as their own group, then active notes grouped by kind.
fn build_items(
    m: &Model,
    list: &[Entry],
    filter: &str,
    state_filter: StateFilter,
    kind_filter: Option<Kind>,
) -> Vec<Item> {
    let mut items = Vec::new();
    let matching: Vec<&Entry> = list
        .iter()
        .filter(|e| matches_filters(e, filter, state_filter, kind_filter))
        .collect();
    if matching.is_empty() {
        return items;
    }

    if state_filter == StateFilter::History {
        items.push(Item::Heading {
            title: m.word(Msg::MemoryGroupReplaced).to_owned(),
            count: matching.len(),
            trailing: None,
        });
        items.extend(
            matching
                .into_iter()
                .map(|e| Item::Note(Box::new(e.clone()))),
        );
        return items;
    }

    let disputed: Vec<&Entry> = matching
        .iter()
        .copied()
        .filter(|e| e.disputed.is_some())
        .collect();
    if !disputed.is_empty() {
        items.push(Item::Heading {
            title: m.word(Msg::MemoryGroupDisputed).to_owned(),
            count: disputed.len(),
            trailing: None,
        });
        items.extend(
            disputed
                .into_iter()
                .map(|e| Item::Note(Box::new(e.clone()))),
        );
    }

    if state_filter == StateFilter::Disputed {
        return items;
    }

    let historical: Vec<&Entry> = matching
        .iter()
        .copied()
        .filter(|e| e.disputed.is_none() && e.historical())
        .collect();
    if !historical.is_empty() {
        items.push(Item::Heading {
            title: m.word(Msg::MemoryGroupReplaced).to_owned(),
            count: historical.len(),
            trailing: None,
        });
        items.extend(
            historical
                .into_iter()
                .map(|e| Item::Note(Box::new(e.clone()))),
        );
    }

    for kind in [
        Kind::Caution,
        Kind::Environment,
        Kind::Lesson,
        Kind::Attempt,
    ] {
        let entries: Vec<&Entry> = matching
            .iter()
            .copied()
            .filter(|e| e.disputed.is_none() && !e.historical() && e.kind == kind)
            .collect();
        if entries.is_empty() {
            continue;
        }
        let trailing = (kind == Kind::Attempt).then(|| {
            m.word(Msg::MemoryAttemptsUnresolved)
                .replace("{n}", &entries.len().to_string())
        });
        items.push(Item::Heading {
            title: m.word(kind.heading()).to_owned(),
            count: entries.len(),
            trailing,
        });
        items.extend(entries.into_iter().map(|e| Item::Note(Box::new(e.clone()))));
    }

    items
}

/// The Memory page (mounted by the shell, outside the per-change rebuild).
pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || {
        let m = model.get();
        (
            m.memory.list.clone(),
            m.memory.error.clone(),
            m.memory.filter.clone(),
            m.memory.state_filter,
            m.memory.kind_filter,
            m.memory.select_mode || !m.memory.selected.is_empty(),
            m.selected_project.clone(),
            m.locale,
        )
    });
    view()
        .w_full()
        .gap_3()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .child(batch_toolbar(model))
        .child(dynamic(move || {
            let (list, error, filter, state_filter, kind_filter, show_checks, workspace, _) =
                state.get();
            let m = model.get_untracked();
            if let Some(code) = error
                && m.memory.edit.is_none()
            {
                return text(m.failure_words(&code))
                    .text_size(px(scale::text::CAPTION))
                    .text_color(move || palette(model).error)
                    .into_element();
            }
            let Some(list) = list else {
                return crate::ui::nothing();
            };
            if list.is_empty() {
                return surface(model)
                    .child(
                        ui::empty(model, m.word(Msg::MemoryEmpty))
                            .description(m.word(Msg::MemoryEmptyHelp))
                            .icon(icons::MEMORY),
                    )
                    .into_element();
            }
            let items = build_items(&m, &list, &filter, state_filter, kind_filter);
            let body: AnyElement = if items.is_empty() {
                surface(model)
                    .child(ui::empty(model, m.word(Msg::NoMatching)).icon(icons::MEMORY))
                    .into_element()
            } else {
                let items = std::rc::Rc::new(items);
                let count = items.len();
                ui::list_surface(model)
                    .test_id("memory.list")
                    .child(
                        virtual_list(count, move |at: Position| {
                            let items = items.clone();
                            dynamic(move || match items.get(at.index()) {
                                Some(Item::Heading {
                                    title,
                                    count,
                                    trailing,
                                }) => {
                                    let header = list_group_header(
                                        model,
                                        format!("{title} · {count}"),
                                        trailing.as_ref().map(|note| {
                                            text(note.clone())
                                                .text_size(px(scale::text::CAPTION))
                                                .text_color(move || palette(model).muted)
                                                .into_element()
                                        }),
                                    );
                                    if at.index() > 0 {
                                        view()
                                            .border_t_1()
                                            .border_color(move || palette(model).hairline)
                                            .child(header)
                                            .into_element()
                                    } else {
                                        header
                                    }
                                }
                                Some(Item::Note(e)) => row(model, e, show_checks),
                                None => view().into_element(),
                            })
                        })
                        .viewport(ListViewport::Parent)
                        .estimated_item_size(px(46.0))
                        .separator(|| view().h(px(0.0))),
                    )
                    .into_element()
            };
            let intro = workspace.map(|ws| {
                caption(
                    model,
                    m.word(Msg::MemoryIntroWorkspace)
                        .replace("{workspace}", &ws),
                )
            });
            view()
                .gap_3()
                .child(filter_controls(model, &list))
                .children(intro)
                .child(body)
                .into_element()
        }))
        .child(detail(model))
        // After the sheet, so the dialogs stack above it.
        .child(edit_dialog(model))
        .child(delete_dialog(model))
        .child(clear_dialog(model))
        .child(delete_batch_dialog(model))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};

    #[component]
    fn MemoryCorrections() -> impl IntoElement {
        let mut state = Model::fixture();
        state.memory_page = true;
        state.memory.list = Some(precept_ui_core::memory::parse(serde_json::json!({"entries":[
            {"id":"aaaaaaaaaaaaaaaa","kind":"lesson","title":"Old advice","body":"Earlier advice",
             "updated_ms":1,"weight":40.0,"replaced_by":"bbbbbbbbbbbbbbbb"},
            {"id":"bbbbbbbbbbbbbbbb","kind":"lesson","title":"New advice","body":"Current advice",
             "updated_ms":2,"weight":40.0,"disputed":{"by":"codex","at_ms":3,"reason":"Fixture changed"}}
        ]})).unwrap());
        let model = signal(state);
        nsh_core::element::desktop::window()
            .id("main")
            .content(move || scroll().child(page(model)))
            .into_element()
    }

    #[test]
    fn dispute_controls_and_replacement_link_are_accessible_in_the_memory_sheet() {
        let mut config = EngineConfig::new(Root::of::<MemoryCorrections>());
        config.viewport = Size::new(px(1180.0), px(800.0));
        let mut app = nsh_testing::Headless::start(config).unwrap();
        app.wait_for("Disputed (1)").unwrap();
        assert!(
            !app.screen()
                .matches("role:button[Open memory note Old advice]")
                .unwrap()
        );
        app.press("id:memory.state.disputed").unwrap();
        app.press("Open memory note New advice").unwrap();
        app.wait_for("Disputed").unwrap();
        app.wait_for("text:Disputed by Codex on Jan 1, 1970 · Fixture changed")
            .unwrap();
        assert!(app.screen().enabled("id:memory.keep-disputed").unwrap());
        app.press("id:memory.forget-disputed").unwrap();
        app.wait_for("Delete this note?").unwrap();
        app.press("Cancel").unwrap();
        app.press("Close detail").unwrap();
        app.press("id:memory.state.resolved").unwrap();
        app.press("id:memory.history.open-replacement").unwrap();
        app.wait_for("Current advice").unwrap();
        app.press("Close detail").unwrap();
        app.press("Open memory note Old advice").unwrap();
        app.wait_for("id:memory.open-replacement").unwrap();
        app.press("id:memory.open-replacement").unwrap();
        app.wait_for("Current advice").unwrap();
    }
}
