//! Startup 0.6 -> 0.7 Profile upgrade views: full-window loading screen with
//! step checklist, one-time dismissible upgrade summary (also reachable from the
//! Profile tab), and failure screen preserving the untouched original path.
use crate::*;
use precept_ui_core::{
    i18n::Msg,
    operator::{UpgradeStatus, UpgradeStep, UpgradeSummary},
};
use tokens::palette;
use ui::{ButtonSize, ButtonVariant, button, icons, scale};

const STEPS: [UpgradeStep; 4] = [
    UpgradeStep::Inspecting,
    UpgradeStep::CopyingRules,
    UpgradeStep::Verifying,
    UpgradeStep::RegisteringProjects,
];

/// Whether the startup upgrade loading screen replaces the workspace shell.
pub(crate) fn blocking_loading(m: &Model) -> bool {
    m.upgrade_in_progress()
}

/// Whether the startup upgrade failure screen replaces the workspace shell.
pub(crate) fn blocking_failure(m: &Model) -> bool {
    m.upgrade_failed_blocking()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refresh {
    None,
    Snapshot,
    ProfileAndSnapshot,
}

#[derive(Default)]
struct WatchState {
    active: bool,
    completed_at: Option<String>,
}

impl WatchState {
    fn observe(&mut self, active: bool, completed_at: Option<String>) -> Refresh {
        let previous = std::mem::replace(&mut self.active, active);
        let new_completion = completed_at.is_some() && self.completed_at != completed_at;
        self.completed_at = completed_at;
        if previous && !active {
            Refresh::ProfileAndSnapshot
        } else if !previous && !active && new_completion {
            Refresh::Snapshot
        } else {
            Refresh::None
        }
    }
}

/// Polls `profile.info` while the daemon reports an in-progress upgrade and
/// refreshes once it finishes, including a completion first seen after the fact.
pub(crate) fn watch(model: Signal<Model>) {
    let state = computed(move || {
        let m = model.get();
        (
            m.upgrade_in_progress(),
            m.upgrade_summary()
                .map(|summary| summary.completed_at.clone()),
        )
    });
    let observed = std::rc::Rc::new(std::cell::RefCell::new(WatchState::default()));
    effect(move || {
        let (now, completed_at) = state.get();
        let refresh = observed.borrow_mut().observe(now, completed_at);
        untracked(|| {
            #[cfg(all(feature = "ipc", not(test)))]
            match refresh {
                Refresh::None => {}
                Refresh::Snapshot => crate::load(model),
                Refresh::ProfileAndSnapshot => {
                    super::profile::read(model);
                    crate::load(model);
                }
            }
            #[cfg(any(not(feature = "ipc"), test))]
            let _ = refresh;
        });
        #[cfg(all(feature = "ipc", not(test)))]
        if now {
            let epoch = model.get_untracked().connection_epoch;
            crate::background().run(|| {
                spawn(async move {
                    loop {
                        timer(std::time::Duration::from_millis(300)).await;
                        let m = model.get_untracked();
                        if !m.live || m.connection_epoch != epoch || !m.upgrade_in_progress() {
                            break;
                        }
                        super::profile::read(model);
                    }
                });
            });
        }
    });
}

fn step_index(step: UpgradeStep) -> usize {
    STEPS.iter().position(|s| *s == step).unwrap_or(0)
}

fn step_label(step: UpgradeStep) -> Msg {
    match step {
        UpgradeStep::Inspecting => Msg::UpgradeStepInspecting,
        UpgradeStep::CopyingRules => Msg::UpgradeStepCopyingRules,
        UpgradeStep::Verifying => Msg::UpgradeStepVerifying,
        UpgradeStep::RegisteringProjects => Msg::UpgradeStepRegisteringProjects,
    }
}

fn failure_reason_msg(reason: &str) -> Msg {
    match reason {
        "source_invalid" => Msg::UpgradeReasonSourceInvalid,
        "unsafe_path" => Msg::UpgradeReasonUnsafePath,
        "storage_full" => Msg::UpgradeReasonStorageFull,
        "verification_failed" => Msg::UpgradeReasonVerificationFailed,
        "busy" => Msg::UpgradeReasonBusy,
        "conflict" => Msg::UpgradeReasonConflict,
        "not_found" => Msg::UpgradeReasonNotFound,
        _ => Msg::UpgradeReasonIoFailure,
    }
}

fn unregistered_reason_msg(reason: &str) -> Msg {
    match reason {
        "not_found" => Msg::UpgradeProjectReasonMissing,
        "not_git_root" => Msg::UpgradeProjectReasonNotGit,
        "outside_home" => Msg::UpgradeProjectReasonOutsideHome,
        "not_absolute" | "not_directory" | "no_home" | "is_home" | "system_path"
        | "other_filesystem" | "not_owner" | "overlaps_daemon" | "overlaps_profile"
        | "overlaps_project" => Msg::UpgradeProjectReasonUnsafe,
        "conflict" => Msg::UpgradeProjectReasonConflict,
        "capacity" => Msg::UpgradeProjectReasonCapacity,
        _ => Msg::UpgradeProjectReasonOther,
    }
}

/// Triggers `profile.upgrade.retry` on the daemon, then reloads Profile and snapshot state.
pub(crate) fn retry_upgrade(model: Signal<Model>) {
    model.update(|m| m.upgrade_retrying = true);
    super::profile::call(
        model,
        "profile.upgrade.retry",
        serde_json::json!({}),
        move |model, m, result| {
            let ok = result.is_ok();
            if !ok {
                m.upgrade_retrying = false;
            }
            let _ = result;
            crate::background().run(|| {
                spawn(async move {
                    super::profile::read(model);
                    if ok {
                        crate::load(model);
                    }
                });
            });
        },
    );
}

fn shell_chrome(model: Signal<Model>, content: AnyElement) -> AnyElement {
    view()
        .flex_1()
        .bg(move || tokens::canvas(model))
        .text_color(move || palette(model).text)
        .text_size(scale::text::sized(scale::text::BODY))
        .font_family(crate::ui::fonts::UI_SANS)
        .child(
            view()
                .h(px(44.0))
                .px_4()
                .flex_row()
                .items_center()
                .justify_end()
                .child(view().flex_1().h_full().window_drag(true))
                .child(crate::shell::chrome::window_buttons(model)),
        )
        .child(
            scroll().flex_1().child(
                view()
                    .flex_shrink_0()
                    .w_full()
                    .items_center()
                    .px_6()
                    .py_8()
                    .child(
                        view()
                            .w_full()
                            .max_w(px(scale::layout::SETUP))
                            .child(content),
                    ),
            ),
        )
        .child(
            view()
                .absolute()
                .bottom_0()
                .right_0()
                .child(crate::shell::chrome::grip(model)),
        )
        .child(ui::toaster(model))
        .into_element()
}

/// Full-window startup loading screen while a 0.6 -> 0.7 upgrade is running.
pub(crate) fn loading_page(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || model.with(|m| (m.upgrade_status.clone(), m.locale)));
    let body = dynamic(move || {
        let (status, _) = state.get();
        let m = model.get_untracked();
        let (from_release, step, completed_steps, total_steps) = match &status {
            Some(UpgradeStatus::Upgrading {
                from_release,
                step,
                completed_steps,
                total_steps,
            }) => (
                from_release.as_str(),
                *step,
                (*completed_steps as usize).min(STEPS.len()),
                (*total_steps as usize).max(STEPS.len()),
            ),
            _ => ("0.6", UpgradeStep::Inspecting, 0, STEPS.len()),
        };
        let active_idx = step_index(step);
        let current_step = (active_idx + 1).min(total_steps);
        let done_segments = completed_steps;
        let doing_segments = usize::from(done_segments < total_steps);
        let todo_segments = total_steps.saturating_sub(done_segments + doing_segments);

        let mut rows = ui::list(model);
        for (idx, candidate) in STEPS.iter().enumerate() {
            let is_done = idx < completed_steps;
            let is_active = !is_done && idx == active_idx;
            let indicator = if is_done {
                view()
                    .text_color(move || palette(model).success)
                    .child(ui::icon::glyph(icons::CHECK, scale::icon::SM))
                    .into_element()
            } else if is_active {
                view()
                    .text_color(move || palette(model).primary)
                    .child(ui::icon::glyph(icons::CHEVRON_RIGHT, scale::icon::SM))
                    .into_element()
            } else {
                view()
                    .size(px(scale::disc::DOT))
                    .rounded(px(scale::radius::PILL))
                    .bg(move || palette(model).muted)
                    .into_element()
            };
            rows = rows.row(
                ui::list_row(model).child(indicator).child(
                    text(m.word(step_label(*candidate)))
                        .font_weight(if is_active {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(move || {
                            if is_done || is_active {
                                palette(model).text
                            } else {
                                palette(model).muted
                            }
                        }),
                ),
            );
        }

        ui::surface(model)
            .child(
                view()
                    .p_6()
                    .gap_5()
                    .child(
                        view()
                            .test_id("upgrade.loading")
                            .flex_row()
                            .items_start()
                            .gap_4()
                            .child(
                                view()
                                    .size(px(scale::disc::LG))
                                    .flex_shrink_0()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(scale::radius::PILL))
                                    .bg(move || {
                                        palette(model).primary.opacity(ui::tokens::tint::REST)
                                    })
                                    .text_color(move || palette(model).primary)
                                    .child(ui::icon::glyph(icons::BRAND, scale::icon::XL)),
                            )
                            .child(
                                view()
                                    .flex_1()
                                    .gap_1()
                                    .child(
                                        text(
                                            m.word(Msg::UpgradeLoadingTitle)
                                                .replace("{from}", from_release),
                                        )
                                        .role(AccessibilityRole::Header)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(scale::text::sized(scale::text::TITLE)),
                                    )
                                    .child(
                                        text(m.word(Msg::UpgradeLoadingBody))
                                            .text_color(move || palette(model).muted),
                                    ),
                            ),
                    )
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(ui::progress_bar(
                                model,
                                done_segments,
                                doing_segments,
                                todo_segments,
                            ))
                            .child(
                                text(
                                    m.word(Msg::UpgradeLoadingStepOf)
                                        .replace("{current}", &current_step.to_string())
                                        .replace("{total}", &total_steps.to_string()),
                                )
                                .test_id("upgrade.loading.progress")
                                .text_size(scale::text::sized(scale::text::CAPTION))
                                .text_color(move || palette(model).muted),
                            ),
                    )
                    .child(rows),
            )
            .into_element()
    });
    shell_chrome(model, body.into_element())
}

/// Full-window failure screen when a 0.6 -> 0.7 upgrade fails; original stays untouched.
pub(crate) fn failure_page(model: Signal<Model>) -> impl IntoElement {
    let failure_state = computed(move || model.with(|m| (m.upgrade_status.clone(), m.locale)));
    let copy_path = move || match &model.get_untracked().upgrade_status {
        Some(UpgradeStatus::Failed { original_path, .. }) => original_path.clone(),
        _ => String::new(),
    };
    let header_and_path = dynamic(move || {
        let (status, _) = failure_state.get();
        let m = model.get_untracked();
        let (from_release, reason, original_path) = match &status {
            Some(UpgradeStatus::Failed {
                from_release,
                reason,
                original_path,
            }) => (
                from_release.as_str(),
                reason.as_str(),
                original_path.clone(),
            ),
            _ => ("0.6", "io_failure", String::new()),
        };

        view()
            .gap_5()
            .child(
                view()
                    .test_id("upgrade.failed")
                    .flex_row()
                    .items_start()
                    .gap_4()
                    .child(
                        view()
                            .size(px(scale::disc::LG))
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .rounded(px(scale::radius::PILL))
                            .bg(move || palette(model).error.opacity(ui::tokens::tint::REST))
                            .text_color(move || palette(model).error)
                            .child(ui::icon::glyph(icons::ALERT, scale::icon::XL)),
                    )
                    .child(
                        view()
                            .flex_1()
                            .gap_1()
                            .child(
                                text(
                                    m.word(Msg::UpgradeFailureTitle)
                                        .replace("{from}", from_release),
                                )
                                .role(AccessibilityRole::Header)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(scale::text::sized(scale::text::TITLE)),
                            )
                            .child(
                                text(m.word(failure_reason_msg(reason)))
                                    .test_id("upgrade.failed.reason")
                                    .text_color(move || palette(model).muted),
                            ),
                    ),
            )
            .child(
                ui::list(model).row(
                    ui::list_row(model)
                        .child(
                            view()
                                .flex_1()
                                .min_w_0()
                                .gap_0p5()
                                .child(
                                    text(m.word(Msg::UpgradeFailureUntouched))
                                        .text_size(scale::text::sized(scale::text::CAPTION))
                                        .text_color(move || palette(model).muted),
                                )
                                .child(
                                    text(original_path)
                                        .test_id("upgrade.original-path")
                                        .font_family(crate::ui::fonts::UI_MONO)
                                        .text_size(scale::text::sized(scale::text::CAPTION)),
                                ),
                        )
                        .trailing(
                            button(model, "")
                                .test_id("upgrade.copy-original")
                                .label_fn(move || {
                                    model.with(|m| m.word(Msg::UpgradeSummaryCopyBackup)).into()
                                })
                                .size(ButtonSize::Small)
                                .on_press(move || {
                                    drop(set_clipboard_text(copy_path()));
                                    ui::notify(
                                        ui::Tone::Success,
                                        model.with(|m| m.word(Msg::CopiedShort)),
                                    );
                                }),
                        ),
                ),
            )
            .into_element()
    });
    let panel = ui::surface(model).child(
        view().p_6().gap_5().child(header_and_path).child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .child(
                    button(model, "")
                        .test_id("upgrade.retry")
                        .label_fn(move || {
                            let m = model.get();
                            m.word(if m.upgrade_retrying {
                                Msg::UpgradeFailureRetrying
                            } else {
                                Msg::UpgradeFailureRetry
                            })
                            .into()
                        })
                        .variant(ButtonVariant::Primary)
                        .disabled(move || model.get().upgrade_retrying)
                        .on_press(move || retry_upgrade(model)),
                )
                .child(
                    button(model, "")
                        .test_id("upgrade.open-diagnostics")
                        .label_fn(move || {
                            model
                                .with(|m| m.word(Msg::UpgradeFailureOpenDiagnostics))
                                .into()
                        })
                        .on_press(move || {
                            model.update(|m| m.upgrade_failure_dismissed = true);
                            shell::go(model, shell::Destination::Diagnostics);
                        }),
                ),
        ),
    );
    shell_chrome(model, panel.into_element())
}

fn summary_content(model: Signal<Model>, m: &Model, s: &UpgradeSummary) -> AnyElement {
    let projects_text = if s.projects_registered.is_empty() {
        m.word(Msg::UpgradeSummaryProjectsNone).to_owned()
    } else {
        s.projects_registered.join(", ")
    };
    let skipped_text = m
        .word(Msg::UpgradeSummarySkippedDetail)
        .replace("{deprecated}", &s.deprecated_skipped.to_string())
        .replace("{rejected}", &s.rejected_skipped.to_string())
        .replace("{handoffs}", &s.handoffs_skipped.to_string());
    let backup_label = if s.in_place {
        m.word(Msg::UpgradeSummaryBackup)
    } else {
        m.word(Msg::UpgradeSummarySourceKept)
    };
    let backup_path = s.backup_path.clone();
    let copy_path = backup_path.clone();

    let facts = ui::properties(model)
        .row(
            m.word(Msg::UpgradeSummaryConfirmed),
            s.confirmed_rules.to_string(),
        )
        .row(
            m.word(Msg::UpgradeSummaryDisabled),
            s.disabled_rules.to_string(),
        )
        .row(
            m.word(Msg::UpgradeSummarySuggested),
            s.suggested_rules.to_string(),
        )
        .row(m.word(Msg::UpgradeSummaryProjects), projects_text)
        .row(m.word(Msg::UpgradeSummarySkipped), skipped_text);

    let mut content = view()
        .test_id("upgrade.summary")
        .gap_3()
        .child(ui::surface(model).child(facts));

    if !s.projects_unregistered.is_empty() {
        let mut missing = ui::list(model);
        for item in &s.projects_unregistered {
            let reason = m.word(unregistered_reason_msg(&item.reason)).to_owned();
            missing = missing.row(
                ui::list_row(model)
                    .child(text(item.name.clone()).font_weight(FontWeight::MEDIUM))
                    .trailing(
                        text(reason)
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    ),
            );
        }
        content = content.child(
            view()
                .gap_1()
                .child(
                    text(m.word(Msg::UpgradeSummaryUnregistered))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .child(missing),
        );
    }

    content
        .child(
            ui::list(model).row(
                ui::list_row(model)
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .gap_0p5()
                            .child(
                                text(backup_label)
                                    .text_size(scale::text::sized(scale::text::CAPTION))
                                    .text_color(move || palette(model).muted),
                            )
                            .child(
                                text(backup_path)
                                    .test_id("upgrade.backup-path")
                                    .font_family(crate::ui::fonts::UI_MONO)
                                    .text_size(scale::text::sized(scale::text::CAPTION)),
                            ),
                    )
                    .trailing(
                        button(model, "")
                            .test_id("upgrade.copy-backup")
                            .label_fn(move || {
                                model.with(|m| m.word(Msg::UpgradeSummaryCopyBackup)).into()
                            })
                            .size(ButtonSize::Small)
                            .on_press(move || {
                                drop(set_clipboard_text(copy_path.clone()));
                                ui::notify(
                                    ui::Tone::Success,
                                    model.with(|m| m.word(Msg::CopiedShort)),
                                );
                            }),
                    ),
            ),
        )
        .into_element()
}

/// One-time dismissible summary of what arrived from the 0.6 Profile (also
/// reopenable from Runtime checks -> Profile).
pub(crate) fn summary_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::dialog(model, "")
        .size(ui::DialogSize::Large)
        .icon(icons::CHECK, ui::DialogTone::Accent)
        .title_fn(move || {
            let m = model.get();
            let from = m
                .upgrade_summary()
                .map(|s| s.from_release.as_str())
                .unwrap_or("0.6");
            m.word(Msg::UpgradeSummaryTitle)
                .replace("{from}", from)
                .into()
        })
        .description_fn(move || model.with(|m| m.word(Msg::UpgradeSummaryBody)).into())
        .content_fn(move || {
            let m = model.get();
            match m.upgrade_summary() {
                Some(summary) => summary_content(model, &m, summary),
                None => ui::nothing(),
            }
        })
        .cancel_fn(move || model.with(|m| m.word(Msg::CloseDialog)).into())
        .confirm_fn(move || model.with(|m| m.word(Msg::UpgradeSummaryDismiss)).into())
        .action_ids("upgrade.summary.close", "upgrade.summary.dismiss")
        .open(move || {
            let m = model.get();
            m.upgrade_summary_open && m.upgrade_summary().is_some()
        })
        .on_cancel(move || model.update(|m| m.dismiss_upgrade_summary()))
        .on_confirm(move || model.update(|m| m.dismiss_upgrade_summary()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use precept_ui_core::{
        i18n::Locale,
        operator::{ProfileInfo, UnregisteredProject},
    };

    fn sample_summary() -> UpgradeSummary {
        UpgradeSummary {
            from_release: "0.6".into(),
            completed_at: "2026-12-07T00:00:00Z".into(),
            confirmed_rules: 4,
            disabled_rules: 1,
            suggested_rules: 2,
            deprecated_skipped: 3,
            rejected_skipped: 1,
            handoffs_skipped: 2,
            projects_registered: vec!["alpha".into()],
            projects_unregistered: vec![UnregisteredProject {
                name: "gone-repo".into(),
                reason: "not_found".into(),
            }],
            backup_path: "/tmp/state/profile.sqlite3.0.6.bak".into(),
            in_place: true,
        }
    }

    fn ready_upgraded_model() -> Model {
        let mut model = Model::fixture();
        model.live = true;
        *model.profile_info = Some(ProfileInfo {
            selected: true,
            path: Some("/tmp/state/profile.sqlite3".into()),
            ..Default::default()
        });
        model.sync_upgrade_status(Some(UpgradeStatus::Completed {
            summary: sample_summary(),
        }));
        model
    }

    #[test]
    fn upgrading_to_completed_refreshes_profile_and_snapshot_once() {
        let mut state = WatchState::default();
        assert_eq!(state.observe(false, None), Refresh::None);
        assert_eq!(state.observe(true, None), Refresh::None);
        assert_eq!(
            state.observe(false, Some("2026-12-10T00:00:00Z".into())),
            Refresh::ProfileAndSnapshot
        );
        assert_eq!(
            state.observe(false, Some("2026-12-10T00:00:00Z".into())),
            Refresh::None
        );
    }

    #[test]
    fn completion_first_seen_after_the_fact_reloads_one_snapshot() {
        let mut state = WatchState::default();
        assert_eq!(
            state.observe(false, Some("2026-12-10T00:00:00Z".into())),
            Refresh::Snapshot
        );
        assert_eq!(
            state.observe(false, Some("2026-12-10T00:00:00Z".into())),
            Refresh::None
        );
        assert_eq!(
            state.observe(false, Some("2026-12-10T00:01:00Z".into())),
            Refresh::Snapshot
        );
        assert_eq!(state.observe(false, None), Refresh::None);
        assert_eq!(state.observe(false, None), Refresh::None);
    }

    #[component]
    fn UpgradingApp() -> impl IntoElement {
        let mut model = Model::loading();
        model.live = true;
        model.sync_upgrade_status(Some(UpgradeStatus::Upgrading {
            from_release: "0.6".into(),
            step: UpgradeStep::CopyingRules,
            completed_steps: 1,
            total_steps: 4,
        }));
        console(signal(model))
    }

    #[component]
    fn UpgradedSummaryApp() -> impl IntoElement {
        console(signal(ready_upgraded_model()))
    }

    #[component]
    fn FailedUpgradeApp() -> impl IntoElement {
        let mut model = Model::loading();
        model.live = true;
        *model.profile_info = Some(ProfileInfo {
            selected: false,
            path: Some("/tmp/state/profile.sqlite3".into()),
            failure: Some("profile_upgrade_failed".into()),
            ..Default::default()
        });
        model.sync_upgrade_status(Some(UpgradeStatus::Failed {
            from_release: "0.6".into(),
            reason: "source_invalid".into(),
            original_path: "/tmp/state/profile.sqlite3".into(),
        }));
        console(signal(model))
    }

    #[component]
    fn ChineseUpgradeApp() -> impl IntoElement {
        let mut model = Model::loading();
        model.live = true;
        model.locale = Locale::ZhCn;
        model.sync_upgrade_status(Some(UpgradeStatus::Upgrading {
            from_release: "0.6".into(),
            step: UpgradeStep::Verifying,
            completed_steps: 2,
            total_steps: 4,
        }));
        console(signal(model))
    }

    #[test]
    fn loading_screen_replaces_app_and_shows_steps() {
        let mut cfg = EngineConfig::new(Root::of::<UpgradingApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Upgrading your Precept data from 0.6…")
            .unwrap();
        assert!(app.screen().shows("Step 2 of 4"));
        assert!(app.screen().shows("Copying rules and decisions"));
        assert_eq!(app.screen().count("id:upgrade.loading").unwrap(), 1);
    }

    #[test]
    fn summary_opens_once_dismisses_and_reopens_from_profile_tab() {
        let mut cfg = EngineConfig::new(Root::of::<UpgradedSummaryApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Upgraded from Precept 0.6").unwrap();
        assert!(app.screen().shows("alpha"));
        assert!(app.screen().shows("gone-repo"));
        assert!(app.screen().shows("folder not found"));
        assert!(app.screen().shows("/tmp/state/profile.sqlite3.0.6.bak"));

        app.press("id:upgrade.summary.dismiss").unwrap();
        app.wait_until(
            "upgrade summary dismissed",
            std::time::Duration::from_secs(3),
            |s| !s.shows("Upgraded from Precept 0.6"),
        )
        .unwrap();

        app.press("id:nav.runtime-checks").unwrap();
        app.wait_for("id:nav.runtime-checks").unwrap();
        app.press("id:setup.profile").unwrap();
        app.wait_for("View 0.6 upgrade summary…").unwrap();
        app.press("id:profile.upgrade-summary").unwrap();
        app.wait_for("Upgraded from Precept 0.6").unwrap();
    }

    #[test]
    fn failure_screen_shows_reason_original_path_and_diagnostics_entry() {
        let mut cfg = EngineConfig::new(Root::of::<FailedUpgradeApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("Could not upgrade your Precept 0.6 data")
            .unwrap();
        assert!(app.screen().shows("/tmp/state/profile.sqlite3"));
        assert_eq!(app.screen().count("id:upgrade.retry").unwrap(), 1);
        assert_eq!(
            app.screen().count("id:upgrade.open-diagnostics").unwrap(),
            1
        );

        app.press("id:upgrade.open-diagnostics").unwrap();
        app.wait_until(
            "left failure view for diagnostics",
            std::time::Duration::from_secs(3),
            |s| !s.shows("Could not upgrade your Precept 0.6 data"),
        )
        .unwrap();
    }

    #[test]
    fn chinese_upgrade_screen_renders_localized_text() {
        let mut cfg = EngineConfig::new(Root::of::<ChineseUpgradeApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("正在从 Precept 0.6 升级数据…").unwrap();
        assert!(app.screen().shows("第 3 步，共 4 步"));
        assert!(app.screen().shows("校验升级后的配置文件"));
    }
}
