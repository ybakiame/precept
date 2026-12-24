//! Sessions: the selected project's work sessions, as agents recorded them
//! (goal, doing / next / done, summary). Operators can close stale sessions as
//! abandoned or delete them; agents write them through MCP where allowed.
mod history;
use crate::*;
use precept_ui_core::presentation::relative_ms;
use precept_ui_core::work::Concern;
use precept_ui_core::{
    i18n::Msg,
    work::{AbandonDraft, WorkItem, WorkItemState, WorkSession},
};
use tokens::palette;
use ui::{
    BadgeVariant, ButtonSize, ButtonVariant, badge, button, list, list_row, progress_bar, scale,
    surface, time_label, time_text,
};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(key)).into()
}

/// Reads the project's sessions.
pub(crate) fn load(model: Signal<Model>, project: String) {
    model.update(|m| {
        let s = &mut m.sessions;
        if s.project.as_deref() != Some(project.as_str()) {
            s.list = None;
            s.open = None;
            s.delete = None;
            s.abandon = None;
            s.show_closed = false;
            s.history.clear();
        }
        s.project = Some(project.clone());
        s.busy = true;
        s.error = None;
        s.loaded_key = None;
    });
    if model.with(|m| m.sessions.history.visible) {
        history::read(model, precept_ui_core::work::history::Move::First);
    }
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

fn abandon(model: Signal<Model>) {
    let m = model.get();
    let (Some(project), Some(draft)) = (m.sessions.project.clone(), m.sessions.abandon.clone())
    else {
        return;
    };
    let epoch = m.epoch;
    let request_id = draft.id.clone();
    model.update(|m| m.sessions.busy = true);
    super::profile::call(
        model,
        "sessions.abandon",
        serde_json::json!({
            "project": project,
            "id": draft.id,
            "expected_rev": draft.expected_rev,
            "reason": draft.reason,
        }),
        move |model, m, r| {
            if m.epoch != epoch
                || m.sessions.project.as_deref() != Some(project.as_str())
                || m.sessions
                    .abandon
                    .as_ref()
                    .is_none_or(|d| d.id != request_id)
            {
                return;
            }
            m.sessions.busy = false;
            m.sessions.abandon = None;
            match r {
                Ok(_) => ui::notify(ui::Tone::Success, m.word(Msg::ToastSessionAbandoned)),
                Err(code) => m.sessions.error = Some(code.into()),
            }
            spawn(async move {
                let current = model.get();
                if current.epoch == epoch
                    && current.sessions.project.as_deref() == Some(project.as_str())
                {
                    load(model, project);
                }
            });
        },
    );
}

/// Keeps work sessions aligned with the active workspace on Sessions and Dashboard.
pub(crate) fn watch(model: Signal<Model>) {
    let ready = computed(move || {
        model.with(|m| {
            let dest = shell::current(m);
            let active = m.sessions_page || dest == shell::Destination::Dashboard;
            (
                active && m.live && m.data.is_some(),
                m.sessions_page,
                m.epoch,
                m.selected_project.clone(),
            )
        })
    });
    effect(move || {
        let (shown, on_sessions_page, epoch, project) = ready.get();
        if !shown || !on_sessions_page || project.is_none() {
            untracked(|| model.update(|m| m.sessions.history.clear()));
        }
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
                if on_sessions_page {
                    super::agents::ensure_activity(model, project);
                }
            });
        }
    });
}

fn status_badge(model: Signal<Model>, s: &WorkSession) -> AnyElement {
    let (key, variant) = match s.status.as_str() {
        "open" => (Msg::SessionOpen, BadgeVariant::Info),
        "handover" => (Msg::SessionHandover, BadgeVariant::Warning),
        precept_ui_core::work::CONTINUED => (Msg::SessionContinuedStatus, BadgeVariant::Neutral),
        _ => (Msg::SessionClosed, BadgeVariant::Neutral),
    };
    badge(model, model.with_untracked(|m| m.word(key)))
        .variant(variant)
        .into_element()
}

fn actor(m: &Model, label: Option<&str>) -> String {
    label
        .map(|raw| precept_ui_core::presentation::who(raw).display(m.locale))
        .unwrap_or_else(|| m.word(Msg::SessionUnnamed).to_owned())
}

fn item_counts(s: &WorkSession) -> (usize, usize, usize) {
    let done = s
        .items
        .iter()
        .filter(|i| i.state == WorkItemState::Done)
        .count();
    let doing = s
        .items
        .iter()
        .filter(|i| i.state == WorkItemState::Doing)
        .count();
    let todo = s
        .items
        .iter()
        .filter(|i| {
            matches!(
                i.state,
                WorkItemState::Todo | WorkItemState::Blocked | WorkItemState::Deferred
            )
        })
        .count();
    (done, doing, todo)
}

/// One session row: goal, shared progress bar, counts, agent + relative time,
/// and concerns. Whole row opens the session detail sheet.
fn row(
    m: &Model,
    model: Signal<Model>,
    s: &WorkSession,
    concerns: &[Concern],
    conversation_pos: Option<(usize, usize)>,
) -> ui::ListRow {
    let id = s.id.clone();
    let (done, doing, todo) = item_counts(s);
    let todo_only = s
        .items
        .iter()
        .filter(|item| item.state == WorkItemState::Todo)
        .count();
    let counts = m
        .word(Msg::SessionCounts)
        .replace("{doing}", &doing.to_string())
        .replace("{todo}", &todo_only.to_string())
        .replace("{done}", &done.to_string());
    let updated = relative_ms(m.locale, s.updated_ms);
    let who = actor(m, s.agent.as_deref());

    let mut meta_row = view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_x_3()
        .gap_y_1();
    if done + doing + todo > 0 {
        meta_row = meta_row.child(
            view()
                .w(px(130.0))
                .child(progress_bar(model, done, doing, todo)),
        );
    }
    meta_row = meta_row
        .child(caption_line(model, counts))
        .child(caption_line(model, who))
        .child(time_label(model, updated));
    let mut spoken = s.goal.clone();
    if !s.claims.is_empty() {
        use precept_ui_core::work::Review;
        let mut counts = std::collections::BTreeMap::new();
        for claim in &s.claims {
            *counts.entry(claim.review()).or_insert(0usize) += 1;
        }
        let total = m
            .word(Msg::SessionClaimsSummary)
            .replace("{n}", &s.claims.len().to_string());
        spoken.push_str(&format!(" · {total}"));
        meta_row = meta_row.child(caption_line(model, total));
        for (state, n) in counts {
            let label = match state {
                Review::Failed => format!("{} {n}", m.word(Msg::ClaimFail)),
                Review::NotRun => format!("{} {n}", m.word(Msg::ClaimNotRun)),
                Review::Skipped => format!("{} {n}", m.word(Msg::ClaimSkipped)),
                Review::Historical => m.word(Msg::ReviewHistorical).replace("{n}", &n.to_string()),
                Review::Unknown => m.word(Msg::ReviewUnknown).replace("{n}", &n.to_string()),
                Review::Current => continue,
            };
            spoken.push_str(&format!(" · {label}"));
            meta_row = meta_row.child(
                text(label)
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || {
                        if state == Review::Failed {
                            palette(model).error
                        } else {
                            palette(model).warning
                        }
                    }),
            );
        }
    }
    if !s.decisions.is_empty() {
        meta_row = meta_row.child(caption_line(
            model,
            m.word(Msg::SessionDecisionsSummary)
                .replace("{n}", &s.decisions.len().to_string()),
        ));
    }
    if let Some((n, total)) = conversation_pos {
        meta_row = meta_row.child(caption_line(
            model,
            m.word(Msg::SessionConversationOf)
                .replace("{n}", &n.to_string())
                .replace("{total}", &total.to_string()),
        ));
    }

    let content = view()
        .flex_1()
        .min_w_0()
        .gap_1p5()
        .child(
            view()
                .flex_row()
                .items_start()
                .gap_2()
                .child(
                    text(s.goal.clone())
                        .font_weight(FontWeight::MEDIUM)
                        .flex_1()
                        .min_w_0()
                        .truncate(),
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
        .child(meta_row)
        .children(concerns.iter().map(|c| {
            text(match c {
                Concern::Stale(days) => m
                    .word(Msg::SessionStaleHint)
                    .replace("{days}", &days.to_string()),
                Concern::SameGoal => m.word(Msg::SessionSameGoalHint).to_owned(),
            })
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).warning)
            .into_element()
        }));

    let mut r = list_row(model)
        .align_start()
        .spoken(move || spoken.clone().into())
        .on_press(move || model.update(|m| m.sessions.open = Some(id.clone())))
        .child(content);
    if !concerns.is_empty() {
        r = r.warning_tint();
    }
    r
}

fn item_indicator(model: Signal<Model>, state: WorkItemState) -> AnyElement {
    match state {
        WorkItemState::Done => view()
            .pt_0p5()
            .flex_shrink_0()
            .text_color(move || palette(model).success)
            .child(ui::icon::glyph(icons::CHECK, 13.0))
            .into_element(),
        WorkItemState::Doing => view()
            .mt_1()
            .size(px(10.0))
            .flex_shrink_0()
            .rounded_full()
            .bg(move || palette(model).primary)
            .into_element(),
        WorkItemState::Blocked => view()
            .pt_0p5()
            .flex_shrink_0()
            .text_color(move || palette(model).warning)
            .child(ui::icon::glyph(icons::ALERT, 13.0))
            .into_element(),
        WorkItemState::Todo | WorkItemState::Deferred => view()
            .mt_1()
            .size(px(10.0))
            .flex_shrink_0()
            .rounded_full()
            .border_1()
            .border_color(move || palette(model).muted)
            .into_element(),
    }
}

fn item_section(model: Signal<Model>, title: Msg, items: &[WorkItem]) -> AnyElement {
    if items.is_empty() {
        return crate::ui::nothing();
    }
    let m = model.get_untracked();
    view()
        .gap_1p5()
        .child(
            text(m.word(title))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || palette(model).muted),
        )
        .children(items.iter().map(|item| {
            let mut details = Vec::new();
            if item.kind == precept_ui_core::work::WorkItemKind::Milestone {
                details.push(m.word(Msg::SessionMilestone).to_owned());
            }
            if !item.depends_on.is_empty() {
                details.push(
                    m.word(Msg::SessionDependsOn)
                        .replace("{ids}", &item.depends_on.join(", ")),
                );
            }
            if let Some(owner) = &item.owner {
                details.push(m.word(Msg::SessionOwner).replace("{owner}", owner));
            }
            if let Some(reason) = &item.blocked_reason {
                details.push(
                    m.word(Msg::SessionBlockedReason)
                        .replace("{reason}", reason),
                );
            }
            if let Some(target) = &item.continues {
                details.push(
                    m.word(Msg::SessionContinues)
                        .replace("{target}", &short_ref(target)),
                );
            }
            for c in &item.continued_in {
                details.push(
                    m.word(Msg::SessionContinuedIn)
                        .replace("{target}", &short_ref(&format!("{}/{}", c.session, c.item)))
                        .replace("{state}", m.word(item_state_word(c.state))),
                );
            }
            if let Some(stamp) = &item.changed_on {
                details.push(m.word(Msg::SessionChangedOn).replace(
                    "{stamp}",
                    &precept_ui_core::presentation::stamp_words(stamp),
                ));
            }
            view()
                .flex_row()
                .items_start()
                .gap_2()
                .child(item_indicator(model, item.state))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_baseline()
                                .gap_1p5()
                                .child(
                                    text(item.id.clone())
                                        .font_family(ui::fonts::UI_MONO)
                                        .text_size(scale::text::sized(scale::text::CAPTION))
                                        .text_color(move || palette(model).muted),
                                )
                                .child(
                                    text(item.text.clone())
                                        .text_size(scale::text::sized(scale::text::BODY)),
                                ),
                        )
                        .children(
                            (!details.is_empty()).then(|| caption_line(model, details.join(" · "))),
                        ),
                )
                .into_element()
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

fn item_state_word(state: WorkItemState) -> Msg {
    use WorkItemState::*;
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
        .pt_3()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .gap_2()
        .child(text(m.word(Msg::SessionDecisions)).font_weight(FontWeight::SEMIBOLD))
        .child(caption_line(
            model,
            m.word(Msg::SessionDecisionsSummary)
                .replace("{n}", &s.decisions.len().to_string()),
        ));
    for d in &s.decisions {
        let mut detail = view()
            .gap_0p5()
            .child(text(format!("• {}", d.text)).text_size(scale::text::sized(scale::text::BODY)));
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
        .text_size(scale::text::sized(scale::text::CAPTION))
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
            .text_size(scale::text::sized(scale::text::BODY))
            .into_element()
    };
    let mut out = view()
        .pt_3()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .gap_2()
        .child(text(m.word(Msg::LevelsTitle)).font_weight(FontWeight::SEMIBOLD))
        .child(caption_line(model, m.word(Msg::LevelsHelp).into()));
    if !s.claims.is_empty() {
        out = out
            .child(heading(Msg::SessionReportedChecks))
            .child(caption_line(model, m.word(Msg::SessionReportedNote).into()));
        let mut reports: Vec<_> = s.claims.iter().collect();
        reports.sort_by_key(|c| c.review());
        for c in reports {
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
                .text_size(scale::text::sized(scale::text::BODY)),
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
                .text_size(scale::text::sized(scale::text::CAPTION))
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
            let when = relative_ms(m.locale, t.at_ms);
            let line = m
                .word(Msg::TakeoverLine)
                .replace("{by}", &actor(m, t.by.as_deref()))
                .replace("{from}", from)
                .replace("{time}", &when.relative)
                .replace("{stamp}", &stamp_words(&t.on));
            out = out.child(time_text(model, line, when.absolute));
        }
    }
    Some(out.into_element())
}

fn abandonment_section(
    model: Signal<Model>,
    m: &Model,
    abandoned: &precept_ui_core::work::Abandoned,
) -> AnyElement {
    let when = relative_ms(m.locale, abandoned.at_ms);
    let byline = m
        .word(Msg::SessionAbandonedBy)
        .replace("{by}", &actor(m, Some(&abandoned.by)))
        .replace("{time}", &when.relative);
    view()
        .pt_3()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .gap_1()
        .child(text(m.word(Msg::SessionAbandoned)).font_weight(FontWeight::SEMIBOLD))
        .child(time_text(model, byline, when.absolute))
        .child(text(abandoned.reason.clone()).text_size(scale::text::sized(scale::text::BODY)))
        .into_element()
}

fn summary_section(model: Signal<Model>, summary: &str) -> AnyElement {
    let m = model.get_untracked();
    view()
        .pt_3()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .gap_1()
        .child(text(m.word(Msg::SessionSummary)).font_weight(FontWeight::SEMIBOLD))
        .child(text(summary.to_owned()).text_size(scale::text::sized(scale::text::BODY)))
        .into_element()
}

/// Other sessions in the same non-empty conversation, newest first; pressing
/// one opens it in this sheet.
fn same_conversation_section(
    model: Signal<Model>,
    m: &Model,
    s: &WorkSession,
) -> Option<AnyElement> {
    let list_data = m.sessions.list.as_deref()?;
    let others = precept_ui_core::work::same_conversation(list_data, s);
    if others.is_empty() {
        return None;
    }
    let mut rows = list(model);
    for other in others {
        let id = other.id.clone();
        let status = m.word(match other.status.as_str() {
            "open" => Msg::SessionOpen,
            "handover" => Msg::SessionHandover,
            precept_ui_core::work::CONTINUED => Msg::SessionContinuedStatus,
            _ => Msg::SessionClosed,
        });
        let started_time = relative_ms(m.locale, other.started_ms);
        let started = m
            .word(Msg::SessionStarted)
            .replace("{time}", &started_time.relative);
        let accessible = format!("{} · {status} · {started}", other.goal);
        rows = rows.row(
            list_row(model)
                .compact()
                .spoken(move || accessible.clone().into())
                .on_press(move || model.update(|m| m.sessions.open = Some(id.clone())))
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(
                            view()
                                .flex_row()
                                .items_start()
                                .gap_2()
                                .child(
                                    text(other.goal.clone())
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_size(scale::text::sized(scale::text::BODY))
                                        .flex_1()
                                        .min_w_0(),
                                )
                                .child(status_badge(model, other)),
                        )
                        .child(time_text(model, started, started_time.absolute)),
                ),
        );
    }
    Some(
        view()
            .pt_3()
            .border_t_1()
            .border_color(move || palette(model).hairline)
            .gap_2()
            .child(text(m.word(Msg::SessionSameConversation)).font_weight(FontWeight::SEMIBOLD))
            .child(rows)
            .into_element(),
    )
}

/// Pinned action footer for the session detail sheet.
fn detail_footer(model: Signal<Model>) -> impl IntoElement {
    let shown = computed(move || {
        let m = model.get();
        (m.sessions.opened().cloned(), m.locale)
    });
    dynamic(move || {
        let _ = shown.get();
        let m = model.get_untracked();
        let Some(s) = m.sessions.opened().cloned() else {
            return crate::ui::nothing();
        };
        let id = s.id.clone();
        let close = s
            .is_stale_at(precept_ui_core::presentation::now_ms())
            .then(|| {
                let draft = AbandonDraft {
                    id: s.id.clone(),
                    expected_rev: s.rev,
                    reason: String::new(),
                };
                button(model, "")
                    .test_id("sessions.abandon")
                    .label_fn(word(model, Msg::SessionCloseAbandoned))
                    .variant(ButtonVariant::Default)
                    .size(ButtonSize::Small)
                    .disabled(move || model.with(|m| m.sessions.busy))
                    .on_press(move || model.update(|m| m.sessions.abandon = Some(draft.clone())))
                    .into_element()
            });
        view()
            .w_full()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_2()
            .child(close)
            .child(
                button(model, "")
                    .test_id("sessions.delete")
                    .label_fn(word(model, Msg::SessionDelete))
                    .variant(ButtonVariant::Danger)
                    .size(ButtonSize::Small)
                    .disabled(move || model.with(|m| m.sessions.busy))
                    .on_press(move || model.update(|m| m.sessions.delete = Some(id.clone()))),
            )
            .into_element()
    })
}

/// The open session's detail, in a sheet: progress, items, claims, decisions,
/// same-conversation sessions, recorded calls, and pinned actions.
fn detail(model: Signal<Model>) -> impl IntoElement {
    ui::sheet(model)
        .width(520.0)
        .title_fn(move || {
            model
                .get()
                .sessions
                .opened()
                .map(|s| s.goal.clone())
                .unwrap_or_default()
                .into()
        })
        .subtitle_fn(move || {
            let m = model.get();
            m.sessions
                .opened()
                .map(|s| {
                    let when = relative_ms(m.locale, s.updated_ms);
                    m.word(Msg::SessionUpdated)
                        .replace("{agent}", &actor(&m, s.agent.as_deref()))
                        .replace("{time}", &when.relative)
                })
                .unwrap_or_default()
                .into()
        })
        .close_fn(move || model.with(|m| m.word(Msg::CloseDetail)).into())
        .open(move || {
            let m = model.get();
            m.sessions_page && m.sessions.opened().is_some()
        })
        .on_close(move || model.update(|m| m.sessions.open = None))
        .body(move || {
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
                    return crate::ui::nothing();
                };
                let (done_n, doing_n, todo_n) = item_counts(&s);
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

                let updated = relative_ms(m.locale, s.updated_ms);
                let started = relative_ms(m.locale, s.started_ms);
                let mut meta_line = format!(
                    "{} · {}",
                    m.word(Msg::SessionUpdated)
                        .replace("{agent}", &actor(&m, s.agent.as_deref()))
                        .replace("{time}", &updated.relative),
                    m.word(Msg::SessionStarted)
                        .replace("{time}", &started.relative)
                );
                use precept_ui_core::presentation::stamp_words;
                if let Some(st) = &s.started_on {
                    meta_line.push_str(" · ");
                    meta_line.push_str(
                        &m.word(Msg::SessionStamps)
                            .replace("{started}", &stamp_words(st)),
                    );
                }
                if let Some(cl) = &s.closed_on {
                    meta_line.push_str(" · ");
                    meta_line.push_str(
                        &m.word(Msg::SessionClosedOn)
                            .replace("{closed}", &stamp_words(cl)),
                    );
                }
                let meta_tooltip = format!("{} – {}", started.absolute, updated.absolute);

                let mut body = view()
                    .gap_4()
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(status_badge(model, &s))
                            .child(view().flex_1().min_w(px(160.0)).child(time_text(
                                model,
                                meta_line,
                                meta_tooltip,
                            ))),
                    )
                    .children(
                        (done_n + doing_n + todo_n > 0)
                            .then(|| progress_bar(model, done_n, doing_n, todo_n).into_element()),
                    )
                    .child(item_section(model, Msg::SessionDoing, &doing))
                    .child(item_section(model, Msg::SessionBlocked, &blocked))
                    .child(item_section(model, Msg::SessionTodo, &todo))
                    .child(item_section(model, Msg::SessionDeferred, &deferred))
                    .child(item_section(model, Msg::SessionDone, &done));
                if let Some(abandoned) = &s.abandoned {
                    body = body.child(abandonment_section(model, &m, abandoned));
                }
                if let Some(sum) = &s.summary {
                    body = body.child(summary_section(model, sum));
                }
                if !s.constraints.is_empty() {
                    body = body.child(
                        view()
                            .pt_3()
                            .border_t_1()
                            .border_color(move || palette(model).hairline)
                            .gap_1()
                            .child(
                                text(m.word(Msg::SessionConstraints))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .children(s.constraints.iter().map(|c| {
                                text(format!("• {c}"))
                                    .text_size(scale::text::sized(scale::text::BODY))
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
                    let mut calls_list = list(model);
                    for e in &calls {
                        calls_list = calls_list.row(super::agents::activity_row(model, &m, e));
                    }
                    body = body.child(
                        view()
                            .pt_3()
                            .border_t_1()
                            .border_color(move || palette(model).hairline)
                            .gap_2()
                            .child(
                                text(m.word(Msg::SessionEvidence))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .child(calls_list),
                    );
                }
                body.into_element()
            })
            .into_element()
        })
        .footer(move || detail_footer(model).into_element())
}

/// The deletion confirmation.
fn delete_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::alert_dialog(model, "")
        .icon(icons::TRASH, ui::DialogTone::Danger)
        .title_fn(word(model, Msg::SessionDeleteTitle))
        .description_fn(word(model, Msg::SessionDeleteBody))
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(word(model, Msg::SessionDeleteConfirm))
        .confirm_disabled(move || model.with(|m| m.sessions.busy))
        .open(move || model.with(|m| m.sessions.delete.is_some()))
        .on_cancel(move || model.update(|m| m.sessions.delete = None))
        .on_confirm(move || delete(model))
}

fn abandon_dialog(model: Signal<Model>) -> impl IntoElement {
    let reason_ref = element_ref();
    ui::dialog(model, "")
        .icon(icons::ALERT, ui::DialogTone::Danger)
        .title_fn(word(model, Msg::SessionAbandonTitle))
        .description_fn(word(model, Msg::SessionAbandonBody))
        .initial_focus(&reason_ref)
        .content_fn(move || {
            ui::field(
                model,
                word(model, Msg::SessionAbandonReason),
                ui::input(model, "")
                    .test_id("sessions.abandon.reason")
                    .label_fn(word(model, Msg::SessionAbandonReason))
                    .element_ref(&reason_ref)
                    .max_length(500)
                    .value(move || {
                        model
                            .get()
                            .sessions
                            .abandon
                            .as_ref()
                            .map(|draft| draft.reason.clone())
                            .unwrap_or_default()
                    })
                    .on_change(move |value: &str| {
                        model.update(|m| {
                            if let Some(draft) = &mut m.sessions.abandon {
                                draft.reason = value.chars().take(500).collect();
                            }
                        })
                    }),
            )
            .into_element()
        })
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_id("sessions.abandon.confirm")
        .confirm_fn(word(model, Msg::SessionAbandonConfirm))
        .confirm_disabled(move || {
            let m = model.get();
            m.sessions.busy
                || m.sessions
                    .abandon
                    .as_ref()
                    .is_none_or(|draft| draft.reason.trim().is_empty())
        })
        .open(move || model.with(|m| m.sessions.abandon.is_some()))
        .on_cancel(move || model.update(|m| m.sessions.abandon = None))
        .on_confirm(move || abandon(model))
}

/// Session controls share the Activity tab row with the segmented control.
pub(crate) fn controls(model: Signal<Model>) -> impl IntoElement {
    let counts = move |m: &Model| {
        m.sessions.list.as_deref().map(|list| {
            let closed = list.iter().filter(|s| s.finished()).count();
            (list.len().saturating_sub(closed), closed)
        })
    };
    let hidden = move || model.with(shell::current) != shell::Destination::Sessions;
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .style_when(hidden, |s| s.hidden())
        .accessibility_elements_hidden(hidden)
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
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        )
        .child(when(
            move || {
                model.with(|m| !m.sessions.history.visible && counts(m).is_some_and(|(_, c)| c > 0))
            },
            move || {
                button(model, "")
                    .test_id("sessions.toggle-closed")
                    .label_fn(move || {
                        let m = model.get();
                        let msg = if m.sessions.show_closed {
                            Msg::SessionsHideClosed
                        } else {
                            Msg::SessionsShowClosed
                        };
                        m.word(msg).into()
                    })
                    .size(ButtonSize::Small)
                    .variant(ButtonVariant::Ghost)
                    .selected(move || model.with(|m| m.sessions.show_closed))
                    .on_press(move || {
                        model.update(|m| m.sessions.show_closed = !m.sessions.show_closed)
                    })
            },
        ))
        .child(history::toggle(model))
}

/// The Sessions page and its detail sheet.
pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || {
        model.with(|m| {
            (
                m.sessions.list.clone(),
                m.sessions.error.clone(),
                m.sessions.show_closed,
                m.sessions.history.visible,
                m.locale,
            )
        })
    });
    let session_list = dynamic(move || {
        let (items, error, show_closed, history, _) = state.get();
        if history {
            return history::panel(model).into_element();
        }
        let m = model.get_untracked();
        if let Some(code) = error {
            return text(m.failure_words(&code))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).error)
                .into_element();
        }
        let Some(items) = items else {
            return crate::ui::nothing();
        };
        if items.is_empty() {
            return surface(model)
                .child(
                    ui::empty(model, m.word(Msg::SessionsEmpty))
                        .description(m.word(Msg::SessionsEmptyHelp))
                        .icon(ui::icons::LIST),
                )
                .into_element();
        }
        let closed_count = items.iter().filter(|s| s.finished()).count();
        let visible: Vec<&WorkSession> = items
            .iter()
            .filter(|s| show_closed || !s.finished())
            .collect();
        if visible.is_empty() {
            return surface(model)
                .child(
                    ui::empty(model, m.word(Msg::SessionsNoActive))
                        .description(
                            m.word(Msg::SessionsNoActiveHelp)
                                .replace("{n}", &closed_count.to_string()),
                        )
                        .icon(ui::icons::LIST),
                )
                .into_element();
        }
        let now = precept_ui_core::presentation::now_ms();
        let found = precept_ui_core::work::concerns(&items, now);
        let mut l = list(model).test_id("sessions.list");
        for s in visible {
            l = l.row(row(
                &m,
                model,
                s,
                found.get(&s.id).map_or(&[], Vec::as_slice),
                precept_ui_core::work::conversation_position(&items, s),
            ));
        }
        l.into_element()
    });

    view()
        .gap_6()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .child(session_list)
        .child(super::agents::activity(model))
        .child(detail(model))
        // After the sheet, so the dialogs stack above it.
        .child(delete_dialog(model))
        .child(abandon_dialog(model))
}
