//! Doctor: the checks of [`precept_ui_core::doctor`] for the selected
//! workspace, each with what it saw and a way to the page that fixes it.
//! Read-only: nothing here writes; Check again re-reads, Copy report copies
//! text without paths, values or credentials.
use super::{agents, memory, profile};
use crate::*;
use precept_ui_core::{
    SetupTab,
    doctor::{self, Check, Fix, Level},
    i18n::Msg,
};
use tokens::palette;
use ui::{
    ButtonSize, ButtonVariant, Status, button, list, list_row, properties, scale, section,
    section_fn, status_dot,
};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(key)).into()
}

fn status(level: Level) -> Status {
    match level {
        Level::Ok => Status::Ok,
        Level::Attention => Status::Attention,
        Level::Problem => Status::Down,
        Level::Off | Level::Unknown => Status::Idle,
    }
}

fn fix(model: Signal<Model>, to: Fix) {
    match to {
        Fix::Connection => shell::go_setup(model, SetupTab::Connection),
        Fix::Profile => shell::go_setup(model, SetupTab::Profile),
        Fix::Workspaces => shell::go_setup(model, SetupTab::Workspaces),
        Fix::ProjectAccess => shell::go(model, shell::Destination::ProjectAccess),
        Fix::Agents => shell::go(model, shell::Destination::Agents),
        Fix::Review => shell::go(model, shell::Destination::Review),
        Fix::Memory => {
            model.update(|m| {
                m.memory.filter.clear();
                m.memory.state_filter = precept_ui_core::memory::StateFilter::Disputed;
            });
            shell::go(model, shell::Destination::Memory);
        }
    }
}

/// Re-reads everything the checks use: the snapshot, the Profile, the review
/// count and the selected workspace's integrations, activity and memory.
fn recheck(model: Signal<Model>) {
    load(model);
    profile::read(model);
    profile::count(model);
    if let Some(name) = model.get().selected_project.clone() {
        agents::fetch(model, name.clone());
        memory::load(model, name);
    }
}

fn caption(model: Signal<Model>, label: impl Into<SharedString>) -> AnyElement {
    text(label.into())
        .text_size(scale::text::sized(scale::text::CAPTION))
        .text_color(move || palette(model).muted)
        .into_element()
}

fn row(model: Signal<Model>, m: &Model, c: Check) -> ui::ListRow {
    let title = c.heading(m);
    let level = c.level;
    let mut row = list_row(model)
        .compact()
        .child(text(title.clone()).font_weight(FontWeight::MEDIUM))
        .child(
            text(c.detail)
                .flex_1()
                .min_w_0()
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .trailing(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(status_dot(model, move || status(level)))
                .child(caption(model, m.word(doctor::level_word(level)))),
        );
    if let Some(to) = c.fix {
        let spoken = m.word(Msg::DoctorFixSpoken).replace("{name}", &title);
        row = row.trailing(
            button(model, "")
                .test_id(match to {
                    Fix::Connection => "doctor.connection.fix",
                    Fix::Profile => "doctor.profile.fix",
                    Fix::Workspaces => "doctor.workspaces.fix",
                    Fix::ProjectAccess => "doctor.project-access.fix",
                    Fix::Agents => "doctor.agents.fix",
                    Fix::Review => "doctor.review.fix",
                    Fix::Memory => "doctor.memory.fix",
                })
                .label_fn(word(model, Msg::DoctorFix))
                .spoken(move || spoken.clone().into())
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Ghost)
                .on_press(move || fix(model, to)),
        );
    }
    row
}

fn status_sentence(m: &Model, checks: &[Check]) -> String {
    use precept_ui_core::presentation::{now_ms, relative_time_ms};
    let (problems, attention) = doctor::tally(checks);
    let summary = if problems + attention == 0 {
        m.word(Msg::DoctorAllOk).to_owned()
    } else {
        m.word(Msg::DoctorSummary)
            .replace("{p}", &problems.to_string())
            .replace("{a}", &attention.to_string())
    };
    let target = shell::target_words(m);
    let state = if m.live && m.phase == Phase::Ready && m.wsl_reason().is_none() {
        m.word(Msg::DiagnosticsConnected)
            .replace("{target}", &target)
    } else {
        format!("{} · {target}", m.read_label())
    };
    let read = m.last_read_ms.map_or_else(
        || m.read_time(),
        |time| {
            let now = now_ms();
            let elapsed = now.saturating_sub(time);
            let age = if elapsed < 1000 {
                m.word(Msg::DiagnosticsMillisecondsAgo)
                    .replace("{n}", &elapsed.to_string())
            } else {
                relative_time_ms(m.locale, time, now).relative
            };
            m.word(Msg::DiagnosticsLastRead).replace("{time}", &age)
        },
    );
    format!("{state} · {read} · {summary}")
}

fn connection_details(model: Signal<Model>, m: &Model) -> AnyElement {
    let mut details = super::overview::daemon_properties(model, m);
    let runtime = if let Some((backend, renderer)) = crate::DESKTOP_RUNTIME.get() {
        details = details
            .row(m.word(Msg::DiagnosticsBackend), backend)
            .row(m.word(Msg::DiagnosticsRenderer), renderer);
        caption(model, m.word(Msg::RendererHelp))
    } else if cfg!(windows) {
        details = details.row(
            m.word(Msg::DiagnosticsBackend),
            m.word(Msg::DiagnosticsWindows),
        );
        ui::nothing()
    } else {
        caption(model, m.word(Msg::BackendUnobserved))
    };
    section(model, m.word(Msg::DiagnosticsConnection))
        .child(details)
        .child(runtime)
        .child(caption(
            model,
            m.word(if m.live {
                Msg::HealthHelp
            } else {
                Msg::SnapshotHealth
            }),
        ))
        .into_element()
}

fn project_contracts(model: Signal<Model>, m: &Model, open: Signal<bool>) -> AnyElement {
    let Some(project) = m.project() else {
        return ui::nothing();
    };
    let documents = &project.context.documents;
    let facts = documents.iter().take(20).fold(
        properties(model).row(m.word(Msg::Project), m.display_name(&project.name)),
        |facts, document| {
            let path = document["path"].as_str().unwrap_or(m.word(Msg::Unknown));
            let state = m.word(match document["status"].as_str() {
                Some("available") => Msg::DiagnosticsDocumentAvailable,
                Some("too_large") => Msg::DiagnosticsDocumentTooLarge,
                _ => Msg::DiagnosticsDocumentUnavailable,
            });
            let value = document["bytes"]
                .as_u64()
                .map_or_else(|| state.to_owned(), |bytes| format!("{state} · {bytes} B"));
            facts.row(precept_ui_core::presentation::sanitize(path, 180), value)
        },
    );
    let details = view()
        .gap_2()
        .child(caption(model, m.word(Msg::DiagnosticsContractsHelp)))
        .child(facts);
    if documents.len() > 5 {
        ui::disclosure(
            model,
            Some("diagnostics.contracts"),
            word(model, Msg::DiagnosticsContracts),
            SharedString::default,
            open,
            |_| {},
            details,
        )
        .into_element()
    } else {
        section(model, m.word(Msg::DiagnosticsContracts))
            .child(details)
            .into_element()
    }
}

/// The Diagnostics page, starting with the observed state and its checks.
pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    let checks = computed(move || model.with(|m| (doctor::checks(m), m.locale)));
    let contracts_open = signal(false);
    let snapshot =
        computed(move || model.with(|m| (m.data.clone(), m.selected_project.clone(), m.locale)));
    let connected = computed(move || {
        model.with(|m| {
            (
                m.data.clone(),
                m.locale,
                m.phase.clone(),
                m.connection.target,
                m.connection.distribution.clone(),
                m.last_read_ms,
                m.last_duration_ms,
                m.live,
                m.permission_denied,
                m.wsl_reason(),
            )
        })
    });
    let actions = view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(
            button(model, "")
                .test_id("doctor.recheck")
                .label_fn(word(model, Msg::DoctorRecheck))
                .icon(ui::icons::RESET)
                .size(ButtonSize::Small)
                .variant(ButtonVariant::Ghost)
                .loading(move || model.with(|m| m.phase == Phase::Loading))
                .on_press(move || recheck(model)),
        )
        .child(
            button(model, "")
                .test_id("doctor.copy-report")
                .label_fn(word(model, Msg::DoctorCopyReport))
                .size(ButtonSize::Small)
                .on_press(move || {
                    let m = model.get();
                    drop(set_clipboard_text(doctor::report(&m, &checks.get().0)));
                    ui::notify(ui::Tone::Success, m.word(Msg::DoctorCopied));
                }),
        );

    view()
        .w_full()
        .gap_6()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .child(
            text(move || model.with(|m| status_sentence(m, &checks.get().0)))
                .test_id("diagnostics.status")
                .font_weight(FontWeight::MEDIUM),
        )
        .child(
            section_fn(model, word(model, Msg::Checks))
                .trailing(actions)
                .child(dynamic(move || {
                    let (checks, _) = checks.get();
                    let m = model.get_untracked();
                    checks
                        .into_iter()
                        .fold(list(model).test_id("doctor.checks"), |rows, check| {
                            rows.row(row(model, &m, check))
                        })
                        .into_element()
                })),
        )
        .child(dynamic(move || {
            let _ = connected.get();
            connection_details(model, &model.get_untracked())
        }))
        .child(dynamic(move || {
            let _ = snapshot.get();
            project_contracts(model, &model.get_untracked(), contracts_open)
        }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_engine::{EngineConfig, Root};

    #[component]
    fn DiagnosticsWorkbench() -> impl IntoElement {
        let mut initial = Model::fixture();
        initial.select(0);
        initial.section = precept_ui_core::Section::Diagnostics;
        let snapshot = std::sync::Arc::make_mut(initial.data.as_mut().unwrap());
        snapshot.projects[0].context.documents = (0..6)
            .map(|index| {
                serde_json::json!({
                    "path": format!("docs/guide-{index}.md"),
                    "status": "available",
                    "bytes": 48
                })
            })
            .collect();
        let model = signal(initial);
        nsh_core::element::desktop::window()
            .id("main")
            .content(move || scroll().child(page(model)))
    }

    #[test]
    fn diagnostics_leads_with_status_and_copies_checks_without_document_paths() {
        let mut config = EngineConfig::new(Root::of::<DiagnosticsWorkbench>());
        config.viewport = Size::new(px(1180.0), px(780.0));
        let mut app = nsh_testing::Headless::start(config).unwrap();
        app.wait_for("id:diagnostics.status").unwrap();
        let y = |selector| {
            app.screen()
                .layout(selector)
                .unwrap()
                .unwrap()
                .bounds
                .origin
                .y
        };
        assert!(y("id:diagnostics.status") < y("id:doctor.checks"));
        assert!(y("id:doctor.recheck") < y("id:doctor.checks"));
        assert_eq!(app.screen().count("id:doctor.copy-report").unwrap(), 1);
        assert!(!app.screen().shows("docs/guide-0.md"));

        app.press("id:doctor.copy-report").unwrap();
        let report = app.screen().clipboard().unwrap();
        assert!(report.contains("Precept doctor"));
        assert!(!report.contains("docs/guide-0.md"));

        app.press("id:diagnostics.contracts").unwrap();
        app.wait_for("docs/guide-0.md").unwrap();
        let disclosure = app
            .screen()
            .accessibility(Some("id:diagnostics.contracts"))
            .unwrap()
            .unwrap();
        assert_eq!(disclosure.expanded, Some(true));
    }
}
