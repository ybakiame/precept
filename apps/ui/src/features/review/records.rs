use super::actions::{available, disarm, refresh, review, submit, writable};
use super::detail::{detail_footer, detail_tab};
use super::formatting::{origin_label, scope_label};
use super::history::history_tab;
use super::queue::{loaded_list, matches_filter, record_line};
use super::*;
use precept_ui_core::operator::PreferenceRecord;
use precept_ui_core::presentation::relative_rfc3339;

pub(crate) fn rules_tabs(model: Signal<Model>) -> impl IntoElement {
    ui::tabs(model)
        .add_fn_id(
            "rules.effective",
            move || model.with(|m| m.word(Msg::RulesTabEffective)).into(),
            move || model.with(|m| !m.operator.open && !m.rules_builtin_open),
            move || shell::go(model, shell::Destination::Rules),
        )
        .add_fn_id(
            "rules.project",
            move || model.with(|m| m.word(Msg::ReviewTabConventions)).into(),
            move || model.with(|m| m.operator.open && m.operator.mode == ReviewMode::Project),
            move || open_mode(model, ReviewMode::Project),
        )
        .add_fn_id(
            "rules.builtin",
            move || model.with(|m| m.word(Msg::RulesTabBuiltIn)).into(),
            move || model.get().rules_builtin_open,
            move || {
                shell::go(model, shell::Destination::Rules);
                model.update(|m| m.rules_builtin_open = true);
            },
        )
}
pub(crate) fn global_tabs(model: Signal<Model>) -> impl IntoElement {
    use precept_ui_core::GlobalRulesTab;
    ui::tabs(model)
        .add_fn_id(
            "global.rules.personal",
            move || model.with(|m| m.word(Msg::PersonalPreferencesTab)).into(),
            move || model.get().global_rules_tab == GlobalRulesTab::Personal,
            move || open_mode(model, ReviewMode::Personal),
        )
        .add_fn_id(
            "global.rules.builtins",
            move || model.with(|m| m.word(Msg::DefaultsTab)).into(),
            move || model.get().global_rules_tab == GlobalRulesTab::Builtins,
            move || shell::global_defaults(model),
        )
}
pub(super) fn scope_notice(model: Signal<Model>) -> impl IntoElement {
    dynamic(move || {
        let m = model.get();
        let key = match (m.operator.mode, m.operator.global) {
            (ReviewMode::Inbox, true) => Msg::ReviewPersonalScope,
            (ReviewMode::Inbox, false) => Msg::ReviewProjectScope,
            (ReviewMode::Personal, _) => Msg::PersonalScope,
            (ReviewMode::Project, _) => Msg::ConventionsScope,
        };
        let name = m
            .selected_project
            .as_ref()
            .map(|n| sanitize(&m.display_name(n), 64));
        let message = if !m.operator.global && name.is_none() {
            m.word(Msg::AgentsNeedsProject).to_owned()
        } else {
            m.word(key)
                .replace("{workspace}", name.as_deref().unwrap_or_default())
        };
        ui::callout(model, message)
            .tone(if m.operator.global {
                ui::CalloutTone::Info
            } else {
                ui::CalloutTone::Neutral
            })
            .test_id("review.scope.notice")
            .into_element()
    })
}
fn filter_input(model: Signal<Model>) -> impl IntoElement {
    view().w(px(240.0)).min_w(px(180.0)).child(
        ui::input(model, "")
            .test_id("review.filter")
            .label_fn(move || model.with(|m| m.word(Msg::Filter)).into())
            .placeholder_fn(move || model.with(|m| m.word(Msg::ReviewFilterPlaceholder)).into())
            .value(move || model.get().operator.filter.clone())
            .on_change(move |v: &str| {
                model.update(|m| m.operator.filter = v.chars().take(120).collect());
            }),
    )
}

pub(super) fn record_scope_tabs(model: Signal<Model>) -> impl IntoElement {
    let mode = computed(move || model.with(|m| m.operator.open.then_some(m.operator.mode)));
    dynamic(move || {
        let tabs = match mode.get() {
            Some(ReviewMode::Personal) => global_tabs(model).into_element(),
            Some(ReviewMode::Project) => rules_tabs(model).into_element(),
            _ => return ui::nothing(),
        };
        view()
            .w_full()
            .pb_4()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(tabs)
            .child(when(
                move || matches!(model.get().connection.target, Target::Local | Target::Wsl),
                move || filter_input(model),
            ))
            .into_element()
    })
}

/// Writes and Profile live in Runtime checks; here only a short notice when
/// changes cannot be applied, with the one-click path there.
pub(super) fn writes_notice(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || {
        let m = model.get();
        (m.locale, m.operator.info.as_ref().map(|i| i.selected))
    });
    dynamic(move || {
        let (_, info) = state.get();
        let m = model.get_untracked();
        let key = match info {
            Some(false) => Msg::OperatorUnselected,
            // Hidden, so the page's gap does not count it.
            _ => return view().hidden().into_element(),
        };
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(ui::badge(model, m.word(key)).variant(ui::BadgeVariant::Warning))
            .child(
                ui::button(model, "")
                    .label_fn(move || model.with(|m| m.word(Msg::OpenProfileStep)).into())
                    .size(ui::ButtonSize::Small)
                    .on_press(move || shell::go_setup(model, precept_ui_core::SetupTab::Profile)),
            )
            .into_element()
    })
}

/// The page's commands: the scope switch (To review), Add preference (Personal
/// and Project tabs), and Refresh.
pub(super) fn page_toolbar(model: Signal<Model>) -> impl IntoElement {
    let set_scope = move |global: bool| {
        model.update(|m| {
            if m.operator.global != global {
                m.operator.invalidate();
                m.operator.batch.clear();
                m.operator.global = global;
                m.operator.after_id = 0;
                m.operator.queue_after_id = 0;
            }
        })
    };
    let scope_count = |m: &Model, global: bool| -> Option<i64> {
        let counted = if global {
            m.review_count_personal
        } else {
            m.review_count_project
        };
        counted.or_else(|| {
            (m.operator.mode == ReviewMode::Inbox && m.operator.global == global)
                .then(|| {
                    m.operator
                        .queue
                        .as_ref()
                        .filter(|q| m.operator.queue_after_id == 0 && q.next_after_id.is_none())
                        .map(|q| q.records.len() as i64)
                })
                .flatten()
        })
    };
    let inbox_tabs = ui::tabs(model)
        .add_fn_id_count(
            "review.scope.project",
            move || model.with(|m| m.word(Msg::ScopeThisProject)).into(),
            move || scope_count(&model.get(), false),
            move || !model.get().operator.global,
            move || set_scope(false),
        )
        .add_fn_id_count(
            "review.scope.personal",
            move || model.with(|m| m.word(Msg::ScopePersonal)).into(),
            move || scope_count(&model.get(), true),
            move || model.get().operator.global,
            move || set_scope(true),
        );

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
                .gap_3()
                .child(
                    view()
                        .style_when(
                            move || model.get().operator.mode != ReviewMode::Inbox,
                            |s| s.hidden().invisible(),
                        )
                        .child(inbox_tabs),
                )
                .child(
                    view()
                        .style_when(
                            move || model.get().operator.mode == ReviewMode::Inbox,
                            |s| s.hidden().invisible(),
                        )
                        .child(
                            ui::labeled_switch(
                                model,
                                move || model.with(|m| m.word(Msg::ShowDeprecated)).into(),
                                move || model.get().operator.show_deprecated,
                                || false,
                                move |show| {
                                    model.update(|m| {
                                        let close = !show
                                            && m.operator
                                                .record()
                                                .is_some_and(|r| r.status == "deprecated");
                                        m.operator.show_deprecated = show;
                                        if close {
                                            m.operator.selected_id = None;
                                            m.operator.inspect = None;
                                            m.operator.inspect_revision = 0;
                                        }
                                        m.operator.review = None;
                                        m.operator.delete_arm = None;
                                    });
                                },
                            )
                            .test_id("review.show-deprecated"),
                        ),
                )
                .child(when(
                    move || model.get().operator.mode == ReviewMode::Inbox,
                    move || filter_input(model),
                )),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    ui::button(model, "")
                        .test_id("review.refresh")
                        .label_fn(move || model.with(|m| m.word(Msg::RefreshList)).into())
                        .size(ui::ButtonSize::Small)
                        .variant(ui::ButtonVariant::Ghost)
                        .icon(icons::REFRESH)
                        .disabled(move || !available(model))
                        .on_press(move || {
                            model.update(|m| {
                                m.operator.page = None;
                                m.operator.queue = None;
                                m.operator.error = None;
                                // The list is read again after the Profile, even when
                                // the Profile did not change (else it stays loading).
                                m.operator.follow_up =
                                    Some(if m.operator.mode == ReviewMode::Inbox {
                                        "profile.review.queue"
                                    } else {
                                        "profile.preferences.list"
                                    });
                            });
                            refresh(model, "profile.info");
                        }),
                )
                .child(when(
                    move || model.get().operator.mode != ReviewMode::Personal,
                    move || {
                        ui::button(model, "")
                            .test_id("review.import")
                            .label_fn(move || model.with(|m| m.word(Msg::ImportOpen)).into())
                            .variant(ui::ButtonVariant::Ghost)
                            .size(ui::ButtonSize::Small)
                            .disabled(move || {
                                !available(model)
                                    || !writable(model)
                                    || model.get().selected_project.is_none()
                            })
                            .on_press(move || import::open_import(model))
                    },
                ))
                .child(
                    ui::button(model, "")
                        .test_id("review.add")
                        .label_fn(move || {
                            let m = model.get();
                            m.word(match m.operator.mode {
                                ReviewMode::Project => Msg::AddConvention,
                                ReviewMode::Personal => Msg::AddPreference,
                                ReviewMode::Inbox => Msg::ReviewNewPreference,
                            })
                            .into()
                        })
                        .icon(icons::PLUS)
                        .size(ui::ButtonSize::Small)
                        .variant(ui::ButtonVariant::Primary)
                        .disabled(move || {
                            let m = model.get();
                            !available(model)
                                || !writable(model)
                                || (m.operator.mode == ReviewMode::Project
                                    && m.selected_project.is_none())
                        })
                        .on_press(move || {
                            let destination = if model.get().operator.global {
                                precept_ui_core::rule_document::Destination::Personal
                            } else {
                                precept_ui_core::rule_document::Destination::Project
                            };
                            features::rule_documents::open(model, destination);
                        }),
                ),
        )
}

/// The scoped pages' list: records matching the status filter; a row opens the
/// record's sheet (and reads the exact record for it).
pub(super) fn records_list(model: Signal<Model>, delete_open: Signal<bool>) -> AnyElement {
    let m = model.get();
    let body = view().gap_1().flex_shrink_0();
    let Some(page) = &m.operator.page else {
        return body
            .child(ui::empty(model, m.word(Msg::RecordsLoading)))
            .into_element();
    };
    let records = std::rc::Rc::new(
        page.records
            .iter()
            .filter(|r| {
                (m.operator.show_deprecated || r.status != "deprecated")
                    && matches_filter(r, &m.operator.filter)
            })
            .cloned()
            .collect::<Vec<_>>(),
    );
    let mut body = body;
    if records.is_empty() {
        let unfiltered_empty = page.records.is_empty();
        body = body.child(
            ui::list_surface(model).child(
                ui::empty(
                    model,
                    m.word(if unfiltered_empty {
                        Msg::OperatorEmpty
                    } else if !m.operator.filter.trim().is_empty() {
                        Msg::NoMatching
                    } else {
                        Msg::RecordsFilteredEmpty
                    }),
                )
                .description(m.word(if unfiltered_empty {
                    Msg::RecordsEmptyHelp
                } else {
                    Msg::DeprecatedFilterHelp
                })),
            ),
        );
        if page.next_after_id.is_none() {
            return body.into_element();
        }
    }
    let group_label = {
        let scope = match m.operator.mode {
            ReviewMode::Project => match m.selected_project.as_deref() {
                Some(name) => format!(
                    "{} · {}",
                    m.word(Msg::ScopeThisProject),
                    sanitize(&m.display_name(name), 32)
                ),
                None => m.word(Msg::ScopeThisProject).to_owned(),
            },
            _ => scope_label(m.locale, &Scope::Global),
        };
        format!("{scope} · {}", records.len())
    };
    let selected_id = m.operator.selected_id;
    let list = loaded_list(
        model,
        Some(group_label),
        records.iter().map(|r| r.id).collect(),
        {
            let records = records.clone();
            move |index| record_row(model, delete_open, &records[index], selected_id)
        },
        page.next_after_id.is_some(),
        move || {
            let mut go = false;
            model.update(|m| {
                if let Some(id) = m.operator.page.as_ref().and_then(|p| p.next_after_id) {
                    m.operator.after_id = id;
                    go = true;
                }
                m.operator.review = None;
            });
            if go {
                refresh(model, "profile.preferences.list");
            }
        },
    );
    body.child(list).into_element()
}
/// One record of the scope: id, key, state and revision (pressing it opens the
/// exact record), the first line of its value, its tags and origin.
pub(super) fn record_row(
    model: Signal<Model>,
    delete_open: Signal<bool>,
    r: &PreferenceRecord,
    selected_id: Option<i64>,
) -> AnyElement {
    let m = model.get_untracked();
    let id = r.id;
    let selected = selected_id == Some(id);
    let variant = match r.status.as_str() {
        "confirmed" => ui::BadgeVariant::Success,
        "suggested" => ui::BadgeVariant::Warning,
        _ => ui::BadgeVariant::Neutral,
    };
    let label = format!(
        "#{} · {} · {} · r{}",
        id,
        sanitize(&r.key, 120),
        row_status(&m, &r.status),
        r.revision
    );
    let updated = relative_rfc3339(m.locale, &r.updated_at);
    let state_badge = match m
        .resolution
        .data
        .as_ref()
        .and_then(|d| d.profile(id))
        .filter(|_| m.operator.mode == ReviewMode::Project && r.status == "confirmed")
    {
        Some((_, rule)) => features::preferences::mark(
            model,
            &m,
            precept_ui_core::resolution::State::of(&rule.reason),
            None,
        ),
        None => ui::badge(model, status_word(&m, &r.status))
            .variant(variant)
            .into_element(),
    };
    let inline_badge = r.agent_confirmation.as_ref().map(|_| {
        ui::badge(model, m.word(Msg::AgentConfirmedBadge))
            .variant(ui::BadgeVariant::Warning)
            .into_element()
    });
    let trailing = view()
        .items_end()
        .gap_0p5()
        .child(state_badge)
        .child(ui::time_label(model, updated));
    view()
        .px_4()
        .py_2p5()
        .bg(move || {
            if selected {
                palette(model).inset
            } else {
                ui::tokens::canvas_panel(model)
            }
        })
        .hover(move |s| {
            s.bg(move || {
                if selected {
                    palette(model).inset
                } else {
                    palette(model).text.opacity(ui::tokens::wash::HOVER)
                }
            })
        })
        .child(record_line(
            model,
            r,
            label,
            &format!("#{id} · r{}", r.revision),
            inline_badge,
            move || open_record(model, delete_open, id),
            trailing.into_element(),
        ))
        .into_element()
}
pub(super) fn status_word(m: &Model, status: &str) -> String {
    match status {
        "confirmed" => m.word(Msg::StatusConfirmed).into(),
        "suggested" => m.word(Msg::StatusSuggested).into(),
        "deprecated" => m.word(Msg::StatusDeprecated).into(),
        "rejected" => m.word(Msg::StatusRejected).into(),
        other => sanitize(other, 40),
    }
}
/// The status inside a row's label (lowercase in English).
pub(super) fn row_status(m: &Model, status: &str) -> String {
    match status {
        "confirmed" => m.word(Msg::RowConfirmed).into(),
        "suggested" => m.word(Msg::RowSuggested).into(),
        "rejected" => m.word(Msg::RowRejected).into(),
        "deprecated" => m.word(Msg::RowDeprecated).into(),
        other => sanitize(other, 40),
    }
}
/// Selects a record, opens its sheet and reads the exact record for it.
pub(super) fn open_record(model: Signal<Model>, delete_open: Signal<bool>, id: i64) {
    disarm(model, delete_open);
    model.update(|m| {
        m.operator.selected_id = Some(id);
        m.operator.inspect = None;
        m.operator.inspect_revision = 0;
        m.operator.digest_expanded = false;
        m.operator.review_tab = ReviewTab::Detail;
        m.operator.review = None;
        m.operator.serial += 1;
    });
    refresh(model, "profile.review.inspect");
}

/// The selected record beside the list: its exact detail and decision history,
/// and its decisions (each prepares, then the Apply dialog commits it).
/// A confirmed rule's switch: off keeps the reviewed record but agents stop
/// receiving it. Applied at once (revision-checked), no new review.
pub(super) fn delivered_switch(model: Signal<Model>) -> impl IntoElement {
    let record = move || model.get().operator.record().cloned();
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .p_3()
        .rounded(ui::scale::radius::container)
        .bg(move || palette(model).inset)
        .style_when(
            move || record().is_none_or(|r| r.status != "confirmed"),
            |s| s.hidden(),
        )
        .child(
            view()
                .flex_1()
                .gap_0p5()
                .child(
                    text(move || model.with(|m| m.word(Msg::DeliveredSwitch)))
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(
                    text(move || model.with(|m| m.word(Msg::DeliveredHelp)))
                        .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        )
        .child(ui::switch(
            model,
            move || model.with(|m| m.word(Msg::DeliveredSwitch)).into(),
            move || record().is_some_and(|r| r.enabled),
            move || {
                let m = model.get();
                m.operator.busy || !m.operator_inspected() || !writable(model)
            },
            move |on| {
                review(model, if on { "switch_on" } else { "switch_off" });
                submit(model);
            },
        ))
}
/// The note the next decision on this record keeps (outside the rebuilt
/// detail, so typing keeps its focus).
pub(super) fn decision_note(model: Signal<Model>) -> impl IntoElement {
    view()
        .style_when(
            move || {
                model
                    .get()
                    .operator
                    .record()
                    .is_none_or(|r| !matches!(r.status.as_str(), "suggested" | "confirmed"))
            },
            |s| s.hidden(),
        )
        .gap_1()
        .child(ui::field(
            model,
            move || model.with(|m| m.word(Msg::DecisionNote)).into(),
            ui::input(model, "")
                .label_fn(move || model.with(|m| m.word(Msg::DecisionNote)).into())
                .value(move || model.get().operator.note.clone())
                .disabled(move || model.get().operator.busy || model.get().operator.outcome_unknown)
                .on_change(move |v: &str| {
                    model.update(|m| {
                        m.operator.review = None;
                        m.operator.note = v.chars().take(600).collect();
                    })
                }),
        ))
        .child(
            text(move || model.with(|m| m.word(Msg::DecisionNoteHelp)))
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
}
pub(super) fn record_sheet(model: Signal<Model>, delete_open: Signal<bool>) -> impl IntoElement {
    ui::sheet(model)
        .width(480.0)
        .title_fn(move || {
            let m = model.get();
            m.operator
                .record()
                .map(|r| format!("#{} · {}", r.id, sanitize(&r.key, 80)))
                .unwrap_or_default()
                .into()
        })
        .subtitle_fn(move || {
            let m = model.get();
            m.operator
                .record()
                .map(|r| {
                    let updated = relative_rfc3339(m.locale, &r.updated_at);
                    format!(
                        "{} · {} · {}",
                        scope_label(m.locale, &r.scope),
                        origin_label(m.locale, r.origin),
                        updated.relative
                    )
                })
                .unwrap_or_default()
                .into()
        })
        .close_fn(move || model.with(|m| m.word(Msg::CloseDetail)).into())
        .open(move || {
            let m = model.get();
            m.operator.open && m.operator.selected_id.is_some() && m.operator.record().is_some()
        })
        .on_close(move || {
            disarm(model, delete_open);
            model.update(|m| {
                m.operator.selected_id = None;
                m.operator.inspect = None;
                m.operator.inspect_revision = 0;
                m.operator.review = None;
            })
        })
        .body(move || {
            view()
                .gap_4()
                .child(delivered_switch(model))
                .child(dynamic(move || detail_tab(model)))
                .child(decision_note(model))
                .child(dynamic(move || history_tab(model)))
                .into_element()
        })
        .footer(move || detail_footer(model, delete_open))
}
