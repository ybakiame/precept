//! The Profile: one per daemon, shared by every project (application-wide).
//!
//! The daemon creates and selects its own Profile file at start. This page
//! shows where it is, or why the daemon serves none (a file of another
//! release, or one in an unsafe place); nothing here creates, selects or
//! replaces a Profile.
use crate::*;
use precept_ui_core::i18n::Msg;
use tokens::palette;
use ui::{ButtonSize, ButtonVariant, button, scale};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(key)).into()
}
fn caption(model: Signal<Model>, f: impl Fn(&Model) -> Option<Msg> + 'static) -> impl IntoElement {
    text(move || {
        let m = model.get();
        f(&m).map(|k| m.word(k)).unwrap_or_default()
    })
    .text_size(scale::text::sized(scale::text::CAPTION))
    .text_color(move || palette(model).muted)
}

/// A daemon request through the current connection, off the UI thread.
pub(crate) fn call(
    model: Signal<Model>,
    method: &'static str,
    params: serde_json::Value,
    done: impl FnOnce(Signal<Model>, &mut Model, Result<serde_json::Value, &'static str>) + 'static,
) {
    #[cfg(feature = "ipc")]
    {
        let inputs = precept_ui_client::native::Inputs::from_connection(&model.get().connection);
        crate::background().run(|| {
            spawn(async move {
                let result = blocking(move || inputs.and_then(|i| i.project_call(method, params)))
                    .await
                    .unwrap_or(Err("Unavailable"));
                model.update(|m| done(model, m, result));
            });
        });
    }
    #[cfg(not(feature = "ipc"))]
    {
        let _ = (method, params);
        model.update(|m| done(model, m, Err("Unavailable")));
    }
}

fn apply_info(m: &mut Model, info: precept_ui_core::operator::ProfileInfo) -> bool {
    let previous = m.profile_info.as_ref().map(|current| {
        (
            current.selected,
            current
                .binding
                .as_ref()
                .map(|binding| (&binding.profile_id, &binding.generation)),
        )
    });
    let current = (
        info.selected,
        info.binding
            .as_ref()
            .map(|binding| (&binding.profile_id, &binding.generation)),
    );
    let changed = previous != Some(current);
    if changed {
        m.profile_epoch = m
            .profile_epoch
            .checked_add(1)
            .expect("Profile epoch exhausted");
    }
    m.project_add.profile_selected = Some(info.selected);
    let upgrade = info.upgrade.clone();
    *m.profile_info = Some(info);
    m.sync_upgrade_status(upgrade);
    changed && m.live
}

/// Re-reads the Profile state everyone shows (Review summary, Workspaces gate).
pub(crate) fn read(model: Signal<Model>) {
    if !model.get_untracked().live {
        return;
    }
    let connection_epoch = model.get_untracked().connection_epoch;
    let mut read_epoch = 0;
    model.update(|m| {
        m.profile_read_epoch = m
            .profile_read_epoch
            .checked_add(1)
            .expect("Profile read epoch exhausted");
        read_epoch = m.profile_read_epoch;
    });
    call(
        model,
        "profile.info",
        serde_json::json!({}),
        move |model, m, r| {
            if m.connection_epoch != connection_epoch || m.profile_read_epoch != read_epoch {
                return;
            }
            let Ok(value) = r else { return };
            let Ok(info) = serde_json::from_value::<precept_ui_core::operator::ProfileInfo>(value)
            else {
                return;
            };
            if apply_info(m, info) {
                crate::background().run(|| {
                    spawn(async move { crate::load(model) });
                });
            }
        },
    );
}

/// Counts the suggestions waiting (personal, then the selected project's) for
/// the sidebar and Review scope tabs. Any refusal leaves the count unknown, never zero.
pub(crate) fn count(model: Signal<Model>) {
    if !model.get_untracked().live {
        model.update(|m| {
            m.review_count = None;
            m.review_count_personal = None;
            m.review_count_project = None;
        });
        return;
    }
    let suggested = |r: Result<serde_json::Value, &'static str>| {
        r.ok()
            .and_then(|v| serde_json::from_value::<precept_ui_core::operator::ReviewCount>(v).ok())
            .map(|c| c.suggested)
    };
    let epoch = model.get_untracked().epoch;
    call(
        model,
        "profile.review.count",
        serde_json::json!({ "scope": { "kind": "global" } }),
        move |model, m, r| {
            if m.epoch != epoch {
                return;
            }
            let Some(personal) = suggested(r) else {
                m.review_count = None;
                m.review_count_personal = None;
                m.review_count_project = None;
                return;
            };
            m.review_count_personal = Some(personal);
            let Some(project) = m.selected_project.clone() else {
                m.review_count_project = None;
                m.review_count = Some(personal);
                return;
            };
            m.review_count_project = None;
            m.review_count = Some(personal);
            // The project's count is read after this update returns: `call`
            // reads the model, which is not readable while it is updated.
            crate::background().run(|| {
                spawn(async move {
                    call(
                        model,
                        "profile.review.count",
                        serde_json::json!({ "scope": { "kind": "project", "name": project } }),
                        move |_, m, r| {
                            if m.epoch == epoch && m.selected_project.as_ref() == Some(&project) {
                                let proj = suggested(r);
                                m.review_count_project = proj;
                                m.review_count = proj.map(|p| p + personal);
                            }
                        },
                    );
                });
            });
        },
    );
}
/// Counts again when the target, project or the review workspace changes.
pub(crate) fn watch_count(model: Signal<Model>) {
    let key = computed(move || {
        let m = model.get();
        (
            m.live,
            m.epoch,
            m.selected_project.clone(),
            m.operator.open,
            // A committed decision or a re-read queue, never a keystroke.
            m.operator.receipt.as_ref().map(|r| r.commit_sequence),
            m.operator.queue_watermark,
        )
    });
    effect(move || {
        let _ = key.get();
        untracked(|| count(model));
    });
}

/// Selected state as last read (`None`: not read yet).
fn selected(m: &Model) -> Option<bool> {
    m.profile_info.as_ref().map(|i| i.selected)
}

/// Re-reads when a page that depends on the Profile becomes visible on a live
/// connection, and after every new snapshot read there (a read clears the
/// shared Profile state). Only these are tracked; the read itself is untracked.
pub(crate) fn watch(model: Signal<Model>) {
    let visible = computed(move || {
        let m = model.get();
        let shown = m.live
            && matches!(
                shell::current(&m),
                shell::Destination::RuntimeChecks
                    | shell::Destination::Dashboard
                    | shell::Destination::Onboarding
            );
        (shown, m.setup_tab, m.epoch)
    });
    effect(move || {
        if visible.get().0 {
            untracked(|| read(model));
        }
    });
}

/// Why the daemon serves no Profile, as a sentence.
fn failure(m: &Model) -> Msg {
    match m.profile_info.as_ref().and_then(|i| i.failure.as_deref()) {
        Some("profile_incompatible") => Msg::ProfileIncompatible,
        Some("profile_unsafe") => Msg::ProfileUnsafe,
        Some("profile_upgrade_failed") => Msg::ProfileUpgradeFailed,
        _ => Msg::ProfileUnopened,
    }
}
fn path(m: &Model) -> String {
    m.profile_info
        .as_ref()
        .and_then(|i| i.path.clone())
        .unwrap_or_default()
}

/// The Runtime checks Profile tab: offline guidance when disconnected, the
/// daemon's Profile file, or why it serves none.
pub(crate) fn section(model: Signal<Model>, show_next: bool) -> impl IntoElement {
    let file = move |unavailable: bool| {
        ui::list(model).row(
            ui::list_row(model)
                .child(
                    view()
                        .text_color(move || {
                            if unavailable {
                                palette(model).error
                            } else {
                                palette(model).success
                            }
                        })
                        .child(ui::icon::glyph(
                            if unavailable {
                                icons::ALERT
                            } else {
                                icons::CHECK
                            },
                            scale::icon::SM,
                        )),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(text(move || {
                            let m = model.get();
                            if unavailable {
                                m.word(failure(&m)).into()
                            } else {
                                m.word(Msg::ProfileInUse).to_owned()
                            }
                        }))
                        .child(
                            text(move || path(&model.get()))
                                .test_id(if unavailable {
                                    "profile.failed-path"
                                } else {
                                    "profile.path"
                                })
                                .text_size(scale::text::sized(scale::text::CAPTION))
                                .text_color(move || palette(model).muted),
                        ),
                )
                .trailing(
                    button(model, "")
                        .test_id(if unavailable {
                            "profile.copy-failed-path"
                        } else {
                            "profile.copy-path"
                        })
                        .label_fn(word(model, Msg::CopyProfilePath))
                        .size(ButtonSize::Small)
                        .on_press(move || {
                            drop(set_clipboard_text(path(&model.get())));
                            ui::notify(ui::Tone::Success, model.with(|m| m.word(Msg::CopiedShort)));
                        }),
                ),
        )
    };
    let current = view()
        .gap_4()
        .child(
            ui::section_fn(model, word(model, Msg::ProfileSection))
                .child(file(false))
                .child(caption(model, |_| Some(Msg::ProfileInUseHelp))),
        )
        .child(
            view()
                .items_start()
                .style_when(
                    move || model.get().upgrade_summary().is_none(),
                    |s| s.hidden(),
                )
                .accessibility_elements_hidden(move || model.get().upgrade_summary().is_none())
                .child(
                    button(model, "")
                        .test_id("profile.upgrade-summary")
                        .label_fn(word(model, Msg::UpgradeSummaryViewButton))
                        .size(ButtonSize::Small)
                        .on_press(move || model.update(|m| m.upgrade_summary_open = true)),
                ),
        )
        .child(
            view()
                .items_start()
                .style_when(
                    move || {
                        let m = model.get();
                        !show_next
                            || !super::setup::step_done(&m, precept_ui_core::SetupTab::Workspaces)
                    },
                    |s| s.hidden(),
                )
                .accessibility_elements_hidden(move || {
                    let m = model.get();
                    !show_next
                        || !super::setup::step_done(&m, precept_ui_core::SetupTab::Workspaces)
                })
                .child(
                    button(model, "")
                        .test_id("profile.next-workspaces")
                        .label_fn(word(model, Msg::NextStepWorkspaces))
                        .size(ButtonSize::Small)
                        .on_press(move || {
                            shell::go_setup(model, precept_ui_core::SetupTab::Workspaces)
                        }),
                ),
        );
    let unavailable = ui::section_fn(model, word(model, Msg::ProfileSection))
        .child(file(true))
        .child(caption(model, |m| {
            Some(match failure(m) {
                Msg::ProfileIncompatible => Msg::ProfileIncompatibleHelp,
                Msg::ProfileUpgradeFailed => Msg::ProfileUpgradeFailedHelp,
                _ => Msg::ProfileUnopenedHelp,
            })
        }))
        .child(
            view()
                .items_start()
                .style_when(
                    move || failure(&model.get()) != Msg::ProfileUpgradeFailed,
                    |s| s.hidden(),
                )
                .accessibility_elements_hidden(move || {
                    failure(&model.get()) != Msg::ProfileUpgradeFailed
                })
                .child(
                    button(model, "")
                        .test_id("profile.upgrade-retry")
                        .label_fn(move || {
                            let m = model.get();
                            m.word(if m.upgrade_retrying {
                                Msg::UpgradeFailureRetrying
                            } else {
                                Msg::UpgradeFailureRetry
                            })
                            .into()
                        })
                        .size(ButtonSize::Small)
                        .variant(ButtonVariant::Primary)
                        .disabled(move || model.get().upgrade_retrying)
                        .on_press(move || super::upgrade::retry_upgrade(model)),
                ),
        );
    let offline = dynamic(move || {
        let m = model.get();
        ui::empty(model, m.word(Msg::ProfileOfflineTitle))
            .icon(icons::PROFILE)
            .description(m.word(Msg::ProfileOfflineBody))
            .action(
                button(model, "")
                    .test_id("profile.go-connection")
                    .label_fn(word(model, Msg::GoToConnection))
                    .variant(if show_next {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Default
                    })
                    .on_press(move || {
                        shell::go_setup(model, precept_ui_core::SetupTab::Connection)
                    }),
            )
            .into_element()
    });
    view()
        .max_w(px(scale::layout::SETUP))
        .child(
            view()
                .style_when(move || model.get().live, |s| s.hidden())
                .child(offline),
        )
        .child(
            view()
                .style_when(
                    move || !model.get().live || selected(&model.get()) != Some(false),
                    |s| s.hidden(),
                )
                .child(unavailable),
        )
        .child(
            view()
                .style_when(
                    move || !model.get().live || selected(&model.get()) != Some(true),
                    |s| s.hidden(),
                )
                .child(current),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use precept_ui_core::operator::{Binding, ProfileInfo};

    fn info(selected: bool, profile: char, generation: char) -> ProfileInfo {
        ProfileInfo {
            selected,
            binding: Some(Binding {
                profile_id: profile.to_string().repeat(32),
                generation: generation.to_string().repeat(32),
                owner_epoch: 1,
            }),
            ..Default::default()
        }
    }

    #[test]
    fn profile_transitions_reload_one_snapshot_and_repeated_reads_do_not() {
        let mut model = Model::fixture();
        model.live = true;
        *model.profile_info = Some(info(true, 'a', 'b'));
        let epoch = model.profile_epoch;

        assert!(apply_info(&mut model, info(false, 'a', 'b')));
        assert_eq!(model.profile_epoch, epoch + 1);
        assert_eq!(model.project_add.profile_selected, Some(false));

        let epoch = model.profile_epoch;
        assert!(!apply_info(&mut model, info(false, 'a', 'b')));
        assert_eq!(model.profile_epoch, epoch);

        assert!(apply_info(&mut model, info(true, 'a', 'c')));
        assert_eq!(model.profile_epoch, epoch + 1);
        assert!(apply_info(&mut model, info(true, 'd', 'c')));
        assert_eq!(model.profile_epoch, epoch + 2);
    }

    #[test]
    fn an_offline_profile_transition_never_requests_a_snapshot() {
        let mut model = Model::fixture();
        model.live = false;
        *model.profile_info = Some(info(false, 'a', 'b'));
        let epoch = model.profile_epoch;

        assert!(!apply_info(&mut model, info(true, 'a', 'b')));
        assert_eq!(model.profile_epoch, epoch + 1);
    }
}
