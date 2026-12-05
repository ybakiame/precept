//! Connection: pick where the daemon runs, check it, connect.
//!
//! WSL (Windows): choose a detected distribution; a read-only check runs inside
//! it (`precept-bridge --discover`) and reports systemd, the packaged user unit,
//! the daemon and the Profile. This computer uses the platform's conventional
//! runtime and an explicit Start action: the systemd user unit on Linux when it is
//! installed, otherwise the `preceptd` beside the Desktop (always so on Windows
//! and macOS). A missing or incompatible WSL
//! daemon also offers an explicit install/update through the verified release archive.
//! The manual fields stay available
//! under Advanced for a non-standard install. The applied choice is saved privately
//! for the next launch. No shell, TCP or credential crosses any boundary.
use crate::*;
use precept_ui_core::{
    DistributionNote, Probe,
    connection::{Connection, DaemonStatus, Discovery, Target, discovery_status, wsl_status},
    i18n::Msg,
};
use tokens::palette;
use ui::{BadgeVariant, ButtonSize, ButtonVariant, button, field, input, radio_group, scale, tabs};

/// Applies the draft (if valid), reads through it and saves it for the next launch.
pub(crate) fn apply(model: Signal<Model>) {
    let mut apply = false;
    model.update(|m| apply = m.apply_connection());
    if !apply {
        return;
    }
    #[cfg(feature = "ipc")]
    {
        let connection = model.get().connection.clone();
        spawn(async move {
            // Leaving WSL closes its bridge (never the WSL daemon); off the UI thread.
            if connection.target != Target::Wsl {
                let _ = blocking(precept_ui_client::bridge::close_active).await;
            }
            // Unit tests never write the developer's settings.
            #[cfg(not(test))]
            {
                let saved = blocking(move || precept_ui_client::settings::save(&connection))
                    .await
                    .unwrap_or(Err(precept_ui_client::settings::UNAVAILABLE));
                model.update(|m| m.save_failure = saved.err());
            }
        });
    }
    load(model);
}

/// Lists WSL distributions (read-only `wsl.exe --list --quiet`).
fn list_distributions(model: Signal<Model>) {
    #[cfg(feature = "ipc")]
    spawn(async move {
        let listed = blocking(precept_ui_client::discover::wsl_distributions)
            .await
            .unwrap_or(Err(wsl_status::HOST_UNAVAILABLE));
        model.update(|m| m.distributions = Some(listed));
    });
    #[cfg(not(feature = "ipc"))]
    model.update(|m| m.distributions = Some(Err(wsl_status::HOST_UNAVAILABLE)));
}

/// Runs the check for the draft's target, or the explicit daemon start.
fn check(model: Signal<Model>, start: bool) {
    let mut epoch = 0;
    model.update(|m| epoch = m.begin_probe(start));
    let draft = model.get().connection_draft.clone();
    #[cfg(feature = "ipc")]
    crate::background().run(|| {
        // Starting rebuilds the dynamic result region and its Start button;
        // the probe must outlive that region rather than be cancelled with it.
        spawn(async move {
            let started = std::time::Instant::now();
            let result = blocking(move || probe(&draft, start))
                .await
                .unwrap_or(Err(wsl_status::LAUNCH_FAILED));
            let elapsed_ms = started.elapsed().as_millis() as u64;
            let mut resume = false;
            model.update(|m| {
                m.finish_probe(epoch, result);
                m.record_probe_duration(epoch, elapsed_ms);
                resume = start && m.started_connection_in_use();
            });
            // The daemon of the connection in use now runs: read again, so
            // the app comes back without a Connect step or a restart.
            if resume {
                crate::reconnect(model);
            }
        });
    });
    #[cfg(not(feature = "ipc"))]
    {
        let _ = (draft, start);
        model.update(|m| m.finish_probe(epoch, Err(wsl_status::HOST_UNAVAILABLE)));
    }
}

#[cfg(feature = "ipc")]
fn probe(draft: &Connection, start: bool) -> Result<Discovery, &'static str> {
    use precept_ui_client::discover;
    let helper = if draft.helper.is_empty() {
        discover::DEFAULT_HELPER
    } else {
        draft.helper.as_str()
    };
    match draft.target {
        Target::Wsl if start => {
            discover::wsl_start_daemon(&draft.distribution, &draft.user, helper)
        }
        Target::Wsl => discover::wsl_discover(&draft.distribution, helper),
        #[cfg(any(unix, target_os = "windows"))]
        Target::Local if start => discover::start_local(),
        #[cfg(any(unix, target_os = "windows"))]
        Target::Local => Ok(discover::local()),
        _ => Err(wsl_status::HOST_UNAVAILABLE),
    }
}

#[cfg(feature = "ipc")]
fn install(model: Signal<Model>) {
    let mut epoch = 0;
    model.update(|m| epoch = m.begin_probe(true));
    let draft = model.get().connection_draft.clone();
    let user = draft.user.clone();
    crate::background().run(|| {
        spawn(async move {
            let result = blocking(move || {
                precept_ui_client::discover::wsl_install_update(&draft.distribution, &draft.user)
            })
            .await
            .unwrap_or(Err(wsl_status::INSTALL_FAILED));
            let installed = result.is_ok();
            if installed {
                let helper = precept_ui_client::discover::user_helper(&user);
                model.update(|m| m.connection_draft.helper = helper);
            }
            model.update(|m| m.finish_probe(epoch, result));
            // The installer closed the old bridge; read again through the new
            // one when this is the connection in use, so every page comes back
            // on the installed release without the operator restarting.
            let m = model.get_untracked();
            if installed
                && m.live
                && m.connection.target == Target::Wsl
                && m.connection.distribution == m.connection_draft.distribution
            {
                crate::reconnect(model);
            }
        });
    });
}

#[cfg(not(feature = "ipc"))]
fn install(_: Signal<Model>) {}

/// Whether this platform can check its target automatically.
fn discoverable(target: Target) -> bool {
    match target {
        Target::Wsl => cfg!(target_os = "windows"),
        Target::Local => cfg!(all(any(unix, target_os = "windows"), feature = "ipc")),
        Target::Synthetic => false,
    }
}

fn select(model: Signal<Model>, target: Target, distribution: Option<&str>) {
    model.update(|m| m.select_target(target, distribution));
    let m = model.get();
    let ready = match target {
        Target::Wsl => !m.connection_draft.distribution.is_empty(),
        Target::Local => true,
        Target::Synthetic => false,
    };
    if discoverable(target) && ready {
        check(model, false);
    }
    if target == Target::Wsl && m.distributions.is_none() && cfg!(target_os = "windows") {
        list_distributions(model);
    }
}

/// Opens the page: lists distributions and re-checks a remembered selection.
pub(crate) fn opened(model: Signal<Model>) {
    let m = model.get();
    if m.connection_draft.target == Target::Wsl && m.distributions.is_none() {
        list_distributions(model);
    }
    if m.probe == Probe::Idle
        && discoverable(m.connection_draft.target)
        && (m.connection_draft.target != Target::Wsl || !m.connection_draft.distribution.is_empty())
    {
        check(model, false);
    }
}

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.get().word(key).into()
}

/// Work in flight, said and shown: a turning spinner beside "Checking…".
fn checking(model: Signal<Model>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .text_color(move || palette(model).muted)
        .child(ui::icon::spinner(scale::icon::SM))
        .child(caption(model, |_| Some(Msg::Checking)))
}

fn caption(
    model: Signal<Model>,
    key: impl Fn(&Model) -> Option<Msg> + 'static,
) -> impl IntoElement {
    text(move || {
        let m = model.get();
        key(&m).map(|k| m.word(k)).unwrap_or_default()
    })
    .text_size(scale::text::sized(scale::text::CAPTION))
    .text_color(move || palette(model).muted)
}

/// The Connection tab. Its target choices and checks are hairline lists;
/// manual coordinates stay behind one shared disclosure.
pub(crate) fn connection(model: Signal<Model>, show_next: bool) -> impl IntoElement {
    let advanced_open = signal(model.get_untracked().connection_advanced);
    let mut targets = tabs(model);
    if cfg!(target_os = "windows") {
        targets = targets.add_fn_id(
            "connection.target.wsl",
            word(model, Msg::WslTarget),
            move || model.get().connection_draft.target == Target::Wsl,
            move || select(model, Target::Wsl, None),
        );
    }
    targets = targets
        .add_fn_id(
            "connection.target.local",
            word(model, Msg::LocalTarget),
            move || model.get().connection_draft.target == Target::Local,
            move || select(model, Target::Local, None),
        )
        .add_fn_id(
            "connection.target.synthetic",
            word(model, Msg::SyntheticTarget),
            move || model.get().connection_draft.target == Target::Synthetic,
            move || select(model, Target::Synthetic, None),
        );
    let target = computed(move || model.get().connection_draft.target);
    view()
        .w_full()
        .gap_6()
        .max_w(px(scale::layout::SETUP))
        .child(
            ui::section_fn(model, word(model, Msg::ConnectionTargetSection))
                .trailing(targets)
                .child(dynamic(move || {
                    let target = target.get();
                    untracked(|| target_body(model, target, show_next))
                })),
        )
        .child(dynamic(move || {
            let target = target.get();
            if target == Target::Synthetic {
                return crate::ui::nothing();
            }
            untracked(|| runtime_checks_body(model, target, show_next, advanced_open))
        }))
        .child(
            view()
                .gap_1()
                .style_when(
                    move || {
                        let m = model.get();
                        !m.connection_invalid && m.save_failure.is_none()
                    },
                    |s| s.hidden(),
                )
                .child(
                    text(move || {
                        if model.get().connection_invalid {
                            model.get().word(Msg::ConnectionInvalid)
                        } else {
                            ""
                        }
                    })
                    .style_when(move || !model.get().connection_invalid, |s| s.hidden())
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).error),
                )
                .child(
                    text(move || {
                        if model.get().save_failure.is_some() {
                            model.get().word(Msg::SaveFailed)
                        } else {
                            ""
                        }
                    })
                    .style_when(move || model.get().save_failure.is_none(), |s| s.hidden())
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).error),
                ),
        )
        .child(
            view()
                .items_start()
                .style_when(
                    move || {
                        let m = model.get();
                        !show_next
                            || !(super::setup::step_done(&m, precept_ui_core::SetupTab::Connection)
                                && !super::setup::step_done(&m, precept_ui_core::SetupTab::Profile))
                    },
                    |s| s.hidden(),
                )
                .accessibility_elements_hidden(move || {
                    let m = model.get();
                    !show_next
                        || !(super::setup::step_done(&m, precept_ui_core::SetupTab::Connection)
                            && !super::setup::step_done(&m, precept_ui_core::SetupTab::Profile))
                })
                .child(
                    button(model, "")
                        .test_id("connection.next-profile")
                        .label_fn(word(model, Msg::NextStepProfile))
                        .size(ButtonSize::Small)
                        .on_press(move || {
                            shell::go_setup(model, precept_ui_core::SetupTab::Profile)
                        }),
                ),
        )
}

fn target_body(model: Signal<Model>, target: Target, show_next: bool) -> AnyElement {
    match target {
        Target::Synthetic => view()
            .gap_4()
            .items_start()
            .child(caption(model, |_| Some(Msg::DemoHelp)))
            .child(
                button(model, "")
                    .test_id("connection.use-demo")
                    .label_fn(word(model, Msg::UseDemo))
                    .variant(if show_next {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Default
                    })
                    .on_press(move || apply(model)),
            )
            .into_element(),
        Target::Wsl => distributions(model).into_element(),
        Target::Local if !discoverable(target) => {
            caption(model, |_| Some(Msg::LocalManual)).into_element()
        }
        Target::Local => crate::ui::nothing(),
    }
}

fn runtime_checks_body(
    model: Signal<Model>,
    target: Target,
    show_next: bool,
    advanced_open: Signal<bool>,
) -> AnyElement {
    let mut section = view().gap_4();
    if discoverable(target) {
        section = section.child(checks(model, advanced_open));
    } else {
        section = section.child(
            view()
                .flex_row()
                .justify_end()
                .child(advanced_toggle(model, advanced_open)),
        );
    }
    section
        .child(advanced_panel(model, target, advanced_open))
        .child(actions(model, show_next))
        .into_element()
}

fn rescan_button(model: Signal<Model>) -> impl IntoElement {
    button(model, "")
        .test_id("connection.rescan")
        .label_fn(word(model, Msg::Rescan))
        .size(ButtonSize::Small)
        .on_press(move || {
            model.update(|m| {
                m.distributions = None;
                m.distribution_notes.clear();
            });
            list_distributions(model);
        })
}

fn distribution_detail(m: &Model, name: &str, index: usize) -> SharedString {
    match m.distribution_notes.get(name) {
        Some(DistributionNote::Daemon(version)) if !version.is_empty() => m
            .word(Msg::DistributionDaemon)
            .replace("{version}", version)
            .into(),
        Some(DistributionNote::NoDaemon) => m.word(Msg::DistributionNoDaemon).into(),
        _ if index == 0 => m.word(Msg::DistributionDefault).into(),
        _ => SharedString::default(),
    }
}

fn distributions(model: Signal<Model>) -> impl IntoElement {
    let listed = computed(move || model.get().distributions.clone());
    dynamic(move || match &listed.get() {
        None => ui::list(model)
            .row(ui::list_row(model).child(checking(model)))
            .into_element(),
        Some(Err(reason)) => {
            let reason = *reason;
            ui::list(model)
                .row(
                    ui::list_row(model)
                        .child(ui::status_dot(model, || ui::Status::Down))
                        .child(
                            view()
                                .flex_1()
                                .min_w_0()
                                .child(caption(model, move |_| wsl_status::message(reason))),
                        )
                        .trailing(rescan_button(model)),
                )
                .into_element()
        }
        Some(Ok(names)) if names.is_empty() => ui::list(model)
            .row(
                ui::list_row(model)
                    .child(
                        view()
                            .flex_1()
                            .min_w_0()
                            .child(caption(model, |_| Some(Msg::NoDistributions))),
                    )
                    .trailing(rescan_button(model)),
            )
            .into_element(),
        Some(Ok(names)) => {
            let mut group = radio_group(model, word(model, Msg::DistributionList)).listed();
            for (index, name) in names.iter().cloned().enumerate() {
                let chosen = name.clone();
                let visible = name.clone();
                let detail_name = name.clone();
                let checked = name.clone();
                group = group.option_fn_id_detail(
                    "connection.distribution",
                    move || visible.clone().into(),
                    move || distribution_detail(&model.get(), &detail_name, index),
                    move || model.get().connection_draft.distribution == checked,
                    move || select(model, Target::Wsl, Some(&chosen)),
                );
            }
            group.into_element()
        }
    })
}

fn install_action(model: Signal<Model>, show: bool) -> Option<AnyElement> {
    show.then(|| {
        button(model, "")
            .test_id("connection.install-daemon")
            .label_fn(word(model, Msg::InstallUpdateDaemon))
            .variant(ButtonVariant::Default)
            .loading(move || matches!(model.get().probe, Probe::Starting))
            .on_press(move || install(model))
            .into_element()
    })
}

/// One check: name, state badge, optional hint and optional action, on fixed lanes.
fn row(
    model: Signal<Model>,
    name: Msg,
    state: Msg,
    variant: BadgeVariant,
    hint: Option<Msg>,
    action: Option<AnyElement>,
) -> AnyElement {
    let state = model.get_untracked().word(state);
    labeled_row(model, name, state.to_string(), variant, hint, action)
}

/// A check whose state is a literal (a version), not a localized word.
fn labeled_row(
    model: Signal<Model>,
    name: Msg,
    state: String,
    variant: BadgeVariant,
    hint: Option<Msg>,
    action: Option<AnyElement>,
) -> AnyElement {
    let status = match variant {
        BadgeVariant::Success => ui::Status::Ok,
        BadgeVariant::Warning => ui::Status::Warning,
        BadgeVariant::Danger => ui::Status::Down,
        BadgeVariant::Neutral | BadgeVariant::Info => ui::Status::Idle,
    };
    let state_color = match variant {
        BadgeVariant::Success => palette(model).success,
        BadgeVariant::Warning => palette(model).warning,
        BadgeVariant::Danger => palette(model).error,
        BadgeVariant::Neutral | BadgeVariant::Info => palette(model).muted,
    };
    let mut label = view().flex_1().min_w_0().gap_0p5().child(
        text(move || model.get().word(name))
            .text_size(scale::text::sized(scale::text::BODY))
            .text_color(move || palette(model).text),
    );
    if let Some(hint) = hint {
        label = label.child(caption(model, move |_| Some(hint)));
    }
    let mut row = ui::list_row(model).child(label).trailing(
        view()
            .flex_row()
            .items_center()
            .gap_1p5()
            .child(if variant == BadgeVariant::Success {
                view()
                    .text_color(move || palette(model).success)
                    .child(ui::icon::glyph(icons::CHECK, scale::icon::SM))
                    .into_element()
            } else {
                ui::status_dot(model, move || status).into_element()
            })
            .child(
                text(state)
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .font_weight(if variant == BadgeVariant::Success {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(move || state_color),
            ),
    );
    if let Some(action) = action {
        row = row.trailing(action);
    }
    row.into_element()
}

fn advanced_toggle(model: Signal<Model>, open: Signal<bool>) -> impl IntoElement {
    button(model, "")
        .test_id("connection.advanced")
        .label_fn(word(model, Msg::AdvancedFields))
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Small)
        .expanded(move || Some(open.get()))
        .selected(move || open.get())
        .on_press(move || {
            let next = !open.get();
            open.set(next);
            model.update(|m| m.connection_advanced = next);
        })
}

fn checks(model: Signal<Model>, advanced_open: Signal<bool>) -> impl IntoElement {
    let state = computed(move || {
        let m = model.get();
        let unchosen =
            m.connection_draft.target == Target::Wsl && m.connection_draft.distribution.is_empty();
        // The probe is a snapshot; a Profile selected since it ran (observed
        // by the live `profile.info` read) must not still read "None selected".
        let selected = m.profile_info.as_ref().map(|i| i.selected);
        let remembered = m.profile_info.as_ref().is_some_and(|i| i.remembered);
        let answer_ms = m.probe_duration_ms.or_else(|| {
            (m.live && m.connection == m.connection_draft)
                .then_some(m.last_duration_ms)
                .flatten()
        });
        let installable = m.connection_draft.target == Target::Wsl
            && match &m.probe {
                Probe::Failed(reason) => [
                    discovery_status::NO_UNIT,
                    discovery_status::NO_EXECUTABLE,
                    discovery_status::INVALID_REPORT,
                    wsl_status::HELPER_MISSING,
                    wsl_status::HELPER_INCOMPATIBLE,
                ]
                .contains(reason),
                Probe::Found(discovery) => discovery.needs_install(),
                _ => false,
            };
        (
            m.probe.clone(),
            unchosen,
            selected,
            remembered,
            answer_ms,
            installable,
            m.locale,
        )
    });
    let rows = dynamic(move || {
        let (probe, unchosen, selected, remembered, answer_ms, installable, _) = state.get();
        let reveal = ui::motion::reveal();
        if let Probe::Found(d) = &probe {
            return view()
                .bind_motion(&reveal)
                .child(found(
                    model,
                    d,
                    selected,
                    remembered,
                    answer_ms,
                    install_action(model, installable),
                ))
                .into_element();
        }
        let mut list = ui::list(model);
        list = match &probe {
            Probe::Idle if unchosen => list.row(
                ui::list_row(model)
                    .child(ui::status_dot(model, || ui::Status::Idle))
                    .child(caption(model, |_| Some(Msg::ChooseDistribution))),
            ),
            Probe::Idle | Probe::Checking => list.row(ui::list_row(model).child(checking(model))),
            Probe::Starting => list.row(
                ui::list_row(model)
                    .child(ui::status_dot(model, || ui::Status::Busy))
                    .child(caption(model, |_| Some(Msg::StartingDaemon))),
            ),
            Probe::Failed(reason) => {
                let reason = *reason;
                list.row(
                    ui::list_row(model)
                        .child(ui::status_dot(model, || ui::Status::Down))
                        .child(caption(model, move |_| {
                            discovery_status::message(reason)
                                .or_else(|| wsl_status::message(reason))
                        })),
                )
            }
            Probe::Found(_) => unreachable!(),
        };
        if let Some(action) = install_action(model, installable) {
            list = list.row(ui::list_row(model).child(action));
        }
        view().bind_motion(&reveal).child(list).into_element()
    });
    let busy = move || matches!(model.get().probe, Probe::Checking | Probe::Starting);
    ui::section_fn(model, word(model, Msg::Checks))
        .trailing(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(
                    button(model, "")
                        .test_id("connection.check-again")
                        .label_fn(word(model, Msg::CheckAgain))
                        .size(ButtonSize::Small)
                        .loading(busy)
                        .disabled(move || {
                            let m = model.get();
                            m.connection_draft.target == Target::Wsl
                                && m.connection_draft.distribution.is_empty()
                        })
                        .on_press(move || check(model, false)),
                )
                .child(advanced_toggle(model, advanced_open)),
        )
        .child(rows)
}

fn found(
    model: Signal<Model>,
    d: &Discovery,
    observed: Option<bool>,
    remembered: bool,
    answer_ms: Option<u64>,
    install: Option<AnyElement>,
) -> AnyElement {
    use BadgeVariant::{Danger, Neutral, Success, Warning};
    let m = model.get_untracked();
    // A local daemon runs as the `preceptd` beside the Desktop on Windows and
    // macOS, and on Linux when no systemd unit is installed but the executable
    // is there (a portable or source install): no systemd rows then.
    let local = m.connection_draft.target == Target::Local;
    let systemd_unit = d.systemd && d.unit_installed;
    let executable_mode = local
        && (cfg!(any(target_os = "windows", target_os = "macos"))
            || (d.executable && !systemd_unit));
    let executable_present = if cfg!(target_os = "windows") {
        d.unit_installed
    } else {
        d.executable
    };
    let wsl_target = m.connection_draft.target == Target::Wsl;
    let systemd = (!executable_mode).then(|| {
        if d.systemd {
            row(
                model,
                Msg::CheckSystemd,
                Msg::StateEnabled,
                Success,
                None,
                None,
            )
        } else {
            row(
                model,
                Msg::CheckSystemd,
                Msg::StateDisabled,
                Danger,
                Some(Msg::HintSystemd),
                None,
            )
        }
    });
    let service_name = if executable_mode {
        Msg::CheckDaemonExecutable
    } else {
        Msg::CheckService
    };
    let installed = if executable_mode {
        executable_present
    } else {
        d.unit_installed
    };
    let service = if installed {
        let label = if d.release.is_empty() {
            m.word(Msg::StateInstalled).to_owned()
        } else {
            format!("{} · v{}", m.word(Msg::StateInstalled), d.release)
        };
        let outdated = wsl_target && !d.current();
        labeled_row(
            model,
            service_name,
            label,
            if outdated { Warning } else { Success },
            outdated.then_some(Msg::HintReleaseOutdated),
            None,
        )
    } else {
        row(
            model,
            service_name,
            Msg::StateMissing,
            Warning,
            Some(if executable_mode {
                Msg::HintDaemonExecutable
            } else {
                Msg::HintService
            }),
            None,
        )
    };
    let startable = if executable_mode {
        executable_present
    } else {
        systemd_unit
    };
    let daemon = match d.daemon {
        DaemonStatus::Ready { .. } => {
            let label = match answer_ms {
                Some(ms) => m
                    .word(Msg::StateAnsweringMs)
                    .replace("{ms}", &ms.to_string()),
                None => m.word(Msg::StateAnswering).to_owned(),
            };
            labeled_row(model, Msg::CheckDaemon, label, Success, None, None)
        }
        DaemonStatus::Refused => row(
            model,
            Msg::CheckDaemon,
            Msg::StateRefused,
            Danger,
            Some(Msg::HintRefused),
            None,
        ),
        DaemonStatus::NotRunning => row(
            model,
            Msg::CheckDaemon,
            Msg::StateStopped,
            Warning,
            startable.then_some(if executable_mode {
                Msg::HintStoppedLocal
            } else {
                Msg::HintStopped
            }),
            startable.then(|| {
                button(model, "")
                    .test_id("connection.start-daemon")
                    .label_fn(word(model, Msg::StartDaemon))
                    .size(ButtonSize::Small)
                    .on_press(move || check(model, true))
                    .into_element()
            }),
        ),
    };
    let observed_daemon = match d.daemon {
        DaemonStatus::Ready { profile_selected } => DaemonStatus::Ready {
            profile_selected: observed.unwrap_or(profile_selected),
        },
        other => other,
    };
    let profile = match observed_daemon {
        DaemonStatus::Ready {
            profile_selected: true,
        } => row(
            model,
            Msg::CheckProfile,
            if remembered {
                Msg::StateSelectedAtStart
            } else {
                Msg::StateSelected
            },
            Success,
            None,
            None,
        ),
        DaemonStatus::Ready {
            profile_selected: false,
        } => row(
            model,
            Msg::CheckProfile,
            Msg::StateUnselected,
            Neutral,
            Some(Msg::HintProfile),
            Some(
                button(model, "")
                    .test_id("connection.go-profile")
                    .label_fn(word(model, Msg::GoToProfile))
                    .size(ButtonSize::Small)
                    .on_press(move || shell::go_setup(model, precept_ui_core::SetupTab::Profile))
                    .into_element(),
            ),
        ),
        // Without a daemon answer the Profile is not observed, not "none".
        _ => row(
            model,
            Msg::CheckProfile,
            Msg::StateUnknown,
            Neutral,
            None,
            None,
        ),
    };
    let mut list = ui::list(model);
    if let Some(row) = systemd {
        list = list.row(row);
    }
    list = list.row(service).row(daemon).row(profile);
    if let Some(action) = install {
        list = list.row(ui::list_row(model).child(action));
    }
    list.into_element()
}

fn actions(model: Signal<Model>, show_next: bool) -> impl IntoElement {
    let target_ready = move || {
        let m = model.get();
        !discoverable(m.connection_draft.target)
            || m.connection_advanced
            || matches!(m.probe, Probe::Found(_))
    };
    let busy = move || matches!(model.get().probe, Probe::Checking | Probe::Starting);
    let applied = move || {
        let m = model.get();
        m.live && m.connection == m.connection_draft && m.phase != Phase::Unavailable
    };
    // When already connected with these exact settings, Check again in the
    // Checks header covers re-probing; Connect shows for an unapplied draft,
    // or while the connection in use cannot be read.
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .style_when(applied, |s| s.hidden())
        .accessibility_elements_hidden(applied)
        .child(
            button(model, "")
                .test_id("connection.connect")
                .label_fn(word(model, Msg::Connect))
                .variant(if show_next {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Default
                })
                .disabled(move || !target_ready() || busy())
                .on_press(move || apply(model)),
        )
}

fn advanced_fields(model: Signal<Model>, target: Target) -> impl IntoElement {
    let edit = |id: &'static str,
                get: fn(&Connection) -> &String,
                set: fn(&mut Connection, String),
                key: Msg| {
        field(
            model,
            word(model, key),
            input(model, "")
                .test_id(id)
                .label_fn(word(model, key))
                .value(move || get(&model.get().connection_draft).clone())
                .invalid(move || model.get().connection_invalid)
                .on_submit(move |_: &str| apply(model))
                .on_change(move |v: &str| {
                    let value: String = v.chars().take(1024).collect();
                    model.update(|m| m.edit_draft(|draft| set(draft, value)))
                }),
        )
    };
    let fields = view().gap_4();
    match target {
        Target::Wsl => fields
            .child(view().items_start().child(rescan_button(model)))
            .child(edit(
                "connection.owner",
                |c| &c.user,
                |c, v| c.user = v,
                Msg::Owner,
            ))
            .child(edit(
                "connection.helper",
                |c| &c.helper,
                |c, v| c.helper = v,
                Msg::Helper,
            ))
            .child(edit(
                "connection.wsl-runtime",
                |c| &c.wsl_runtime,
                |c, v| c.wsl_runtime = v,
                Msg::WslRuntime,
            ))
            .child(edit(
                "connection.wsl-endpoint",
                |c| &c.wsl_endpoint,
                |c, v| c.wsl_endpoint = v,
                Msg::WslEndpoint,
            )),
        _ => fields
            .child(edit(
                "connection.runtime",
                |c| &c.runtime,
                |c, v| c.runtime = v,
                Msg::Runtime,
            ))
            .child(edit(
                "connection.endpoint",
                |c| &c.endpoint,
                |c, v| c.endpoint = v,
                Msg::Endpoint,
            )),
    }
}

/// The manual coordinates (and WSL distribution re-detection). Opened from
/// the "Advanced" toggle beside Checks; edits change the draft until Connect.
fn advanced_panel(model: Signal<Model>, target: Target, open: Signal<bool>) -> impl IntoElement {
    dynamic(move || {
        if !open.get() {
            return crate::ui::nothing();
        }
        let reveal = ui::motion::reveal();
        view()
            .bind_motion(&reveal)
            .child(ui::surface(model).child(advanced_fields(model, target)))
            .into_element()
    })
}
