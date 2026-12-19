//! Memory: the selected project's memory, as agents keep it (environment,
//! cautions, lessons, attempts), heaviest first within each kind, with why
//! each note weighs what it does. The operator pins, edits (a correction
//! kept in history), restores, deletes or clears notes.
use crate::*;
use precept_ui_core::{
    i18n::Msg,
    memory::{Entry, Kind, StateFilter, author, links, matches_filter, prunable_ids, usage, why},
    presentation::relative_ms,
};
use tokens::palette;
use ui::{
    BadgeVariant, ButtonSize, ButtonVariant, badge, button, list_group_header, list_row, scale,
    surface, tabs, time_text,
};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(key)).into()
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
                    let filter = m.memory.state_filter;
                    if matches!(filter, StateFilter::Pinned | StateFilter::Unstable)
                        && !list.iter().any(|e| matches_filter(e, "", filter))
                    {
                        m.memory.state_filter = StateFilter::Current;
                    }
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
        model.with(|m| {
            let dest = shell::current(m);
            let diagnostics = dest == shell::Destination::Diagnostics;
            let active = m.memory_page || diagnostics || dest == shell::Destination::Dashboard;
            (
                active && m.live && m.data.is_some(),
                diagnostics,
                m.epoch,
                m.selected_project.clone(),
            )
        })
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
        .text_size(scale::text::sized(scale::text::CAPTION))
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

/// The release and commit the note was written and last confirmed on, when
/// it was kept after stamps existed.
fn evidence(model: Signal<Model>, m: &Model, e: &Entry) -> AnyElement {
    use precept_ui_core::presentation::stamp_words;
    let eligible =
        e.disputed.is_none() && !e.historical() && (!e.fading || e.kind == Kind::Environment);
    let mut section = view().gap_1p5().test_id("memory.evidence").child(caption(
        model,
        format!(
            "{} · {}",
            e.revision
                .map(|r| format!("r{r}"))
                .unwrap_or_else(|| "—".into()),
            m.word(if eligible {
                Msg::MemoryEligible
            } else {
                Msg::MemoryWithheld
            })
        ),
    ));
    if let Some(w) = &e.written_on {
        section = section.child(caption(
            model,
            m.word(Msg::MemoryStamps)
                .replace("{written}", &stamp_words(w)),
        ));
    }
    if e.confirmations == 0 {
        section = section.child(caption(model, m.word(Msg::MemoryNoConfirmation).to_owned()));
    } else {
        section = section.child(confirmation(model, m, &e.confirmation));
    }
    section.into_element()
}

fn confirmation(
    model: Signal<Model>,
    m: &Model,
    e: &precept_ui_core::memory::Confirmation,
) -> AnyElement {
    use precept_ui_core::presentation::stamp_words;
    let mut section = view().gap_1();
    if let Some(s) = &e.confirmed_on {
        let tree = match s.worktree.as_deref() {
            Some("clean") => m.word(Msg::MemoryClean).to_owned(),
            Some(dirty) if dirty.starts_with("dirty:") => format!(
                "{} · {}",
                m.word(Msg::MemoryDirty),
                dirty[6..]
                    .chars()
                    .filter(char::is_ascii_hexdigit)
                    .take(8)
                    .collect::<String>()
            ),
            _ => m.word(Msg::MemoryUnknownTree).to_owned(),
        };
        let when = e
            .confirmed_ms
            .map(|ms| relative_ms(m.locale, ms).absolute)
            .unwrap_or_default();
        section = section.child(caption(
            model,
            format!(
                "{} · {tree} · {when}",
                m.word(Msg::MemoryReaffirmStamp)
                    .replace("{confirmed}", &stamp_words(s))
            ),
        ));
    }
    if let Some(c) = &e.checked_in {
        section = section.child(caption(
            model,
            format!(
                "{} · {}",
                m.word(if c.linked {
                    Msg::MemoryLinkedTree
                } else {
                    Msg::MemoryMainTree
                }),
                c.branch.as_deref().unwrap_or("—")
            ),
        ));
    }
    if e.checked_in.as_ref().is_none_or(|c| !c.revision_supplied) {
        section = section.child(caption(model, m.word(Msg::MemoryUnbound).to_owned()));
    }
    if let Some(s) = &e.scope {
        let check = match s.check.as_str() {
            "source" => m.word(Msg::MemorySourceCheck),
            "build" => m.word(Msg::MemoryBuildCheck),
            "test" => m.word(Msg::MemoryTestCheck),
            "runtime" => m.word(Msg::MemoryRuntimeCheck),
            _ => "—",
        };
        let labels = [
            Some(check),
            s.toolchain.as_deref(),
            s.dependency.as_deref(),
            s.platform.as_deref(),
            s.mode.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
        section = section.child(caption(
            model,
            format!("{} · {labels}", m.word(Msg::MemoryScope)),
        ));
    }
    if let Some(basis) = &e.basis {
        section = section.child(caption(
            model,
            format!("{} · {basis}", m.word(Msg::MemoryBasis)),
        ));
    }
    section.into_element()
}

fn recent_events(model: Signal<Model>, m: &Model, e: &Entry) -> AnyElement {
    let mut section = view()
        .gap_2()
        .child(text(m.word(Msg::MemoryEvents)).font_weight(FontWeight::SEMIBOLD));
    for event in &e.events {
        let msg = match event.action.as_str() {
            "written" => Msg::MemoryWriteEvent,
            "used" => Msg::MemoryUseEvent,
            "reaffirmed" => Msg::MemoryConfirmEvent,
            "disputed" => Msg::MemoryDisputeEvent,
            "index" => Msg::MemoryIndexEvent,
            "body" => Msg::MemoryBodyEvent,
            "fetch" => Msg::MemoryFetchEvent,
            _ => continue,
        };
        let when = relative_ms(m.locale, event.at_ms);
        let origin = m
            .word(Msg::MemoryOrigin)
            .replace("{task}", event.origin.task_id.as_deref().unwrap_or("—"))
            .replace("{session}", event.origin.session.as_deref().unwrap_or("—"));
        section = section.child(
            view()
                .gap_1()
                .child(time_text(
                    model,
                    format!("r{} · {} · {}", event.revision, m.word(msg), when.relative),
                    when.absolute,
                ))
                .child(caption(model, origin)),
        );
    }
    section.into_element()
}

/// Use on the list; the sheet shows the full usage and weight.
fn row_usage(m: &Model, e: &Entry) -> String {
    if e.recalls > 0 {
        m.word(Msg::MemoryRecalledShort)
            .replace("{n}", &e.recalls.to_string())
    } else {
        const ONE_DAY_MS: u64 = 24 * 60 * 60 * 1000;
        let new = e.confirmations == 0
            && e.history.is_empty()
            && !e.historical()
            && precept_ui_core::presentation::now_ms().saturating_sub(e.updated_ms) < ONE_DAY_MS;
        m.word(if new {
            Msg::MemoryNewShort
        } else {
            Msg::MemoryNeverUsedShort
        })
        .into()
    }
}

/// Ignore sentence punctuation inside a version or path.
fn gist(body: &str) -> String {
    let line = precept_ui_core::presentation::preview_line(body, 2000);
    let mut chars = line.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        if matches!(ch, '。' | '！' | '？')
            || (matches!(ch, '.' | '!' | '?')
                && chars.peek().is_none_or(|(_, c)| c.is_whitespace()))
        {
            return line[..index + ch.len_utf8()].to_owned();
        }
    }
    line
}

fn replacement_link(model: Signal<Model>, m: &Model, e: &Entry) -> Option<AnyElement> {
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
    let title = precept_ui_core::presentation::preview_line(&target.title, 50);
    Some(
        button(model, template.replace("{title}", &title))
            .test_id("memory.open-replacement")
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

/// The note's button and any independent row controls are siblings.
fn row(model: Signal<Model>, m: &Model, e: &Entry, show_checks: bool, divided: bool) -> AnyElement {
    let id = e.id.clone();
    let disputed = e.disputed.is_some();
    let title = e.title.clone();
    let gist = gist(&e.body);
    let author = match e.by.as_deref() {
        Some(by) if by != "operator" => {
            let who = precept_ui_core::presentation::who(by);
            who.agent
                .map_or_else(|| who.display(m.locale), |agent| agent.label.into())
        }
        by => author(m.locale, by),
    };
    let use_label = row_usage(m, e);
    let spoken = m.word(Msg::MemoryOpenNamed).replace("{title}", &title);

    let content = list_row(model)
        .compact()
        .test_id("memory.row.open")
        .details(if gist.is_empty() {
            format!("{author} · {use_label}")
        } else {
            format!("{gist} · {author} · {use_label}")
        })
        .spoken(move || spoken.clone().into())
        .on_press(move || model.update(|m| m.memory.open = Some(id.clone())))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .flex_row()
                .items_center()
                .child(
                    text(title)
                        .min_w_0()
                        .max_w(relative(if gist.is_empty() { 1.0 } else { 0.65 }))
                        .font_weight(FontWeight::MEDIUM)
                        .truncate(),
                )
                .children((!gist.is_empty()).then(|| {
                    text(format!(" — {gist}"))
                        .flex_1()
                        .min_w_0()
                        .text_color(move || palette(model).muted)
                        .truncate()
                })),
        )
        .child(
            text(author)
                .w(px(scale::layout::LIST_ACTOR))
                .flex_shrink_0()
                .text_right()
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .truncate(),
        )
        .child(
            text(use_label)
                .w(px(scale::layout::LIST_METRIC))
                .flex_shrink_0()
                .text_right()
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .truncate(),
        );

    let content = if show_checks || disputed {
        let mut row = list_row(model).compact();
        if show_checks {
            let check_id = e.id.clone();
            let toggle_id = e.id.clone();
            let label = m.word(Msg::MemorySelectNamed).replace("{title}", &e.title);
            row = row.child(ui::checkbox(
                model,
                move || label.clone().into(),
                move || model.with(|m| m.memory.selected.contains(&check_id)),
                move || model.with(|m| m.memory.busy),
                move |on| {
                    model.update(|m| {
                        if on {
                            m.memory.selected.insert(toggle_id.clone());
                        } else {
                            m.memory.selected.remove(&toggle_id);
                        }
                    });
                },
            ));
        }
        row = row.child(content.inline());
        if disputed {
            let keep_id = e.id.clone();
            let forget_id = e.id.clone();
            row = row
                .warning_tint()
                .trailing(badge(model, m.word(Msg::MemoryDisputed)).variant(BadgeVariant::Warning))
                .trailing(
                    button(model, "")
                        .test_id("memory.row.keep")
                        .label_fn(word(model, Msg::MemoryKeep))
                        .size(ButtonSize::Small)
                        .disabled(move || model.with(|m| m.memory.busy))
                        .on_press(move || restore(model, keep_id.clone(), None)),
                )
                .trailing(
                    button(model, "")
                        .test_id("memory.row.forget")
                        .label_fn(word(model, Msg::MemoryForget))
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Ghost)
                        .disabled(move || model.with(|m| m.memory.busy))
                        .on_press(move || {
                            model.update(|m| m.memory.delete = Some(forget_id.clone()))
                        }),
                );
        }
        row.into_element()
    } else {
        content.into_element()
    };

    view()
        .style_when(move || divided, |s| s.border_t_1())
        .border_color(move || palette(model).hairline)
        .child(content)
        .into_element()
}

/// Pinned action footer for the open memory note sheet.
fn detail_footer(model: Signal<Model>) -> impl IntoElement {
    let shown = computed(move || model.with(|m| (m.memory.opened().cloned(), m.locale)));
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
                            .disabled(move || model.with(|m| m.memory.busy))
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
                            .disabled(move || model.with(|m| m.memory.busy))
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
                            .disabled(move || model.with(|m| m.memory.busy))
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
                            .disabled(move || model.with(|m| m.memory.busy))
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
        .close_fn(move || model.with(|m| m.word(Msg::CloseDetail)).into())
        .open(move || {
            let m = model.get();
            m.memory_page && m.memory.opened().is_some()
        })
        .on_close(move || model.update(|m| m.memory.open = None))
        .body(move || {
            // Rebuilt when the open note or the language changes only.
            let shown = computed(move || model.with(|m| (m.memory.opened().cloned(), m.locale)));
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
                                    .rounded(scale::radius::control)
                                    .bg(move || palette(model).warning.opacity(0.08))
                                    .border_1()
                                    .border_color(move || palette(model).warning.opacity(0.30))
                                    .child(caption(model, line))
                            }))
                            .child(caption(model, why(m.locale, &e)))
                            .child(evidence(model, &m, &e)),
                    )
                    .children(
                        replacement_link(model, &m, &e).map(|link| view().flex_row().child(link)),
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
                                    .child(
                                        text(line.clone())
                                            .text_size(scale::text::sized(scale::text::BODY)),
                                    )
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
                                    .text_size(scale::text::sized(scale::text::BODY)),
                            )
                            .child(ui::switch(
                                model,
                                word(model, Msg::MemoryPin),
                                move || model.with(|m| m.memory.opened().is_some_and(|e| e.pinned)),
                                move || model.with(|m| m.memory.busy),
                                move |on| set_pin(model, pin_id.clone(), on),
                            )),
                    );

                if !e.events.is_empty() {
                    body = body.child(recent_events(model, &m, &e));
                }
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
                        let earlier = match h.revision {
                            Some(r) => format!("r{r} · {earlier}"),
                            None => earlier,
                        };
                        list = list.child(
                            view()
                                .gap_1()
                                .child(time_text(model, earlier, when.absolute))
                                .children(
                                    h.title.as_ref().map(|title| caption(model, title.clone())),
                                )
                                .children(
                                    h.confirmation.as_ref().map(|c| confirmation(model, &m, c)),
                                )
                                .child(ui::text_diff(model, h.body.clone(), e.body.clone()))
                                .child(
                                    view().flex_row().child(
                                        button(model, "")
                                            .label_fn(word(model, Msg::MemoryRestore))
                                            .spoken(move || spoken.clone().into())
                                            .size(ButtonSize::Small)
                                            .variant(ButtonVariant::Ghost)
                                            .icon(ui::icons::UNDO)
                                            .disabled(move || model.with(|m| m.memory.busy))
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
                        .value(move || model.with(|m| m.memory.title.clone()))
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
                        .value(move || model.with(|m| m.memory.body.clone()))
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
                    .text_size(scale::text::sized(scale::text::CAPTION))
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
        .open(move || model.with(|m| m.memory.edit.is_some()))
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
        .confirm_disabled(move || model.with(|m| m.memory.busy))
        .open(move || model.with(|m| m.memory.delete.is_some()))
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
        .confirm_disabled(move || model.with(|m| m.memory.busy))
        .open(move || model.with(|m| m.memory.clear))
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
                            .text_size(scale::text::sized(scale::text::CAPTION))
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
        .open(move || model.with(|m| m.memory.delete_batch_open))
        .on_cancel(move || model.update(|m| m.memory.delete_batch_open = false))
        .on_confirm(move || delete_batch(model))
}

const FILTERS: [(StateFilter, Msg, &str); 6] = [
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

fn filter_controls(model: Signal<Model>) -> impl IntoElement {
    // Share the totals between visible labels, accessible names and visibility.
    let totals = computed(move || {
        model.with(|m| {
            let mut totals = [0usize; FILTERS.len()];
            for entry in m.memory.list.iter().flatten() {
                for (count, (state, _, _)) in totals.iter_mut().zip(FILTERS) {
                    *count += usize::from(matches_filter(entry, "", state));
                }
            }
            totals
        })
    });
    let visible = computed(move || {
        let counts = totals.get();
        std::array::from_fn::<_, { FILTERS.len() }, _>(|i| {
            !matches!(FILTERS[i].0, StateFilter::Pinned | StateFilter::Unstable) || counts[i] > 0
        })
    });
    let menu = ui::menu(model, word(model, Msg::MemoryActions))
        .test_id("memory.actions")
        .icon_trigger(icons::ELLIPSIS)
        .command(
            "memory.select-prunable",
            word(model, Msg::MemorySelectPrunable),
            move || {
                model.with(|m| {
                    m.memory.busy
                        || m.memory
                            .list
                            .as_deref()
                            .is_none_or(|list| prunable_ids(list).is_empty())
                })
            },
            false,
            move || {
                model.update(|m| {
                    m.memory.select_mode = true;
                    if let Some(list) = m.memory.list.as_deref() {
                        m.memory.selected.extend(prunable_ids(list));
                    }
                });
            },
        )
        .command(
            "memory.refresh",
            word(model, Msg::RefreshList),
            move || model.with(|m| m.memory.busy || m.selected_project.is_none()),
            false,
            move || {
                if let Some(project) = model.get().selected_project.clone() {
                    load(model, project);
                }
            },
        )
        .command(
            "memory.clear",
            word(model, Msg::MemoryClear),
            move || {
                model.with(|m| m.memory.busy || m.memory.list.as_ref().is_none_or(Vec::is_empty))
            },
            true,
            move || model.update(|m| m.memory.clear = true),
        );
    view()
        .w_full()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .child(dynamic(move || {
            let visible = visible.get();
            let mut tabs = tabs(model)
                .compact()
                .spoken(word(model, Msg::MemoryStateTabs));
            for (i, (state, msg, id)) in FILTERS.into_iter().enumerate() {
                if !visible[i] {
                    continue;
                }
                tabs = tabs.add_fn_id(
                    id,
                    move || {
                        model.with(|m| {
                            let count = totals.get()[i];
                            m.word(Msg::MemoryStateCount)
                                .replace("{state}", m.word(msg))
                                .replace("{n}", &count.to_string())
                                .into()
                        })
                    },
                    move || model.with(|m| m.memory.state_filter == state),
                    move || model.update(|m| m.memory.state_filter = state),
                );
            }
            tabs.into_element()
        }))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_end()
                .gap_2()
                .flex_1()
                .min_w_0()
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .max_w(px(scale::layout::SEARCH))
                        .child(
                            ui::input(model, "")
                                .test_id("memory.filter")
                                .label_fn(word(model, Msg::MemoryFilterPlaceholder))
                                .placeholder_fn(word(model, Msg::MemoryFilterPlaceholder))
                                .value(move || model.with(|m| m.memory.filter.clone()))
                                .on_change(move |v: &str| {
                                    model.update(|m| {
                                        m.memory.filter = v.chars().take(120).collect()
                                    });
                                }),
                        ),
                )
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
                                let active = m.memory.select_mode || !m.memory.selected.is_empty();
                                m.memory.select_mode = !active;
                                m.memory.selected.clear();
                            });
                        }),
                )
                .child(menu),
        )
}

fn batch_toolbar(model: Signal<Model>) -> impl IntoElement {
    when(
        move || !model.with(|m| m.memory.selected.is_empty()),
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
                            .text_size(scale::text::sized(scale::text::BODY)),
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
                                        .disabled(move || model.with(|m| m.memory.busy))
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

/// Notes stay grouped by kind, with disputed notes first within each group.
fn build_items(m: &Model, list: &[Entry], filter: &str, state: StateFilter) -> Vec<Item> {
    let mut items = Vec::new();
    for kind in [
        Kind::Caution,
        Kind::Environment,
        Kind::Lesson,
        Kind::Attempt,
    ] {
        let mut entries: Vec<_> = list
            .iter()
            .filter(|e| e.kind == kind && matches_filter(e, filter, state))
            .collect();
        if entries.is_empty() {
            continue;
        }
        entries.sort_by_key(|e| e.disputed.is_none());
        let trailing = (kind == Kind::Attempt).then(|| {
            let unresolved = entries
                .iter()
                .filter(|e| e.resolved_by.is_none() && !e.historical())
                .count();
            m.word(Msg::MemoryAttemptsUnresolved)
                .replace("{n}", &unresolved.to_string())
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
        model.with(|m| {
            (
                m.memory.list.clone(),
                m.memory.error.clone(),
                m.memory.filter.clone(),
                m.memory.state_filter,
                m.memory.select_mode || !m.memory.selected.is_empty(),
                m.locale,
            )
        })
    });
    view()
        .w_full()
        .gap_3()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .child(filter_controls(model))
        .child(dynamic(move || {
            model.with(|m| {
                m.selected_project
                    .as_deref()
                    .map_or_else(ui::nothing, |project| {
                        caption(
                            model,
                            m.word(Msg::MemoryIntroWorkspace)
                                .replace("{workspace}", &m.display_name(project)),
                        )
                    })
            })
        }))
        .child(batch_toolbar(model))
        .child(dynamic(move || {
            let (list, error, filter, state_filter, show_checks, _) = state.get();
            let m = model.get_untracked();
            if let Some(code) = error
                && m.memory.edit.is_none()
            {
                return text(m.failure_words(&code))
                    .text_size(scale::text::sized(scale::text::CAPTION))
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
            let items = build_items(&m, &list, &filter, state_filter);
            if items.is_empty() {
                surface(model)
                    .child(ui::empty(model, m.word(Msg::NoMatching)).icon(icons::MEMORY))
                    .into_element()
            } else {
                let items = std::rc::Rc::new(items);
                let count = items.len();
                ui::list_surface(model)
                    .test_id("memory.list")
                    .child(
                        nsh_core::element::list(count, move |at: Position| {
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
                                                .text_size(scale::text::sized(scale::text::CAPTION))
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
                                Some(Item::Note(e)) => model.with_untracked(|m| {
                                    row(model, m, e, show_checks, at.index() > 0)
                                }),
                                None => ui::nothing(),
                            })
                        })
                        .viewport(ListViewport::Parent)
                        .estimated_item_size(px(46.0))
                        .separator(|| view().h(px(0.0))),
                    )
                    .into_element()
            }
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
             "updated_ms":2,"weight":44.0,"revision":2,"confirmations":1,"basis":"Generated fixture inspected",
             "checked_in":{"branch":"feature","linked":true,"revision_supplied":true},
             "scope":{"check":"build","platform":"Linux"},
             "events":[{"revision":2,"action":"used","origin":{"task_id":"12345678","session":"aaaaaaaaaaaaaaaa"},"at_ms":3}],
             "disputed":{"by":"codex","at_ms":3,"reason":"Fixture changed"}}
        ]})).unwrap());
        let model = signal(state);
        nsh_core::element::desktop::window()
            .id("main")
            .content(move || scroll().child(page(model)))
            .into_element()
    }

    #[test]
    fn gist_stops_at_the_first_sentence() {
        assert_eq!(
            gist("## NSH 0.8 works. The next sentence stays in the sheet."),
            "NSH 0.8 works."
        );
        assert_eq!(gist("第一句。第二句。"), "第一句。");
        assert_eq!(
            gist("\n- One line without a period\nSecond line"),
            "One line without a period"
        );
    }

    #[test]
    fn dispute_controls_and_replacement_link_are_accessible_in_the_memory_sheet() {
        let mut config = EngineConfig::new(Root::of::<MemoryCorrections>());
        config.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(config).unwrap();
        app.wait_for("Disputed 1").unwrap();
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
        app.wait_for("id:memory.evidence").unwrap();
        app.wait_for("text:Reported basis · Generated fixture inspected")
            .unwrap();
        app.wait_for("text:Linked worktree · feature").unwrap();
        app.wait_for("text:Reported check · Build · Linux").unwrap();
        app.wait_for("text:Task 12345678 · Session aaaaaaaaaaaaaaaa")
            .unwrap();
        assert!(app.screen().enabled("id:memory.keep-disputed").unwrap());
        app.press("id:memory.forget-disputed").unwrap();
        app.wait_for("Delete this note?").unwrap();
        app.press("Cancel").unwrap();
        app.press("Close detail").unwrap();
        app.press("id:memory.state.resolved").unwrap();
        app.press("Open memory note Old advice").unwrap();
        app.wait_for("id:memory.open-replacement").unwrap();
        app.press("id:memory.open-replacement").unwrap();
        app.wait_for("Current advice").unwrap();
    }
}
