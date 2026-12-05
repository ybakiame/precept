//! Handoff: the explicitly selected task's saved handoff and the list of
//! saved handoffs as hairline rows.
use crate::*;
use precept_ui_core::i18n::Msg;
use precept_ui_core::presentation::{relative_rfc3339, sanitize};
use tokens::palette;
use ui::{list, list_row, list_surface, section, time_label};

/// Reads the selected project's saved handoffs while Handoff or Dashboard shows.
pub(crate) fn watch(model: Signal<Model>) {
    let ready = computed(move || {
        let m = model.get();
        let dest = shell::current(&m);
        (
            matches!(
                dest,
                shell::Destination::Handoff | shell::Destination::Dashboard
            ) && m.live
                && m.data.is_some(),
            dest == shell::Destination::Handoff,
            m.epoch,
            m.selected_project.clone(),
        )
    });
    effect(move || {
        let (shown, on_handoff, epoch, project) = ready.get();
        if !shown {
            untracked(|| model.update(|m| m.handoff_list_epoch = None));
            return;
        }
        if let Some(project) = project {
            untracked(|| {
                let m = model.get_untracked();
                // Opening the Handoff page always reads again: a handoff saved
                // while the Dashboard held the list does not change the epoch.
                let cached = !on_handoff
                    && m.handoff_list_epoch == Some(epoch)
                    && m.handoff_list.as_ref().is_some_and(|(p, _)| p == &project);
                if !cached {
                    load(model, project, epoch);
                }
            });
        }
    });
}
fn load(model: Signal<Model>, project: String, epoch: u64) {
    super::profile::call(
        model,
        "profile.handoff.list",
        serde_json::json!({ "project": project }),
        move |_, m, r| {
            if m.epoch != epoch || m.selected_project.as_deref() != Some(project.as_str()) {
                return;
            }
            if let Ok(list) = r.and_then(|v| {
                serde_json::from_value::<precept_ui_core::operator::HandoffList>(v)
                    .map_err(|_| "Unavailable")
            }) {
                m.handoff_list = Some((project.clone(), list.handoffs));
                m.handoff_list_epoch = Some(epoch);
            }
        },
    );
}

/// The project's saved handoffs as hairline rows: pressing one opens it.
pub(crate) fn saved(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    let entries = m
        .handoff_list
        .as_ref()
        .filter(|(p, _)| m.selected_project.as_deref() == Some(p.as_str()))
        .map(|(_, l)| l.clone());
    let heading = section(model, m.word(Msg::SavedHandoffs));
    let Some(entries) = entries else {
        return heading.into_element();
    };
    if entries.is_empty() {
        return heading
            .child(
                text(m.word(Msg::SavedHandoffsNone))
                    .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            )
            .into_element();
    }
    let mut rows = list(model).test_id("handoff.list");
    for h in entries {
        let task = h.task_id.clone();
        let spoken = m
            .word(Msg::OpenHandoffNamed)
            .replace("{task}", &sanitize(&h.task_id, 120));
        let current = m.queried_task == h.task_id;
        let when = relative_rfc3339(m.locale, &h.updated_at);
        let branch = sanitize(&h.branch, 60);
        let mut r = list_row(model)
            .compact()
            .spoken(move || spoken.clone().into())
            .on_press(move || {
                let task = task.clone();
                model.update(|m| m.task_id = task);
                crate::reconnect(model);
            })
            .child(
                text(sanitize(&h.task_id, 120))
                    .font_weight(FontWeight::SEMIBOLD)
                    .flex_shrink_0(),
            )
            .child(
                text(sanitize(&h.objective, 200))
                    .flex_1()
                    .min_w(px(160.0))
                    .truncate(),
            )
            .trailing(
                view()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .child(
                        text(branch)
                            .font_family(ui::fonts::UI_MONO)
                            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    )
                    .child(time_label(model, when)),
            );
        if current {
            r = r.selected(|| true);
        }
        rows = rows.row(r);
    }
    heading.child(rows).into_element()
}

pub(crate) fn handoff(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    let p = m.project().expect("ready project");
    let mut body = view()
        .w_full()
        .max_w(px(ui::scale::layout::CONTENT_WIDE))
        .flex_shrink_0()
        .gap_6();
    let Some(h) = p.handoff.as_ref().filter(|h| h.task_id == m.queried_task) else {
        let mut lines = m.visible_lines().into_iter();
        let first_line = lines.next().unwrap_or_default();
        let rest_line = lines.collect::<Vec<_>>().join(" · ");
        return body
            .child(
                ui::surface(model)
                    .child(
                        ui::empty(model, m.word(Msg::ResumeSummary))
                            .icon(ui::icons::section_path(precept_ui_core::Section::Handoff))
                            .description(if rest_line.is_empty() {
                                first_line.clone()
                            } else {
                                rest_line.clone()
                            })
                            .action(
                                ui::button(model, "")
                                    .test_id("handoff.open-sessions")
                                    .label_fn(move || {
                                        model.get().word(Msg::SessionsDestination).into()
                                    })
                                    .variant(ui::ButtonVariant::Ghost)
                                    .size(ui::ButtonSize::Small)
                                    .on_press(move || {
                                        shell::go(model, shell::Destination::Sessions)
                                    }),
                            ),
                    )
                    .child(
                        text(if rest_line.is_empty() {
                            String::new()
                        } else {
                            first_line
                        })
                        .style_when(move || rest_line.is_empty(), |s| s.hidden())
                        .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                    ),
            )
            .child(saved(model));
    };
    let caption = |s: String| {
        text(s)
            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
            .text_color(move || palette(model).muted)
    };
    // The task: what it is for and what comes next (honestly stamped as historical).
    let task_title = m
        .word(Msg::HandoffTask)
        .replace("{task}", &sanitize(&h.task_id, 120))
        .replace("{project}", &sanitize(&m.display_name(&p.name), 64));
    body = body.child(
        section(model, task_title)
            .trailing(
                ui::badge(model, m.word(Msg::EarlierNotCurrent)).variant(ui::BadgeVariant::Neutral),
            )
            .child(
                list_surface(model).p_4().child(
                    ui::properties(model)
                        .row(m.word(Msg::Objective), sanitize(&h.objective, 1200))
                        .row(m.word(Msg::NextAction), sanitize(&h.next_action, 1200)),
                ),
            ),
    );
    // What may have changed since: the daemon's warnings in the operator's
    // language, and a short fingerprint.
    let mut warnings_list = list(model);
    for w in h.resume_warnings.iter().take(8) {
        warnings_list = warnings_list.row(
            list_row(model)
                .compact()
                .align_start()
                .child(
                    view()
                        .pt_0p5()
                        .text_color(move || palette(model).warning)
                        .child(ui::icon::glyph(ui::icons::ALERT, ui::scale::icon::SM)),
                )
                .child(
                    text(precept_ui_core::presentation::warning(m.locale, w))
                        .flex_1()
                        .min_w_0(),
                ),
        );
    }
    let fingerprint = h
        .current_repository
        .get("worktree_fingerprint")
        .and_then(|v| v.as_str())
        .map(|f| format!("{}…", f.chars().take(12).collect::<String>()))
        .unwrap_or_else(|| m.word(Msg::FingerprintUnavailable).to_owned());
    let mut before_section = section(model, m.word(Msg::HandoffBefore));
    if !h.resume_warnings.is_empty() {
        before_section = before_section.child(warnings_list);
    }
    before_section = before_section.child(caption(format!(
        "{}: {}",
        m.word(Msg::Fingerprint),
        fingerprint
    )));
    body = body.child(before_section);

    // The checks recorded with the handoff: name and result, as history.
    let mut checks_section = section(model, m.word(Msg::HandoffChecks))
        .child(caption(m.word(Msg::HandoffChecksHelp).into()));
    if h.validation.is_empty() {
        checks_section = checks_section.child(caption(m.word(Msg::HandoffChecksNone).into()));
    } else {
        let mut checks_list = list(model);
        for v in h.validation.iter().take(20) {
            let name = v
                .get("check")
                .and_then(|c| c.as_str())
                .map(|c| sanitize(c, 200))
                .unwrap_or_else(|| "—".to_owned());
            let status = v
                .get("status")
                .and_then(|s| s.as_str())
                .unwrap_or("?")
                .to_owned();
            // Recorded checks are agents' reports: the same badge as a
            // session's claims, so a reported pass never looks verified.
            checks_list = checks_list.row(
                list_row(model)
                    .compact()
                    .child(super::sessions::claim_badge(model, &m, &status, None))
                    .child(text(name).flex_1().min_w_0()),
            );
        }
        checks_section = checks_section.child(checks_list);
    }
    body.child(checks_section).child(saved(model))
}
