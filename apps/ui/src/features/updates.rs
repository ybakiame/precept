use crate::*;
use precept_ui_client::update::{DownloadedUpdate, Update, UpdateError};
use precept_ui_core::{
    i18n::Msg,
    operator::{
        Scope as RuleScope,
        export::{ExportImportReceipt, PendingExport, PendingExportRule, PendingProjectAction},
    },
    presentation::sanitize,
};
#[cfg(all(feature = "ipc", not(test)))]
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tokens::palette;
use ui::{ButtonVariant, button, scale, setting_row};

#[cfg_attr(test, allow(dead_code))]
#[derive(Clone, Debug)]
enum Phase {
    Idle,
    Checking,
    UpToDate,
    Available(Update),
    Downloading(Update, u64),
    Ready(DownloadedUpdate),
    Installing(DownloadedUpdate),
    Failed(UpdateError),
}

impl PartialEq for Phase {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Idle, Self::Idle)
            | (Self::Checking, Self::Checking)
            | (Self::UpToDate, Self::UpToDate) => true,
            (Self::Available(a), Self::Available(b)) => a.version() == b.version(),
            (Self::Downloading(a, received_a), Self::Downloading(b, received_b)) => {
                a.version() == b.version() && received_a == received_b
            }
            (Self::Ready(a), Self::Ready(b)) | (Self::Installing(a), Self::Installing(b)) => {
                a.version() == b.version()
            }
            (Self::Failed(a), Self::Failed(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PhaseTag {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    Ready,
    Installing,
    Failed,
}

impl Phase {
    fn tag(&self) -> PhaseTag {
        match self {
            Self::Idle => PhaseTag::Idle,
            Self::Checking => PhaseTag::Checking,
            Self::UpToDate => PhaseTag::UpToDate,
            Self::Available(_) => PhaseTag::Available,
            Self::Downloading(_, _) => PhaseTag::Downloading,
            Self::Ready(_) => PhaseTag::Ready,
            Self::Installing(_) => PhaseTag::Installing,
            Self::Failed(_) => PhaseTag::Failed,
        }
    }
}

fn busy(state: &Signal<Phase>) -> bool {
    matches!(
        state.get(),
        Phase::Checking | Phase::Downloading(_, _) | Phase::Installing(_)
    )
}

#[cfg(all(feature = "ipc", not(test)))]
fn check(state: Signal<Phase>) {
    state.set(Phase::Checking);
    crate::background().run(|| {
        spawn(async move {
            let result = blocking(precept_ui_client::update::check)
                .await
                .unwrap_or(Err(UpdateError::Network));
            state.set(match result {
                Ok(Some(update)) => Phase::Available(update),
                Ok(None) => Phase::UpToDate,
                Err(error) => Phase::Failed(error),
            });
        });
    });
}

#[cfg(any(not(feature = "ipc"), test))]
fn check(state: Signal<Phase>) {
    state.set(Phase::Failed(UpdateError::Unavailable));
}

#[cfg(all(feature = "ipc", not(test)))]
fn download(state: Signal<Phase>, update: Update) {
    state.set(Phase::Downloading(update.clone(), 0));
    let progress = Arc::new(AtomicU64::new(0));
    let worker_progress = progress.clone();
    let task = blocking(move || {
        precept_ui_client::update::download(&update, move |received| {
            worker_progress.store(received, Ordering::Relaxed);
        })
    });
    crate::background().run(|| {
        spawn(async move {
            while !task.is_finished() {
                let received = progress.load(Ordering::Relaxed);
                if let Phase::Downloading(update, _) = state.get_untracked() {
                    state.set(Phase::Downloading(update, received));
                }
                timer(std::time::Duration::from_millis(100)).await;
            }
            let result = task.await.unwrap_or(Err(UpdateError::Download));
            state.set(match result {
                Ok(update) => Phase::Ready(update),
                Err(error) => Phase::Failed(error),
            });
        });
    });
}

#[cfg(any(not(feature = "ipc"), test))]
fn download(state: Signal<Phase>, _: Update) {
    state.set(Phase::Failed(UpdateError::Unavailable));
}

#[cfg(all(feature = "ipc", not(test)))]
fn install(model: Signal<Model>, state: Signal<Phase>, update: DownloadedUpdate) {
    let inputs =
        match precept_ui_client::native::Inputs::from_connection(&model.get_untracked().connection)
        {
            Ok(inputs) => inputs,
            Err(_) => {
                state.set(Phase::Failed(UpdateError::ExportUnauthorized));
                return;
            }
        };
    state.set(Phase::Installing(update.clone()));
    crate::background().run(|| {
        spawn(async move {
            let result = blocking(move || precept_ui_client::update::install(&update, &inputs))
                .await
                .unwrap_or(Err(UpdateError::Install));
            match result {
                Ok(()) => nsh_core::element::desktop::restart(),
                Err(error) => {
                    state.set(Phase::Failed(error));
                }
            }
        });
    });
}

#[cfg(any(not(feature = "ipc"), test))]
fn install(_: Signal<Model>, state: Signal<Phase>, _: DownloadedUpdate) {
    state.set(Phase::Failed(UpdateError::Unavailable));
}

fn action(model: Signal<Model>, state: Signal<Phase>) -> impl IntoElement {
    button(model, "")
        .test_id("updates.action")
        .label_fn(move || {
            let key = match state.get() {
                Phase::Available(_) => Msg::DownloadUpdate,
                Phase::Ready(_) | Phase::Installing(_) => Msg::InstallRestart,
                _ => Msg::CheckForUpdates,
            };
            model.with(|m| m.word(key)).into()
        })
        .variant(ButtonVariant::Primary)
        .loading(move || busy(&state))
        .disabled(move || busy(&state))
        .on_press(move || match state.get_untracked() {
            Phase::Available(update) => download(state, update),
            Phase::Ready(update) => install(model, state, update),
            Phase::Idle
            | Phase::Checking
            | Phase::UpToDate
            | Phase::Downloading(_, _)
            | Phase::Installing(_)
            | Phase::Failed(_) => check(state),
        })
}

fn status(model: Signal<Model>, state: Signal<Phase>) -> impl IntoElement {
    text(move || {
        let m = model.get();
        match state.get() {
            Phase::Idle => String::new(),
            Phase::Checking => m.word(Msg::UpdateChecking).into(),
            Phase::UpToDate => m.word(Msg::UpdateUpToDate).into(),
            Phase::Available(update) => m
                .word(Msg::UpdateAvailable)
                .replace("{version}", update.version()),
            Phase::Downloading(update, received) => {
                let percent = update
                    .size()
                    .filter(|size| *size > 0)
                    .map(|size| received.min(size).saturating_mul(100) / size)
                    .unwrap_or_default();
                m.word(Msg::UpdateDownloading)
                    .replace("{percent}", &percent.to_string())
            }
            Phase::Ready(update) => m
                .word(Msg::UpdateReady)
                .replace("{version}", update.version()),
            Phase::Installing(_) => m.word(Msg::UpdateInstalling).into(),
            Phase::Failed(error) => m
                .word(match error {
                    UpdateError::Network => Msg::UpdateFailedNetwork,
                    // Only the daemon lookup reports a version mismatch.
                    UpdateError::Manifest
                    | UpdateError::DesktopOutdated
                    | UpdateError::DesktopAhead => Msg::UpdateFailedManifest,
                    UpdateError::Download => Msg::UpdateFailedDownload,
                    UpdateError::Install => Msg::UpdateFailedInstall,
                    UpdateError::UnsafeInstallation => Msg::UpdateFailedUnsafe,
                    UpdateError::Unavailable => Msg::UpdateUnavailable,
                    UpdateError::ExportUnsupported | UpdateError::ExportFailed => {
                        Msg::UpdateFailedExportFailed
                    }
                    UpdateError::ExportUnavailable => Msg::UpdateFailedExportUnavailable,
                    UpdateError::ExportUnauthorized => Msg::UpdateFailedExportUnauthorized,
                    UpdateError::ExportBusy => Msg::UpdateFailedExportBusy,
                })
                .into(),
        }
    })
    .text_size(scale::text::sized(scale::text::CAPTION))
    .text_color(move || {
        if matches!(state.get(), Phase::Failed(_)) {
            palette(model).error
        } else {
            palette(model).muted
        }
    })
}

pub(crate) fn provide_state() {
    provide_context(signal(Phase::Idle));
}

pub(crate) fn row(model: Signal<Model>, divided: bool) -> impl IntoElement {
    let state = use_context::<Signal<Phase>>().unwrap_or_else(|| signal(Phase::Idle));
    let tag = computed(move || state.get().tag());
    let reveal = ui::motion::reveal();
    let installed = format!(
        "v{} · {}",
        env!("CARGO_PKG_VERSION"),
        precept_ui_core::build_identity::Build::current().label()
    );
    let meta = view()
        .gap_2()
        .child(
            text(move || {
                model
                    .get()
                    .word(Msg::InstalledVersion)
                    .replace("{version}", &installed)
            })
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        )
        .child(dynamic(move || {
            let _ = tag.get();
            view()
                .bind_motion(&reveal)
                .child(status(model, state))
                .into_element()
        }));
    let controls = dynamic(move || {
        let _ = tag.get();
        view()
            .bind_motion(&reveal)
            .child(action(model, state))
            .into_element()
    });
    setting_row(
        model,
        move || model.with(|m| m.word(Msg::SoftwareUpdates)).into(),
        controls,
    )
    .extra(meta)
    .divided(divided)
}

/// Checks the daemon once per connection/Profile epoch for an older-version
/// pre-update Profile export when the current Profile is empty or upgraded.
pub(crate) fn read_pending_export(model: Signal<Model>) {
    let mut read = 0;
    let mut connection_epoch = 0;
    let mut profile_epoch = 0;
    let eligible = model.with_untracked(|m| {
        m.live
            && m.connection.target != precept_ui_core::connection::Target::Synthetic
            && m.profile_info.as_ref().is_some_and(|i| i.selected)
            && !m.upgrade_in_progress()
    });
    if !eligible {
        return;
    }
    model.update(|m| {
        m.update_export_read = m.update_export_read.wrapping_add(1);
        read = m.update_export_read;
        connection_epoch = m.connection_epoch;
        profile_epoch = m.profile_epoch;
    });
    super::profile::call(
        model,
        "profile.export.pending",
        serde_json::json!({}),
        move |_, m, result| {
            if m.connection_epoch != connection_epoch
                || m.profile_epoch != profile_epoch
                || m.update_export_read != read
            {
                return;
            }
            let Ok(value) = result else {
                return;
            };
            let pending = value
                .get("export")
                .filter(|value| !value.is_null())
                .and_then(|value| serde_json::from_value::<PendingExport>(value.clone()).ok());
            m.set_pending_export(pending);
        },
    );
}

/// Watches live Profile selection and queries `profile.export.pending`.
pub(crate) fn watch_pending_export(model: Signal<Model>) {
    let key = computed(move || {
        let m = model.get();
        (
            m.live && m.connection.target != precept_ui_core::connection::Target::Synthetic,
            m.connection_epoch,
            m.profile_epoch,
            m.profile_info.as_ref().is_some_and(|i| i.selected),
            m.upgrade_in_progress(),
        )
    });
    effect(move || {
        let (live, _, _, selected, upgrading) = key.get();
        if live && selected && !upgrading {
            untracked(|| read_pending_export(model));
        }
    });
}

fn offer_action_label(m: &Model, export: &PendingExport) -> String {
    let count = export.importable_count();
    let version = sanitize(&export.from_version, 32);
    if count == 1 {
        m.word(Msg::UpdateExportOfferActionOne)
            .replace("{version}", &version)
    } else {
        m.word(Msg::UpdateExportOfferActionMany)
            .replace("{n}", &count.to_string())
            .replace("{version}", &version)
    }
}

/// Dashboard card offering to import rules from an older-version pre-update export.
pub(crate) fn offer_card(model: Signal<Model>) -> impl IntoElement {
    let m = model.get();
    let Some(export) = m.update_export_offer() else {
        return ui::nothing();
    };
    let version = sanitize(&export.from_version, 32);
    let action_label = offer_action_label(&m, export);
    ui::surface(model)
        .child(
            view()
                .test_id("update-export.offer")
                .p_5()
                .gap_4()
                .child(
                    view()
                        .flex_row()
                        .items_start()
                        .gap_4()
                        .child(
                            view()
                                .size(px(ui::scale::disc::LG))
                                .flex_shrink_0()
                                .items_center()
                                .justify_center()
                                .rounded(px(ui::scale::radius::PILL))
                                .bg(move || palette(model).primary.opacity(ui::tokens::tint::REST))
                                .text_color(move || palette(model).primary)
                                .child(ui::icon::glyph(ui::icons::FILE, ui::scale::icon::XL)),
                        )
                        .child(
                            view()
                                .flex_1()
                                .gap_1()
                                .child(
                                    text(m.word(Msg::UpdateExportOfferTitle))
                                        .role(AccessibilityRole::Header)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(ui::scale::text::sized(
                                            ui::scale::text::SUBTITLE,
                                        )),
                                )
                                .child(
                                    text(
                                        m.word(Msg::UpdateExportOfferBody)
                                            .replace("{version}", &version),
                                    )
                                    .text_size(ui::scale::text::sized(ui::scale::text::BODY))
                                    .text_color(move || palette(model).muted),
                                ),
                        ),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_3()
                        .child(
                            button(model, action_label)
                                .test_id("update-export.open")
                                .variant(ButtonVariant::Primary)
                                .on_press(move || {
                                    model.update(|m| {
                                        m.update_export_error = None;
                                        m.update_export_open = true;
                                    })
                                }),
                        )
                        .child(
                            button(model, "")
                                .test_id("update-export.dismiss")
                                .label_fn(move || {
                                    model.with(|m| m.word(Msg::UpdateExportNotNow)).into()
                                })
                                .on_press(move || model.update(|m| m.dismiss_update_export())),
                        ),
                ),
        )
        .into_element()
}

fn export_rule_row(model: Signal<Model>, index: usize, rule: &PendingExportRule) -> AnyElement {
    let m = model.get_untracked();
    let file_index = rule.file_index;
    let key = rule.key.clone();
    let exists = rule.exists;
    let first: String = rule
        .value
        .lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .chars()
        .take(100)
        .collect();
    let scope_label = match &rule.scope {
        RuleScope::Global => m.word(Msg::ImportPersonal).to_owned(),
        RuleScope::Project { name } => m
            .word(Msg::UpdateExportScopeProject)
            .replace("{name}", &sanitize(name, 64)),
    };
    let status_label = if rule.status == "confirmed" {
        m.word(Msg::UpdateExportRuleConfirmed)
    } else {
        m.word(Msg::UpdateExportRuleSuggested)
    };
    view()
        .flex_row()
        .items_start()
        .gap_2()
        .py_1p5()
        .style_when(move || index > 0, |s| s.border_t_1())
        .border_color(move || palette(model).hairline)
        .child(ui::checkbox(
            model,
            move || {
                model
                    .get()
                    .word(Msg::ImportPick)
                    .replace("{key}", &key)
                    .into()
            },
            move || model.get().update_export_picked.contains(&file_index),
            move || exists || model.get().update_export_busy,
            move |_| model.update(|m| m.toggle_update_export_rule(file_index)),
        ))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(text(sanitize(&rule.key, 120)).font_weight(FontWeight::MEDIUM))
                        .child(ui::badge(model, status_label).variant(ui::BadgeVariant::Neutral))
                        .child(ui::badge(model, scope_label).variant(ui::BadgeVariant::Neutral))
                        .child(if exists {
                            ui::badge(model, m.word(Msg::ImportExists))
                                .variant(ui::BadgeVariant::Success)
                                .into_element()
                        } else {
                            ui::nothing()
                        }),
                )
                .child(
                    text(sanitize(&first, 100))
                        .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        )
        .into_element()
}

fn submit_export_import(model: Signal<Model>) {
    let m = model.get_untracked();
    if m.update_export_busy || m.update_export_picked.is_empty() {
        return;
    }
    let Some(export) = m.update_export_offer().cloned() else {
        return;
    };
    #[cfg(feature = "ipc")]
    let op_id = match precept_ui_client::operator::operation_id() {
        Ok(id) => id,
        Err(_) => {
            model.update(|m| m.update_export_error = Some("Unavailable".into()));
            return;
        }
    };
    #[cfg(not(feature = "ipc"))]
    let op_id = String::from("offline");
    let selected = m.update_export_picked.clone();
    let expected_epoch = m.connection_epoch;
    let expected_profile = m.profile_epoch;
    let file = export.file.clone();
    let binding = export.binding.clone();
    model.update(|m| {
        m.update_export_busy = true;
        m.update_export_error = None;
    });
    super::profile::call(
        model,
        "profile.export.import",
        serde_json::json!({
            "file": file,
            "binding": binding,
            "operation_id": op_id,
            "selected_indexes": selected,
        }),
        move |model, m, result| {
            if m.connection_epoch != expected_epoch || m.profile_epoch != expected_profile {
                return;
            }
            m.update_export_busy = false;
            match result.and_then(|v| {
                serde_json::from_value::<ExportImportReceipt>(v).map_err(|_| "Unavailable")
            }) {
                Ok(receipt) => {
                    m.dismiss_update_export();
                    m.update_export = None;
                    m.update_export_picked.clear();
                    ui::notify(
                        ui::Tone::Success,
                        m.word(Msg::UpdateExportDone)
                            .replace("{confirmed}", &receipt.confirmed.to_string())
                            .replace("{suggested}", &receipt.suggested.to_string()),
                    );
                    crate::background().run(|| {
                        spawn(async move {
                            super::profile::read(model);
                            crate::load(model);
                        });
                    });
                }
                Err(code) => {
                    m.update_export_error = Some(code.into());
                }
            }
        },
    );
}

/// Preview dialog for importing rules and projects from a pre-update Profile export.
pub(crate) fn import_preview_dialog(model: Signal<Model>) -> impl IntoElement {
    let count = move || model.get().update_export_picked.len();
    ui::dialog(model, "")
        .size(ui::DialogSize::Large)
        .icon(ui::icons::FILE, ui::DialogTone::Accent)
        .title_fn(move || {
            let m = model.get();
            let version = m
                .update_export_offer()
                .map(|e| sanitize(&e.from_version, 32))
                .unwrap_or_default();
            m.word(Msg::UpdateExportDialogTitle)
                .replace("{version}", &version)
                .into()
        })
        .description_fn(move || model.with(|m| m.word(Msg::UpdateExportDialogBody)).into())
        .content_fn(move || {
            view()
                .w_full()
                .gap_3()
                .child(dynamic(move || {
                    let m = model.get();
                    let Some(export) = m.update_export_offer() else {
                        return ui::nothing();
                    };
                    let mut body = view().gap_3();
                    if !export.projects.is_empty() {
                        let mut project_rows = ui::list(model);
                        for p in &export.projects {
                            let badge = match p.action {
                                PendingProjectAction::Ready => {
                                    ui::badge(model, m.word(Msg::RuntimeProfileDetail))
                                        .variant(ui::BadgeVariant::Neutral)
                                }
                                PendingProjectAction::Register | PendingProjectAction::Add => {
                                    ui::badge(model, m.word(Msg::UpdateExportProjectRegister))
                                        .variant(ui::BadgeVariant::Success)
                                }
                                PendingProjectAction::Skip => {
                                    ui::badge(model, m.word(Msg::UpdateExportProjectSkipped))
                                        .variant(ui::BadgeVariant::Warning)
                                }
                            };
                            project_rows = project_rows.row(
                                ui::list_row(model)
                                    .child(
                                        text(sanitize(&p.name, 64)).font_weight(FontWeight::MEDIUM),
                                    )
                                    .trailing(badge),
                            );
                        }
                        body = body.child(
                            view()
                                .gap_1()
                                .child(
                                    text(m.word(Msg::UpdateExportProjectsHeading))
                                        .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                                        .text_color(move || palette(model).muted),
                                )
                                .child(project_rows),
                        );
                    }
                    let mut rules = view();
                    for (i, r) in export.rules.iter().enumerate() {
                        rules = rules.child(export_rule_row(model, i, r));
                    }
                    body = body.child(scroll().max_h(px(360.0)).child(rules));
                    if let Some(code) = m.update_export_error.as_deref() {
                        let msg = m
                            .word(Msg::UpdateExportError)
                            .replace("{error}", &m.failure_words(code));
                        body = body.child(
                            text(msg)
                                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                                .text_color(move || palette(model).error),
                        );
                    }
                    body.into_element()
                }))
                .into_element()
        })
        .cancel_fn(move || model.with(|m| m.word(Msg::Cancel)).into())
        .confirm_fn(move || {
            let m = model.get();
            let picked = count();
            if picked == 1 {
                m.word(Msg::UpdateExportConfirmOne).into()
            } else {
                m.word(Msg::UpdateExportConfirmMany)
                    .replace("{n}", &picked.to_string())
                    .into()
            }
        })
        .action_ids("update-export.cancel", "update-export.confirm")
        .confirm_disabled(move || {
            let m = model.get();
            count() == 0 || m.update_export_busy || m.update_export_offer().is_none()
        })
        .open(move || {
            let m = model.get();
            m.update_export_open && m.update_export_offer().is_some()
        })
        .on_cancel(move || {
            model.update(|m| {
                m.update_export_open = false;
                m.update_export_error = None;
            })
        })
        .on_confirm(move || submit_export_import(model))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};
    use precept_ui_core::{
        operator::{
            Binding, Origin, ProfileInfo, RuleOptions,
            export::{PendingExportProject, PendingExportRule, PendingProjectAction},
        },
        settings::Settings,
    };

    static CAPTURED_SETTINGS: std::sync::Mutex<Option<Settings>> = std::sync::Mutex::new(None);

    fn sample_pending_export() -> PendingExport {
        PendingExport {
            file: "profile-export-0.7.0-20261209T120000Z.json".into(),
            from_version: "0.7.0".into(),
            created_at: "2026-12-09T12:00:00Z".into(),
            binding: Binding {
                profile_id: "0".repeat(32),
                generation: "1".repeat(32),
                owner_epoch: 1,
            },
            projects: vec![PendingExportProject {
                name: "alpha".into(),
                action: PendingProjectAction::Add,
                reason: None,
            }],
            rules: vec![
                PendingExportRule {
                    file_index: 0,
                    scope: RuleScope::Global,
                    key: "personal-style".into(),
                    value: "Keep tests fast.".into(),
                    tags: vec!["testing".into()],
                    origin: Origin::Operator,
                    status: "confirmed".into(),
                    rule: RuleOptions::default(),
                    enabled: true,
                    exists: false,
                },
                PendingExportRule {
                    file_index: 1,
                    scope: RuleScope::Project {
                        name: "alpha".into(),
                    },
                    key: "project-lint".into(),
                    value: "Run clippy.".into(),
                    tags: vec!["style".into()],
                    origin: Origin::Operator,
                    status: "confirmed".into(),
                    rule: RuleOptions::default(),
                    enabled: true,
                    exists: false,
                },
            ],
            skipped: Vec::new(),
            truncated: false,
            total_importable: 2,
        }
    }

    fn connected_empty_model_with_export() -> Model {
        let mut model = Model::fixture();
        model.live = true;
        *model.profile_info = Some(ProfileInfo {
            selected: true,
            path: Some("/tmp/state/profile.sqlite3".into()),
            ..Default::default()
        });
        let snapshot = std::sync::Arc::make_mut(model.data.as_mut().unwrap());
        snapshot.projects.clear();
        snapshot.directory.clear();
        model.project_names.clear();
        model.phase = precept_ui_core::Phase::Empty;
        model.set_pending_export(Some(sample_pending_export()));
        model
    }

    #[component]
    fn OfferApp() -> impl IntoElement {
        let model = signal(connected_empty_model_with_export());
        effect(move || {
            let settings = model.with(Settings::of);
            *CAPTURED_SETTINGS.lock().unwrap() = Some(settings);
        });
        console(model)
    }

    #[test]
    fn offer_card_shows_for_pending_export_and_dismiss_persists_in_settings() {
        let mut cfg = EngineConfig::new(Root::of::<OfferApp>());
        cfg.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();

        app.wait_for("Import 2 rules from 0.7.0").unwrap();
        assert_eq!(app.screen().count("id:update-export.offer").unwrap(), 1);
        assert!(app.screen().shows("Not now"));

        // Opening the preview shows projects and rules.
        app.press("id:update-export.open").unwrap();
        app.wait_for("Import rules from Precept 0.7.0").unwrap();
        assert!(app.screen().shows("personal-style"));
        assert!(app.screen().shows("project-lint"));
        app.press("id:update-export.cancel").unwrap();
        app.wait_until("preview closed", std::time::Duration::from_secs(3), |s| {
            !s.shows("Import rules from Precept 0.7.0")
        })
        .unwrap();

        // Pressing "Not now" hides the offer and persists the dismissed filename.
        app.press("id:update-export.dismiss").unwrap();
        app.wait_until("offer dismissed", std::time::Duration::from_secs(3), |s| {
            !s.shows("Import 2 rules from 0.7.0")
        })
        .unwrap();

        let dir = precept_test_support::tempdir().unwrap();
        let settings_dir = dir.path().join("settings");
        let saved = CAPTURED_SETTINGS.lock().unwrap().clone().unwrap();
        assert_eq!(
            saved.update_export_dismissed.as_deref(),
            Some("profile-export-0.7.0-20261209T120000Z.json")
        );
        precept_ui_client::settings::save_settings_to(&settings_dir, &saved).unwrap();
        let reloaded = precept_ui_client::settings::load_settings_from(&settings_dir).unwrap();
        let mut restarted = connected_empty_model_with_export();
        reloaded.apply(&mut restarted, Default::default());
        assert!(restarted.update_export_offer().is_none());
    }
}
