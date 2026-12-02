//! Sessions: the selected project's work sessions, as agents recorded them
//! (goal, doing / next / done, summary). Read-only for the operator except
//! Delete; agents write them through MCP where the operator allows it.
use crate::*;
use precept_ui_core::work::Concern;
use precept_ui_core::{
    activity::date_time,
    i18n::Msg,
    work::{WorkItem, WorkItemState, WorkSession},
};
use tokens::palette;
use ui::{BadgeVariant, ButtonSize, ButtonVariant, badge, button, scale, surface};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.get().word(key).into()
}

/// Reads the project's sessions.
pub(crate) fn load(model: Signal<Model>, project: String) {
    model.update(|m| {
        let s = &mut m.sessions;
        if s.project.as_deref() != Some(project.as_str()) {
            s.list = None;
            s.open = None;
            s.delete = None;
            s.handoff = None;
            s.task.clear();
            s.show_closed = false;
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
        "sessions.list",
        serde_json::json!({ "project": project }),
        move |_, m, r| {
            if m.epoch != epoch || m.sessions.project.as_deref() != Some(project_name.as_str()) {
                return;
            }
            m.sessions.busy = false;
            match r.and_then(precept_ui_core::work::parse) {
                Ok(list) => {
                    m.sessions.list = Some(list);
                    m.sessions.loaded_key = Some((epoch, project_name));
                }
                Err(code) => {
                    m.sessions.loaded_key = None;
                    m.sessions.error = Some(code.into());
                }
            }
        },
    );
}

/// Saves the session as the typed Handoff (writes are turned on first when
/// off, as Add does).
fn save_handoff(model: Signal<Model>) {
    let m = model.get();
    let (Some(project), Some(id)) = (m.sessions.project.clone(), m.sessions.handoff.clone()) else {
        return;
    };
    let task = m.sessions.task.trim().to_owned();
    let epoch = m.epoch;
    let expected_project = project.clone();
    let expected_id = id.clone();
    let save = move |model: Signal<Model>| {
        let current = model.get();
        if current.epoch == epoch
            && current.sessions.project.as_deref() == Some(expected_project.as_str())
            && current.sessions.handoff.as_deref() == Some(expected_id.as_str())
        {
            save_handoff_now(model, project, id, task);
        }
    };
    if model.get().project_add.write_enabled == Some(true) {
        save(model);
    } else {
        super::profile::enable_writes(model, save);
    }
}
fn save_handoff_now(model: Signal<Model>, project: String, id: String, task: String) {
    let epoch = model.get().epoch;
    let request_project = project.clone();
    let request_id = id.clone();
    model.update(|m| {
        m.sessions.busy = true;
        m.sessions.error = None;
    });
    super::profile::call(
        model,
        "sessions.handoff",
        serde_json::json!({ "project": project, "id": id, "task_id": task }),
        move |_, m, r| {
            if m.epoch != epoch
                || m.sessions.project.as_deref() != Some(request_project.as_str())
                || m.sessions.handoff.as_deref() != Some(request_id.as_str())
            {
                return;
            }
            m.sessions.busy = false;
            match r {
                Ok(_) => {
                    m.sessions.handoff = None;
                    ui::notify(
                        ui::Tone::Success,
                        m.word(Msg::ToastSessionHandoff).replace("{task}", &task),
                    );
                }
                Err("Conflict") => m.sessions.error = Some(m.word(Msg::SessionHandoffTaken).into()),
                Err(code) => m.sessions.error = Some(code.into()),
            }
        },
    );
}

/// The task id for the Handoff.
fn handoff_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::dialog(model, "")
        .icon(
            icons::section_path(precept_ui_core::Section::Handoff),
            ui::DialogTone::Accent,
        )
        .title_fn(word(model, Msg::SessionHandoffTitle))
        .description_fn(word(model, Msg::SessionHandoffBody))
        .content_fn(move || {
            view()
                .w_full()
                .gap_2()
                .child(ui::field(
                    model,
                    word(model, Msg::SessionHandoffTask),
                    ui::input(model, "")
                        .label_fn(word(model, Msg::SessionHandoffTask))
                        .value(move || model.get().sessions.task.clone())
                        .on_change(move |v: &str| {
                            model.update(|m| m.sessions.task = v.chars().take(120).collect())
                        }),
                ))
                .child(
                    text(move || {
                        let m = model.get();
                        m.sessions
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
        .confirm_fn(word(model, Msg::SessionHandoffSave))
        .confirm_disabled(move || {
            let m = model.get();
            m.sessions.busy || m.sessions.task.trim().is_empty()
        })
        .open(move || model.get().sessions.handoff.is_some())
        .on_cancel(move || {
            model.update(|m| {
                m.sessions.handoff = None;
                m.sessions.busy = false;
                m.sessions.error = None;
            })
        })
        .on_confirm(move || save_handoff(model))
}

fn delete(model: Signal<Model>) {
    let m = model.get();
    let (Some(project), Some(id)) = (m.sessions.project.clone(), m.sessions.delete.clone()) else {
        return;
    };
    let epoch = m.epoch;
    let request_project = project.clone();
    let request_id = id.clone();
    model.update(|m| m.sessions.busy = true);
    super::profile::call(
        model,
        "sessions.delete",
        serde_json::json!({ "project": project, "id": id }),
        move |model, m, r| {
            if m.epoch != epoch
                || m.sessions.project.as_deref() != Some(request_project.as_str())
                || m.sessions.delete.as_deref() != Some(request_id.as_str())
            {
                return;
            }
            m.sessions.busy = false;
            m.sessions.delete = None;
            match r {
                Ok(_) => {
                    m.sessions.open = None;
                    ui::notify(ui::Tone::Success, m.word(Msg::ToastSessionDeleted));
                }
                Err(code) => m.sessions.error = Some(code.into()),
            }
            spawn(async move {
                let current = model.get();
                if current.epoch == epoch
                    && current.sessions.project.as_deref() == Some(request_project.as_str())
                {
                    load(model, project);
                }
            });
        },
    );
}

/// Keeps the page aligned with the sidebar's current project while shown.
pub(crate) fn watch(model: Signal<Model>) {
    let ready = computed(move || {
        let m = model.get();
        (
            m.sessions_page && m.live && m.data.is_some(),
            m.epoch,
            m.selected_project.clone(),
        )
    });
    effect(move || {
        let (shown, epoch, project) = ready.get();
        if !shown {
            untracked(|| model.update(|m| m.sessions.loaded_key = None));
            return;
        }
        if let Some(project) = project {
            untracked(|| {
                if model.get_untracked().sessions.loaded_key.as_ref()
                    != Some(&(epoch, project.clone()))
                {
                    load(model, project.clone());
                }
                super::agents::ensure_activity(model, project);
            });
        }
    });
}

fn status_badge(model: Signal<Model>, s: &WorkSession) -> AnyElement {
    let m = model.get_untracked();
    let (key, variant) = match s.status.as_str() {
        "open" => (Msg::SessionOpen, BadgeVariant::Info),
        "handover" => (Msg::SessionHandover, BadgeVariant::Warning),
        _ => (Msg::SessionClosed, BadgeVariant::Neutral),
    };
    badge(model, m.word(key)).variant(variant).into_element()
}

fn actor(m: &Model, label: Option<&str>) -> String {
    label
        .map(|raw| precept_ui_core::presentation::who(raw).display(m.locale))
        .unwrap_or_else(|| m.word(Msg::SessionUnnamed).to_owned())
}

fn byline(m: &Model, s: &WorkSession) -> String {
    m.word(Msg::SessionUpdated)
        .replace("{agent}", &actor(m, s.agent.as_deref()))
        .replace("{time}", &date_time(s.updated_ms))
}

/// One session: its goal (pressing it opens the detail), who and when, and
/// how much is doing / next / done.
fn row(
    model: Signal<Model>,
    index: usize,
    s: &WorkSession,
    concerns: &[precept_ui_core::work::Concern],
    conversation_pos: Option<(usize, usize)>,
) -> AnyElement {
    let m = model.get_untracked();
    let id = s.id.clone();
    let counts = m
        .word(Msg::SessionCounts)
        .replace(
            "{doing}",
            &s.items
                .iter()
                .filter(|item| item.state == WorkItemState::Doing)
                .count()
                .to_string(),
        )
        .replace(
            "{todo}",
            &s.items
                .iter()
                .filter(|item| item.state == WorkItemState::Todo)
                .count()
                .to_string(),
        )
        .replace(
            "{done}",
            &s.items
                .iter()
                .filter(|item| item.state == WorkItemState::Done)
                .count()
                .to_string(),
        );
    // The whole row opens the session; the goal is plain text that wraps
    // inside the card (a button label does not wrap and overflowed it).
    view()
        .role(AccessibilityRole::Button)
        .label(s.goal.clone())
        .on_press(move || model.update(|m| m.sessions.open = Some(id.clone())))
        .gap_1()
        .px_2()
        .py_2()
        .rounded(px(scale::radius::CONTROL))
        .bg(move || palette(model).panel)
        .hover(move |s| {
            s.bg(ui::tokens::mix(
                palette(model).panel,
                palette(model).text,
                0.06,
            ))
        })
        .focus(move |s| {
            s.ring(px(2.0))
                .ring_color(palette(model).primary.opacity(0.55))
        })
        .style_when(move || index > 0, |s| s.border_t_1())
        .border_color(move || palette(model).hairline)
        .child(
            view()
                .flex_row()
                .items_start()
                .gap_2()
                .child(
                    text(s.goal.clone())
                        .font_weight(FontWeight::SEMIBOLD)
                        .flex_1()
                        .min_w_0(),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_shrink_0()
                        .gap_1()
                        .children(concerns.iter().map(|c| {
                            badge(
                                model,
                                m.word(match c {
                                    Concern::Stale(_) => Msg::SessionStale,
                                    Concern::SameGoal => Msg::SessionSameGoal,
                                }),
                            )
                            .variant(BadgeVariant::Warning)
                            .into_element()
                        }))
                        .child(status_badge(model, s)),
                ),
        )
        .child(
            text(format!("{} · {counts}", byline(&m, s)))
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .children(conversation_pos.map(|(n, total)| {
            text(
                m.word(Msg::SessionConversationOf)
                    .replace("{n}", &n.to_string())
                    .replace("{total}", &total.to_string()),
            )
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).muted)
            .into_element()
        }))
        // What to do about each concern, in a sentence.
        .children(concerns.iter().map(|c| {
            text(match c {
                Concern::Stale(days) => m
                    .word(Msg::SessionStaleHint)
                    .replace("{days}", &days.to_string()),
                Concern::SameGoal => m.word(Msg::SessionSameGoalHint).to_owned(),
            })
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).warning)
            .into_element()
        }))
        .into_element()
}

fn section(model: Signal<Model>, title: Msg, items: &[WorkItem]) -> AnyElement {
    if items.is_empty() {
        return view().into_element();
    }
    let m = model.get_untracked();
    view()
        .gap_1()
        .child(text(m.word(title)).font_weight(FontWeight::SEMIBOLD))
        .children(items.iter().map(|item| {
            let mut line = format!("• {} {}", item.id, item.text);
            if item.kind == precept_ui_core::work::WorkItemKind::Milestone {
                line.push_str(&format!(" [{}]", m.word(Msg::SessionMilestone)));
            }
            if !item.depends_on.is_empty() {
                line.push_str(&format!(
                    " · {}",
                    m.word(Msg::SessionDependsOn)
                        .replace("{ids}", &item.depends_on.join(", "))
                ));
            }
            if let Some(owner) = &item.owner {
                line.push_str(&format!(
                    " · {}",
                    m.word(Msg::SessionOwner).replace("{owner}", owner)
                ));
            }
            if let Some(reason) = &item.blocked_reason {
                line.push_str(&format!(
                    " · {}",
                    m.word(Msg::SessionBlockedReason)
                        .replace("{reason}", reason)
                ));
            }
            if let Some(target) = &item.continues {
                line.push_str(&format!(
                    " · {}",
                    m.word(Msg::SessionContinues)
                        .replace("{target}", &short_ref(target))
                ));
            }
            for c in &item.continued_in {
                line.push_str(&format!(
                    " · {}",
                    m.word(Msg::SessionContinuedIn)
                        .replace("{target}", &short_ref(&format!("{}/{}", c.session, c.item)))
                        .replace("{state}", m.word(item_state_word(c.state)))
                ));
            }
            if let Some(stamp) = &item.changed_on {
                line.push_str(&format!(
                    " · {}",
                    m.word(Msg::SessionChangedOn).replace(
                        "{stamp}",
                        &precept_ui_core::presentation::stamp_words(stamp)
                    )
                ));
            }
            text(line).text_size(px(scale::text::BODY)).into_element()
        }))
        .into_element()
}

/// `<session id>/<id>` with the session id cut to eight characters.
fn short_ref(target: &str) -> String {
    match target.split_once('/') {
        Some((session, id)) => format!("{}/{id}", session.chars().take(8).collect::<String>()),
        None => target.to_owned(),
    }
}

fn item_state_word(state: precept_ui_core::work::WorkItemState) -> Msg {
    use precept_ui_core::work::WorkItemState::*;
    match state {
        Todo => Msg::SessionTodo,
        Doing => Msg::SessionDoing,
        Blocked => Msg::SessionBlocked,
        Deferred => Msg::SessionDeferred,
        Done => Msg::SessionDone,
    }
}

/// The developer's decisions as the agent reported them: what, why, the
/// files it changed, and when.
fn decisions_section(model: Signal<Model>, m: &Model, s: &WorkSession) -> Option<AnyElement> {
    use precept_ui_core::presentation::stamp_words;
    if s.decisions.is_empty() {
        return None;
    }
    let mut out = view()
        .gap_2()
        .child(text(m.word(Msg::SessionDecisions)).font_weight(FontWeight::SEMIBOLD));
    for d in &s.decisions {
        let mut detail = view()
            .gap_0p5()
            .child(text(format!("• {}", d.text)).text_size(px(scale::text::BODY)));
        if let Some(reason) = &d.reason {
            detail = detail.child(caption_line(model, reason.clone()));
        }
        if !d.files.is_empty() {
            detail = detail.child(caption_line(
                model,
                m.word(Msg::DecisionFiles)
                    .replace("{files}", &d.files.join(", ")),
            ));
        }
        let mut meta = vec![m.word(Msg::LevelReported).to_string(), stamp_words(&d.on)];
        if let Some(by) = &d.by {
            meta.push(
                m.word(Msg::ClaimBy)
                    .replace("{by}", &actor(m, Some(by.as_str()))),
            );
        }
        detail = detail.child(caption_line(model, meta.join(" · ")));
        out = out.child(detail);
    }
    Some(out.into_element())
}

/// A claim's status as a badge, in words: a reported PASS never shares the
/// success look of a verified one, so it is neutral-toned. `count` adds how
/// many claims share the status.
pub(crate) fn claim_badge(
    model: Signal<Model>,
    m: &Model,
    status: &str,
    count: Option<u64>,
) -> AnyElement {
    let variant = match status {
        "FAIL" => BadgeVariant::Danger,
        "SKIPPED" | "NOT_RUN" => BadgeVariant::Warning,
        _ => BadgeVariant::Neutral,
    };
    let word = m.claim_word(status);
    badge(
        model,
        match count {
            Some(n) => format!("{word} {n}"),
            None => word,
        },
    )
    .variant(variant)
    .into_element()
}

fn caption_line(model: Signal<Model>, line: String) -> AnyElement {
    text(line)
        .text_size(px(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
        .into_element()
}

/// The session's achieved levels, each under its own heading: what agents
/// reported (with currency), what Precept verified, enforced and observed at
/// close, and who took the session over.
fn levels_section(model: Signal<Model>, m: &Model, s: &WorkSession) -> Option<AnyElement> {
    use precept_ui_core::presentation::stamp_words;
    if s.claims.is_empty() && s.attached.is_none() && s.takeovers.is_empty() {
        return None;
    }
    let heading = |key: Msg| {
        text(m.word(key))
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(scale::text::BODY))
            .into_element()
    };
    let mut out = view()
        .gap_2()
        .child(text(m.word(Msg::LevelsTitle)).font_weight(FontWeight::SEMIBOLD))
        .child(caption_line(model, m.word(Msg::LevelsHelp).into()));
    if !s.claims.is_empty() {
        out = out.child(heading(Msg::LevelReported));
        for c in &s.claims {
            let currency = m.word(match c.currency.as_deref() {
                Some("current") => Msg::CurrencyCurrent,
                Some("moved") => Msg::CurrencyMoved,
                Some("worktree_changed") => Msg::CurrencyWorktree,
                _ => Msg::CurrencyUnknown,
            });
            let mut meta = Vec::new();
            if let Some(commit) = &c.ran_on {
                meta.push(
                    m.word(Msg::ClaimRanOn)
                        .replace("{commit}", &commit.chars().take(7).collect::<String>()),
                );
            }
            meta.push(stamp_words(&c.on));
            if let Some(w) = &c.on.worktree {
                meta.push(if w == "clean" {
                    "clean".into()
                } else {
                    "dirty".into()
                });
            }
            meta.push(currency.into());
            if let Some(by) = &c.by {
                meta.push(
                    m.word(Msg::ClaimBy)
                        .replace("{by}", &actor(m, Some(by.as_str()))),
                );
            }
            let mut detail = view().gap_0p5().flex_1().min_w_0().child(
                text(match &c.scope {
                    Some(scope) => format!("{} · {scope}", c.check),
                    None => c.check.clone(),
                })
                .text_size(px(scale::text::BODY)),
            );
            if let Some(reason) = &c.reason {
                detail = detail.child(caption_line(model, reason.clone()));
            }
            detail = detail.child(caption_line(model, meta.join(" · ")));
            out = out.child(
                view()
                    .flex_row()
                    .items_start()
                    .gap_2()
                    .child(claim_badge(model, m, &c.status, None))
                    .child(detail),
            );
        }
    }
    if let Some(a) = &s.attached {
        if !a.unread.is_empty() {
            out = out.child(
                text(
                    m.word(Msg::LevelUnread)
                        .replace("{reads}", &a.unread.join(", ")),
                )
                .text_size(px(scale::text::CAPTION))
                .text_color(move || palette(model).warning),
            );
        }
        if !a.verified.is_empty() {
            let passing = a.verified.iter().filter(|r| r.status == "verified").count();
            out = out.child(heading(Msg::LevelVerified)).child(caption_line(
                model,
                m.word(Msg::LevelVerifiedLine)
                    .replace("{passing}", &passing.to_string())
                    .replace("{rules}", &a.verified.len().to_string())
                    .replace("{stamp}", &stamp_words(&a.on)),
            ));
            for r in a.verified.iter().filter(|r| r.status != "verified") {
                out = out.child(caption_line(
                    model,
                    format!("{} · {} ({}/{})", r.rule, r.status, r.passed, r.total),
                ));
            }
        }
        if !a.enforced.is_empty() {
            let line = a
                .enforced
                .iter()
                .map(|(rule, n)| format!("{rule} ×{n}"))
                .collect::<Vec<_>>()
                .join(" · ");
            out = out
                .child(heading(Msg::LevelEnforced))
                .child(caption_line(model, line));
        }
        if !a.observed.is_empty() {
            let line = a
                .observed
                .iter()
                .map(|(kind, n)| format!("{kind} {n}"))
                .collect::<Vec<_>>()
                .join(" · ");
            out = out
                .child(heading(Msg::LevelObserved))
                .child(caption_line(model, line));
        }
    }
    if !s.takeovers.is_empty() {
        out = out.child(heading(Msg::SessionTakeovers));
        for t in &s.takeovers {
            let from = if t.from == "handover" {
                m.word(Msg::SessionHandover)
            } else {
                m.word(Msg::SessionOpen)
            };
            out = out.child(caption_line(
                model,
                m.word(Msg::TakeoverLine)
                    .replace("{by}", &actor(m, t.by.as_deref()))
                    .replace("{from}", from)
                    .replace("{time}", &date_time(t.at_ms))
                    .replace("{stamp}", &stamp_words(&t.on)),
            ));
        }
    }
    Some(out.into_element())
}

fn summary_section(model: Signal<Model>, summary: &str) -> AnyElement {
    let m = model.get_untracked();
    view()
        .gap_1()
        .child(text(m.word(Msg::SessionSummary)).font_weight(FontWeight::SEMIBOLD))
        .child(text(format!("• {summary}")).text_size(px(scale::text::BODY)))
        .into_element()
}

/// Other sessions in the same non-empty conversation, newest first; pressing
/// one opens it in this sheet.
fn same_conversation_section(
    model: Signal<Model>,
    m: &Model,
    s: &WorkSession,
) -> Option<AnyElement> {
    let list = m.sessions.list.as_deref()?;
    let others = precept_ui_core::work::same_conversation(list, s);
    if others.is_empty() {
        return None;
    }
    let mut out = view()
        .gap_2()
        .child(text(m.word(Msg::SessionSameConversation)).font_weight(FontWeight::SEMIBOLD));
    for other in others {
        let id = other.id.clone();
        let status = m.word(match other.status.as_str() {
            "open" => Msg::SessionOpen,
            "handover" => Msg::SessionHandover,
            _ => Msg::SessionClosed,
        });
        let started = m
            .word(Msg::SessionStarted)
            .replace("{time}", &date_time(other.started_ms));
        let accessible = format!("{} · {status} · {started}", other.goal);
        out = out.child(
            view()
                .role(AccessibilityRole::Button)
                .label(accessible)
                .on_press(move || model.update(|m| m.sessions.open = Some(id.clone())))
                .gap_0p5()
                .px_2()
                .py_1p5()
                .rounded(px(scale::radius::CONTROL))
                .border_1()
                .border_color(move || palette(model).hairline)
                .bg(move || palette(model).panel)
                .hover(move |s| {
                    s.bg(ui::tokens::mix(
                        palette(model).panel,
                        palette(model).text,
                        0.06,
                    ))
                })
                .focus(move |s| {
                    s.ring(px(2.0))
                        .ring_color(palette(model).primary.opacity(0.55))
                })
                .child(
                    view()
                        .flex_row()
                        .items_start()
                        .gap_2()
                        .child(
                            text(other.goal.clone())
                                .font_weight(FontWeight::MEDIUM)
                                .text_size(px(scale::text::BODY))
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(status_badge(model, other)),
                )
                .child(caption_line(model, started)),
        );
    }
    Some(out.into_element())
}

/// The open session's detail, in a sheet.
fn detail(model: Signal<Model>) -> impl IntoElement {
    ui::sheet(model)
        .title_fn(move || {
            model
                .get()
                .sessions
                .opened()
                .map(|s| s.goal.clone())
                .unwrap_or_default()
                .into()
        })
        .close_fn(move || model.get().word(Msg::CloseDetail).into())
        .open(move || {
            let m = model.get();
            m.sessions_page && m.sessions.opened().is_some()
        })
        .on_close(move || model.update(|m| m.sessions.open = None))
        .body(move || {
            // Rebuilt when the open session, the session list, its recorded
            // calls or the language change only.
            let shown = computed(move || {
                let m = model.get();
                (
                    m.sessions.opened().cloned(),
                    m.sessions.list.clone(),
                    m.agents.activity.page.clone(),
                    m.locale,
                )
            });
            dynamic(move || {
                let _ = shown.get();
                let m = model.get_untracked();
                let Some(s) = m.sessions.opened().cloned() else {
                    return view().into_element();
                };
                let doing = s
                    .items
                    .iter()
                    .filter(|item| item.state == WorkItemState::Doing)
                    .cloned()
                    .collect::<Vec<_>>();
                let blocked = s
                    .items
                    .iter()
                    .filter(|item| item.state == WorkItemState::Blocked)
                    .cloned()
                    .collect::<Vec<_>>();
                let todo = s
                    .items
                    .iter()
                    .filter(|item| item.state == WorkItemState::Todo)
                    .cloned()
                    .collect::<Vec<_>>();
                let deferred = s
                    .items
                    .iter()
                    .filter(|item| item.state == WorkItemState::Deferred)
                    .cloned()
                    .collect::<Vec<_>>();
                let done = s
                    .items
                    .iter()
                    .filter(|item| item.state == WorkItemState::Done)
                    .cloned()
                    .collect::<Vec<_>>();
                let mut body = view()
                    .gap_4()
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(status_badge(model, &s))
                            .child(
                                text({
                                    let mut line = format!(
                                        "{} · {}",
                                        byline(&m, &s),
                                        m.word(Msg::SessionStarted)
                                            .replace("{time}", &date_time(s.started_ms))
                                    );
                                    // Which release and commit it began and ended on.
                                    use precept_ui_core::presentation::stamp_words;
                                    if let Some(started) = &s.started_on {
                                        line.push_str(" · ");
                                        line.push_str(
                                            &m.word(Msg::SessionStamps)
                                                .replace("{started}", &stamp_words(started)),
                                        );
                                    }
                                    if let Some(closed) = &s.closed_on {
                                        line.push_str(" · ");
                                        line.push_str(
                                            &m.word(Msg::SessionClosedOn)
                                                .replace("{closed}", &stamp_words(closed)),
                                        );
                                    }
                                    line
                                })
                                .flex_1()
                                .min_w(px(160.0))
                                .text_size(px(scale::text::CAPTION))
                                .text_color(move || palette(model).muted),
                            ),
                    )
                    .child(section(model, Msg::SessionDoing, &doing))
                    .child(section(model, Msg::SessionBlocked, &blocked))
                    .child(section(model, Msg::SessionTodo, &todo))
                    .child(section(model, Msg::SessionDeferred, &deferred))
                    .child(section(model, Msg::SessionDone, &done));
                if let Some(sum) = &s.summary {
                    body = body.child(summary_section(model, sum));
                }
                if !s.constraints.is_empty() {
                    body = body.child(
                        view()
                            .gap_1()
                            .child(
                                text(m.word(Msg::SessionConstraints))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .children(s.constraints.iter().map(|c| {
                                text(format!("• {c}"))
                                    .text_size(px(scale::text::BODY))
                                    .into_element()
                            })),
                    );
                }
                if let Some(decisions) = decisions_section(model, &m, &s) {
                    body = body.child(decisions);
                }
                if let Some(levels) = levels_section(model, &m, &s) {
                    body = body.child(levels);
                }
                if let Some(siblings) = same_conversation_section(model, &m, &s) {
                    body = body.child(siblings);
                }
                // The calls this session made, from the project's evidence.
                let calls: Vec<precept_ui_core::activity::Event> = m
                    .agents
                    .activity
                    .page
                    .as_ref()
                    .map(|p| {
                        p.events
                            .iter()
                            .filter(|e| e.session.as_deref() == Some(s.id.as_str()))
                            .take(30)
                            .cloned()
                            .collect()
                    })
                    .unwrap_or_default();
                if !calls.is_empty() {
                    let mut list = view().gap_1().child(
                        text(m.word(Msg::SessionEvidence)).font_weight(FontWeight::SEMIBOLD),
                    );
                    for e in &calls {
                        list = list.child(super::agents::activity_row(model, &m, e));
                    }
                    body = body.child(list);
                }
                let id = s.id.clone();
                let handoff_id = s.id.clone();
                let goal = s.goal.clone();
                body.child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            button(model, "")
                                .label_fn(word(model, Msg::SessionHandoff))
                                .variant(ButtonVariant::Primary)
                                .size(ButtonSize::Small)
                                .disabled(move || model.get().sessions.busy)
                                .on_press(move || {
                                    model.update(|m| {
                                        m.sessions.task = precept_ui_core::work::task_id(&goal);
                                        m.sessions.error = None;
                                        m.sessions.handoff = Some(handoff_id.clone());
                                    })
                                }),
                        )
                        .child(
                            button(model, "")
                                .label_fn(word(model, Msg::SessionDelete))
                                .variant(ButtonVariant::Danger)
                                .size(ButtonSize::Small)
                                .disabled(move || model.get().sessions.busy)
                                .on_press(move || {
                                    model.update(|m| m.sessions.delete = Some(id.clone()))
                                }),
                        ),
                )
                .into_element()
            })
            .into_element()
        })
}

/// The deletion confirmation.
fn delete_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::alert_dialog(model, "")
        .icon(icons::TRASH, ui::DialogTone::Danger)
        .title_fn(word(model, Msg::SessionDeleteTitle))
        .description_fn(word(model, Msg::SessionDeleteBody))
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(word(model, Msg::SessionDeleteConfirm))
        .confirm_disabled(move || model.get().sessions.busy)
        .open(move || model.get().sessions.delete.is_some())
        .on_cancel(move || model.update(|m| m.sessions.delete = None))
        .on_confirm(move || delete(model))
}

/// The Sessions page (mounted by the shell, outside the per-change rebuild).
pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || {
        let m = model.get();
        (
            m.sessions.list.clone(),
            m.sessions.error.clone(),
            m.sessions.show_closed,
            m.locale,
        )
    });
    let counts = move |m: &Model| {
        m.sessions.list.as_deref().map(|list| {
            let closed = list.iter().filter(|s| s.status == "closed").count();
            (list.len().saturating_sub(closed), closed)
        })
    };
    view()
        .gap_4()
        .max_w(px(scale::layout::CONTENT))
        .child(
            surface(model)
                .title_fn(word(model, Msg::SessionsDestination))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        // What sessions are is behind the page's info button.
                        .child(
                            text(move || {
                                let m = model.get();
                                match counts(&m) {
                                    Some((active, closed)) if active + closed > 0 => m
                                        .word(Msg::SessionsActiveSummary)
                                        .replace("{active}", &active.to_string())
                                        .replace("{closed}", &closed.to_string()),
                                    _ => String::new(),
                                }
                            })
                            .flex_1()
                            .min_w_0()
                            .text_size(px(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                        )
                        .child(when(
                            move || model.with(|m| counts(m).is_some_and(|(_, c)| c > 0)),
                            move || {
                                button(model, "")
                                    .test_id("sessions.toggle-closed")
                                    .label_fn(move || {
                                        let m = model.get();
                                        let closed = counts(&m).map_or(0, |(_, c)| c);
                                        let msg = if m.sessions.show_closed {
                                            Msg::SessionsHideClosed
                                        } else {
                                            Msg::SessionsShowClosed
                                        };
                                        m.word(msg).replace("{n}", &closed.to_string()).into()
                                    })
                                    .size(ButtonSize::Small)
                                    .variant(ButtonVariant::Ghost)
                                    .selected(move || model.get().sessions.show_closed)
                                    .on_press(move || {
                                        model.update(|m| {
                                            m.sessions.show_closed = !m.sessions.show_closed
                                        })
                                    })
                            },
                        ))
                        .child(
                            button(model, "")
                                .label_fn(word(model, Msg::RefreshList))
                                .size(ButtonSize::Small)
                                .variant(ButtonVariant::Ghost)
                                .icon(ui::icons::RESET)
                                .loading(move || model.get().sessions.busy)
                                .on_press(move || {
                                    if let Some(p) = model.get().selected_project.clone() {
                                        load(model, p.clone());
                                        super::agents::load_activity(model, p);
                                    }
                                }),
                        ),
                )
                .child(dynamic(move || {
                    let (list, error, show_closed, _) = state.get();
                    let m = model.get_untracked();
                    if let Some(code) = error {
                        return text(m.failure_words(&code))
                            .text_size(px(scale::text::CAPTION))
                            .text_color(move || palette(model).error)
                            .into_element();
                    }
                    let Some(list) = list else {
                        return view().into_element();
                    };
                    if list.is_empty() {
                        return ui::empty(model, m.word(Msg::SessionsEmpty))
                            .description(m.word(Msg::SessionsEmptyHelp))
                            .icon(ui::icons::AGENTS)
                            .into_element();
                    }
                    let closed_count = list.iter().filter(|s| s.status == "closed").count();
                    let visible: Vec<&WorkSession> = list
                        .iter()
                        .filter(|s| show_closed || s.status != "closed")
                        .collect();
                    if visible.is_empty() {
                        return view()
                            .gap_3()
                            .child(
                                ui::empty(model, m.word(Msg::SessionsNoActive))
                                    .description(
                                        m.word(Msg::SessionsNoActiveHelp)
                                            .replace("{n}", &closed_count.to_string()),
                                    )
                                    .icon(ui::icons::AGENTS),
                            )
                            .child(
                                view().flex_row().justify_center().child(
                                    button(model, "")
                                        .label_fn(move || {
                                            let m = model.get();
                                            let closed = counts(&m).map_or(0, |(_, c)| c);
                                            m.word(Msg::SessionsShowClosed)
                                                .replace("{n}", &closed.to_string())
                                                .into()
                                        })
                                        .size(ButtonSize::Small)
                                        .variant(ButtonVariant::Ghost)
                                        .on_press(move || {
                                            model.update(|m| m.sessions.show_closed = true)
                                        }),
                                ),
                            )
                            .into_element();
                    }
                    view()
                        .children({
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map_or(0, |d| d.as_millis() as u64);
                            let found = precept_ui_core::work::concerns(&list, now);
                            visible
                                .into_iter()
                                .enumerate()
                                .map(|(i, s)| {
                                    row(
                                        model,
                                        i,
                                        s,
                                        found.get(&s.id).map_or(&[], Vec::as_slice),
                                        precept_ui_core::work::conversation_position(&list, s),
                                    )
                                })
                                .collect::<Vec<_>>()
                        })
                        .into_element()
                })),
        )
        .child(super::agents::activity(model))
        .child(detail(model))
        // After the sheet, so the dialogs stack above it.
        .child(delete_dialog(model))
        .child(handoff_dialog(model))
}
