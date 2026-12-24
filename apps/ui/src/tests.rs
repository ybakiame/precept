use super::*;
use crate::ui::gallery::Gallery;
use nsh_engine::{EngineConfig, Root};
#[test]
fn the_top_bar_stays_clean_and_toggles_the_sidebar() {
    // A desktop window (the least nsh.json allows is wider than the
    // narrow layout, where the sidebar becomes a top row).
    let mut cfg = EngineConfig::new(Root::of::<App>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    assert!(
        !app.screen()
            .shows(&format!("v{}", env!("CARGO_PKG_VERSION"))),
        "version badge must not occupy the persistent top bar"
    );
    assert!(
        !app.screen().shows("Copy visible page"),
        "debug copy-page button must not occupy the persistent top bar"
    );
    assert!(app.screen().shows("Project rules"));
    app.press("Hide the sidebar").unwrap();
    app.wait_until("sidebar hidden", std::time::Duration::from_secs(5), |s| {
        !s.shows("Project rules")
    })
    .unwrap();
    app.press("Show the sidebar").unwrap();
    app.wait_for("Project rules").unwrap();
    app.press_key("mod+b").unwrap();
    app.wait_until(
        "hidden by keyboard",
        std::time::Duration::from_secs(5),
        |s| !s.shows("Project rules"),
    )
    .unwrap();
    app.press_key("mod+b").unwrap();
    app.wait_for("Project rules").unwrap();
    app.press("Settings").unwrap();
    app.press("id:settings.tab.application").unwrap();
    app.wait_for("Software updates").unwrap();
    assert!(
        app.screen().shows(&format!(
            "Installed version v{} · {}",
            env!("CARGO_PKG_VERSION"),
            precept_ui_core::build_identity::Build::current().label()
        )),
        "product version belongs in Settings -> Software updates"
    );
}

#[test]
fn text_size_scales_every_type_step_at_once() {
    let mut cfg = EngineConfig::new(Root::of::<App>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    app.press("Settings").unwrap();
    app.wait_for("Text size").unwrap();
    let size = |app: &nsh_testing::Headless, selector: &str| {
        app.screen().span_style(selector).unwrap().font_size.0
    };
    // Body 14 and caption 12 by default.
    assert_eq!(size(&app, "Text size"), ui::scale::text::BODY);
    assert_eq!(size(&app, "Body text in points"), ui::scale::text::CAPTION);
    // 16 pt scales body and caption together.
    app.press("id:settings.text-size.16").unwrap();
    app.wait_until("larger text", std::time::Duration::from_secs(5), |s| {
        s.span_style("Text size")
            .is_ok_and(|style| style.font_size.0 == 16.0)
    })
    .unwrap();
    assert_eq!(
        size(&app, "Body text in points"),
        (12.0_f32 * 16.0 / 14.0).round()
    );
    app.press("id:settings.text-size.12").unwrap();
    app.wait_until("smaller text", std::time::Duration::from_secs(5), |s| {
        s.span_style("Text size")
            .is_ok_and(|style| style.font_size.0 == 12.0)
    })
    .unwrap();
}

#[component]
fn CustomThemeSettings() -> impl IntoElement {
    use precept_ui_core::settings::Settings;
    let model = signal(Model::fixture());
    tokens::follow_theme(model);
    let saved = computed(move || model.with(Settings::of));
    let changes = signal(0);
    let first = stored(true);
    effect(move || {
        let _ = saved.get();
        if !first.replace(false) {
            changes.update(|count| *count += 1);
        }
    });
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(text(move || format!("Settings changes: {}", changes.get())))
                .child(text(move || {
                    format!(
                        "Container radius: {}",
                        global::<precept_ui_core::appearance::VisualStyle>()
                            .get()
                            .radii()
                            .container
                    )
                }))
                .child(text(move || {
                    model.with(|m| {
                        format!(
                            "Selected theme: {}",
                            if m.follow_style { "auto" } else { m.theme.id() }
                        )
                    })
                }))
                .child(text(move || {
                    format!(
                        "Window accent: {}",
                        precept_ui_core::appearance::oklch::hex(
                            nsh_core::Color::from(tokens::palette(model).primary.light).0 >> 8,
                        )
                    )
                }))
                .child(
                    scroll()
                        .flex_1()
                        .child(features::settings::appearance(model)),
                )
        })
}

#[test]
fn midnight_marks_only_the_active_destination_and_language_can_return_to_system() {
    let mut cfg = EngineConfig::new(Root::of::<App>());
    cfg.viewport = Size::new(px(1180.), px(800.));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("id:nav.settings").unwrap();
    app.press("id:nav.settings").unwrap();
    app.press("id:settings.style.midnight").unwrap();
    let rail = "id:nav.settings >> id:nav-active-rail";
    app.wait_for(rail).unwrap();
    assert_eq!(
        app.screen()
            .layout(rail)
            .unwrap()
            .unwrap()
            .bounds
            .size
            .width
            .0,
        3.
    );
    app.press("id:settings.style.minimal").unwrap();
    app.wait_for("id:nav.settings >> id:nav-active-underline")
        .unwrap();
    assert!(!app.screen().matches(rail).unwrap());
    app.press("id:settings.language.zh-cn").unwrap();
    app.wait_for("跟随风格").unwrap();
    app.press("id:settings.language.system").unwrap();
    app.wait_for(precept_ui_core::i18n::tr(
        crate::system_language(),
        precept_ui_core::i18n::Msg::FollowStyle,
    ))
    .unwrap();
}
#[test]
fn style_and_color_choices_are_independent() {
    let mut cfg = EngineConfig::new(Root::of::<CustomThemeSettings>());
    cfg.viewport = Size::new(px(960.0), px(800.0));
    cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
    cfg.environment.os = nsh_core::platform::Os::Linux;
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Container radius: 10").unwrap();
    let accent = |app: &nsh_testing::Headless| {
        app.screen()
            .texts()
            .into_iter()
            .find(|s| s.starts_with("Window accent:"))
            .unwrap()
            .to_owned()
    };
    let initial = accent(&app);
    app.hover("id:settings.theme.ocean").unwrap();
    assert_ne!(accent(&app), initial);
    assert!(app.screen().shows("Settings changes: 0"));
    app.hover("id:settings.style.default").unwrap();
    assert_eq!(accent(&app), initial);
    app.press("id:settings.style.lanpath").unwrap();
    app.wait_for("Container radius: 16").unwrap();
    assert!(app.screen().shows("Selected theme: auto"));
    app.press("id:settings.theme.ocean").unwrap();
    app.wait_for("Selected theme: ocean").unwrap();
    assert!(app.screen().shows("Container radius: 16"));
    app.press("id:settings.style.minimal").unwrap();
    app.wait_for("Container radius: 0").unwrap();
    assert!(app.screen().shows("Selected theme: ocean"));
    app.set_viewport(Size::new(px(420.0), px(760.0))).unwrap();
    for id in [
        "id:settings.style.default",
        "id:settings.style.minimal",
        "id:settings.language.system",
        "id:settings.language.zh-cn",
        "id:settings.theme.teal",
        "id:settings.theme.custom",
    ] {
        let b = app.screen().layout(id).unwrap().unwrap().bounds;
        assert!(
            b.origin.x.0 >= 0.0 && b.origin.x.0 + b.size.width.0 <= 420.5,
            "{id} {b:?}"
        );
    }
    app.press("id:settings.style.midnight").unwrap();
    app.wait_for("Container radius: 14").unwrap();
    app.press("id:settings.theme.auto").unwrap();
    app.wait_for("Selected theme: auto").unwrap();
    assert_ne!(accent(&app), initial);
}

#[test]
fn custom_color_tile_previews_saves_once_and_restores_focus() {
    let mut cfg = EngineConfig::new(Root::of::<CustomThemeSettings>());
    cfg.viewport = Size::new(px(960.0), px(600.0));
    cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
    cfg.environment.os = nsh_core::platform::Os::Linux;
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    let within = std::time::Duration::from_secs(5);
    app.wait_for("id:custom-theme-toggle").unwrap();
    app.press("id:custom-theme-toggle").unwrap();
    app.wait_for("id:custom-readability").unwrap();
    assert_eq!(
        app.screen()
            .texts()
            .into_iter()
            .filter(|line| line.starts_with("Shown as #"))
            .count(),
        4
    );
    let initial_accent = app
        .screen()
        .texts()
        .into_iter()
        .find(|line| line.starts_with("Window accent: "))
        .unwrap()
        .to_owned();
    let tile = "id:custom-seed-accent";
    let initial_tile = app.screen().layout(tile).unwrap().unwrap().bounds;
    app.press(tile).unwrap();
    app.wait_for("id:color-picker").unwrap();
    assert_eq!(
        app.screen().layout(tile).unwrap().unwrap().bounds,
        initial_tile
    );
    app.wait_for("role:adjustable[Lightness]").unwrap();
    app.wait_for("role:adjustable[Chroma]").unwrap();
    app.wait_for("role:adjustable[Hue]").unwrap();
    app.drag_and_hold(
        "id:color-picker-lightness",
        nsh_core::geometry::point(px(48.0), px(0.0)),
        nsh_testing::DragOptions::default(),
    )
    .unwrap();
    app.wait_until("the entire window previews the seed", within, |s| {
        !s.shows(&initial_accent)
    })
    .unwrap();
    assert!(app.screen().shows("Settings changes: 0"));
    assert!(app.screen().shows("Selected theme: auto"));
    app.drop_held().unwrap();
    app.wait_for("Settings changes: 1").unwrap();
    app.wait_for("Selected theme: custom").unwrap();

    let field = "id:color-picker-field";
    app.clear(field).unwrap();
    app.type_text(field, "#245db5").unwrap();
    assert!(app.screen().shows("Settings changes: 1"));
    app.press_key("enter").unwrap();
    app.wait_for("Settings changes: 2").unwrap();
    let input = app.screen().input_text(field).unwrap().unwrap();
    assert!(input.starts_with("oklch("), "{input}");
    // Escape closes the floating picker and Enter reopens it from the same tile.
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:color-picker", within).unwrap();
    app.press_key("enter").unwrap();
    app.wait_for("id:color-picker").unwrap();
    assert!(app.screen().shows("Settings changes: 2"));

    // From the field, Shift-Tab reaches the hue slider. One key step commits once.
    app.press_key("shift+tab").unwrap();
    app.press_key("shift+right").unwrap();
    app.wait_for("Settings changes: 3").unwrap();
    app.press("id:color-picker-swatch-1").unwrap();
    app.wait_for("Settings changes: 4").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:color-picker", within).unwrap();
    app.press("Start from Harbor").unwrap();
    app.press("Reset colors").unwrap();
    app.wait_for("Settings changes: 6").unwrap();
}

#[component]
fn LaunchBackdrop() -> impl IntoElement {
    crate::material::set_test_support(true);
    // Read before the appearance is known, as the window element does when
    // NSH makes the window.
    let launch = crate::material::window_attributes().backdrop.unwrap();
    let model = signal(Model::fixture());
    model.update(|m| m.material = precept_ui_core::appearance::Material::Solid);
    crate::material::follow(model);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .child(text(format!("Launch backdrop: {launch:?}")))
                .child(text(move || {
                    format!(
                        "Shown backdrop: {:?}",
                        crate::material::window_attributes().backdrop.unwrap()
                    )
                }))
        })
}

/// The window must be made with a backdrop to be composed at all (no
/// redirection bitmap); a Solid choice then drops it at once.
#[test]
fn the_window_is_made_composed_and_solid_drops_the_backdrop() {
    let mut app =
        nsh_testing::Headless::start(EngineConfig::new(Root::of::<LaunchBackdrop>())).unwrap();
    app.wait_for("Launch backdrop: Popover").unwrap();
    app.wait_for("Shown backdrop: None").unwrap();
}

#[component]
fn MaterialSettings() -> impl IntoElement {
    crate::material::set_test_support(true);
    let model = signal(Model::fixture());
    crate::material::follow(model);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(text(move || {
                    format!(
                        "Backdrop: {:?}",
                        crate::material::window_attributes().backdrop.unwrap()
                    )
                }))
                .child(text(move || {
                    format!("Saved opacity: {}", model.with(|m| m.opacity))
                }))
                .child(text(move || {
                    let alpha = [
                        tokens::canvas(model),
                        tokens::canvas_sidebar(model),
                        tokens::canvas_chrome(model),
                        tokens::canvas_panel(model),
                    ]
                    .map(|color| (color.light.a * 100.0).round() as u8);
                    format!("Layer opacity: {alpha:?}")
                }))
                .child(
                    scroll()
                        .flex_1()
                        .child(features::settings::appearance(model)),
                )
        })
}

#[test]
fn material_switches_live_and_opacity_previews_every_layer() {
    let mut cfg = EngineConfig::new(Root::of::<MaterialSettings>());
    cfg.viewport = Size::new(px(1180.0), px(900.0));
    cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
    cfg.environment.os = nsh_core::platform::Os::Windows;
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Backdrop: None").unwrap();
    app.wait_for("Saved opacity: 82").unwrap();
    app.wait_for("Layer opacity: [100, 100, 100, 100]").unwrap();
    app.press("id:material-acrylic").unwrap();
    app.wait_for("Backdrop: Popover").unwrap();
    app.wait_for("Layer opacity: [82, 88, 90, 94]").unwrap();
    app.drag_and_hold(
        "role:adjustable[Background opacity]",
        nsh_core::geometry::point(px(-90.0), px(0.0)),
        nsh_testing::DragOptions::default(),
    )
    .unwrap();
    assert!(app.screen().shows("Saved opacity: 82"));
    assert!(!app.screen().shows("Layer opacity: [82, 88, 90, 94]"));
    app.drop_held().unwrap();
    assert!(!app.screen().shows("Saved opacity: 82"));
    app.press("id:material-solid").unwrap();
    app.wait_for("Backdrop: None").unwrap();
    app.wait_for("Layer opacity: [100, 100, 100, 100]").unwrap();
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|line| line.contains("next time Precept starts"))
    );
}

#[test]
fn material_is_disabled_with_its_reason_on_an_unsupported_platform() {
    #[component]
    fn SolidSettings() -> impl IntoElement {
        crate::material::set_test_support(false);
        let model = signal(Model::fixture());
        nsh_core::element::desktop::window()
            .id("main")
            .content(move || {
                scroll()
                    .flex_1()
                    .child(features::settings::appearance(model))
            })
    }
    let mut app =
        nsh_testing::Headless::start(EngineConfig::new(Root::of::<SolidSettings>())).unwrap();
    app.wait_for("Window materials require Windows 11. This window stays solid.")
        .unwrap();
    assert!(
        app.screen()
            .accessibility_state("id:material-acrylic")
            .unwrap()
            .disabled
    );
}

#[test]
fn repository_rules_show_their_checks_and_open_in_the_dialog() {
    let mut app = nsh_testing::Headless::start(EngineConfig::new(Root::of::<App>())).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    app.press_key("alt+3").unwrap();
    app.wait_for("Repository rules · 1").unwrap();
    assert!(app.screen().shows(".precept/rules/formatter.md"));
    assert!(app.screen().shows("Checks pass 1/1"));
    assert!(
        app.screen()
            .shows("1 rule file(s) not committed yet; they apply once committed.")
    );
    app.press("Details · formatter").unwrap();
    app.wait_for("Rust formatting").unwrap();
    app.press("Copy text").unwrap();
    assert_eq!(
        app.screen().clipboard(),
        Some("# Rust formatting\n\nRun `cargo fmt` before committing.")
    );
    app.press("Close").unwrap();
    app.wait_until("dialog closed", std::time::Duration::from_secs(5), |s| {
        !s.shows("Copy text")
    })
    .unwrap();
}

#[test]
fn preference_details_open_in_a_dialog_with_copy() {
    let mut app = nsh_testing::Headless::start(EngineConfig::new(Root::of::<App>())).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    app.press_key("alt+3").unwrap();
    app.wait_for("Preferences · 2").unwrap();
    app.press("Details · commit.style").unwrap();
    app.wait_for("Copy text").unwrap();
    assert!(app.screen().shows("Close"));
    app.press("Copy text").unwrap();
    assert_eq!(app.screen().clipboard(), Some("newest"));
    app.press("Close").unwrap();
    app.wait_until("dialog closed", std::time::Duration::from_secs(5), |s| {
        !s.shows("Copy text")
    })
    .unwrap();
}
#[test]
fn doctor_lists_what_it_saw_and_copies_a_report_without_paths() {
    let mut config = EngineConfig::new(Root::of::<App>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    app.press("Diagnostics").unwrap();
    app.wait_for("id:doctor.checks").unwrap();
    // Demo data: nothing is claimed as working that was not read.
    app.wait_for("Demo data: no daemon is connected").unwrap();
    assert!(app.screen().shows("Not read"));
    assert!(app.screen().shows("Codex · MCP"));
    assert!(app.screen().shows("Codex · hook"));
    app.press("id:doctor.copy-report").unwrap();
    let report = app.screen().clipboard().unwrap();
    assert!(report.starts_with("Precept doctor · alpha\n"), "{report}");
    assert!(report.contains("[Not read] Daemon: Demo data"));
    assert!(!report.contains('/'), "no paths: {report}");
}
#[test]
fn component_inputs_selection_empty_scope_and_explicit_copy() {
    let mut config = EngineConfig::new(Root::of::<App>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    assert!(app.screen().clipboard().is_none());
    app.press_key("mod+shift+c").unwrap();
    app.wait_until(
        "page copied via shortcut",
        std::time::Duration::from_secs(5),
        |s| s.clipboard().is_some_and(|clip| clip.contains("alpha")),
    )
    .unwrap();
    // The project menu: its trigger shows the current project.
    app.press("alpha").unwrap();
    app.press("beta").unwrap();
    app.wait_for("What agents receive in beta").unwrap();
    app.press_key("mod+f").unwrap();
    app.type_text("Filter preferences", "no-match").unwrap();
    app.wait_for("No matching preferences").unwrap();
    app.press_key("alt+2").unwrap();
    app.wait_for("Registered projects").unwrap();
    // Workspaces manages registrations only: no legacy summary card and no
    // click-to-switch button on workspace rows.
    assert!(!app.screen().shows("Only the daemon's projects."));
    app.press_key("mod+f").unwrap();
    app.press_key("mod+d").unwrap();
    app.press_key("mod+shift+h").unwrap();
    app.press_key("Escape").unwrap();
    for (key, label) in [
        ("alt+2", "Registered projects"),
        ("alt+3", "Preferences · 0"),
        ("alt+5", "id:doctor.checks"),
    ] {
        app.press_key(key).unwrap();
        app.wait_for(label).unwrap();
    }
    app.set_viewport(Size::new(px(640.0), px(480.0))).unwrap();
    app.wait_for("beta").unwrap();
    app.wait_for("id:doctor.checks").unwrap();
    app.set_viewport(Size::new(px(1080.0), px(760.0))).unwrap();
}
#[test]
fn real_console_checks_connection_without_implicit_reads_and_localizes() {
    let mut config = EngineConfig::new(Root::of::<App>());
    // The Desktop's default window: the Rules table is laid out for it.
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    app.press("id:nav.runtime-checks").unwrap();
    // Connection has no bottom explanatory clutter text.
    assert!(!app.screen().shows("Checks only read status."));
    // Choosing this computer runs the read-only check; nothing connects yet.
    app.press("This computer").unwrap();
    if cfg!(unix) {
        app.wait_for("Checks").unwrap();
        app.wait_for("Daemon service").unwrap();
    } else {
        // Windows-local discovery checks the daemon beside the Desktop.
        app.wait_for("Daemon executable").unwrap();
    }
    // Every coordinate comes from the check: no manual fields to type.
    assert!(!app.screen().shows("Advanced"));
    assert!(!app.screen().shows("Private runtime directory"));
    // A check alone never clears a usable snapshot or replaces its source.
    app.wait_for("Demo data").unwrap();
    assert!(
        !app.screen().shows("Preview · Demo data"),
        "status row shows the target name only, not the status word"
    );
    assert!(!app.screen().shows("Demo data · Synthetic snapshot ready"));
    app.press("Demo data").unwrap();
    app.press("Use demo data").unwrap();
    app.press_key("Escape").unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    app.press("Settings").unwrap();
    app.press("id:settings.tab.application").unwrap();
    app.wait_for("Software updates").unwrap();
    assert_eq!(app.screen().count("id:updates.action").unwrap(), 1);
    app.press("id:updates.action").unwrap();
    app.wait_for("Self-update is not available for this installation.")
        .unwrap();
    app.press("id:settings.tab.appearance").unwrap();
    app.press("Ledger").unwrap();
    app.press("Light").unwrap();
    app.press("简体中文").unwrap();
    app.wait_for("主题集").unwrap();
    app.press_key("alt+3").unwrap();
    app.wait_for("偏好规则 · 2").unwrap();
    // Tags filter popover narrows to rows carrying all selected tags.
    app.press("id:rules.filter.tags").unwrap();
    app.wait_for("#language · 1").unwrap();
    app.press("#language · 1").unwrap();
    app.wait_for("偏好规则 · 1").unwrap();
    assert!(app.screen().shows("zh-CN"));
    assert!(!app.screen().shows("newest"));
    app.press("#git · 1").unwrap();
    app.wait_for("偏好规则 · 0").unwrap();
    app.wait_for("选择多个标签时，只显示同时带有这些标签的偏好。")
        .unwrap();
    app.press("id:rules.tags.all").unwrap();
    app.wait_for("偏好规则 · 2").unwrap();
    app.press_key("Escape").unwrap();
    assert!(app.screen().clipboard().is_none());
}
#[component]
fn Workload() -> impl IntoElement {
    let mut data = precept_ui_core::Snapshot::fixture();
    let row = data.projects[0].context.preferences[0].clone();
    data.projects[0].context.preferences = (0..10_000)
        .map(|i| precept_ui_core::Preference {
            key: format!("event-{i:05}"),
            ..row.clone()
        })
        .collect();
    let mut model = Model::loading();
    model.section = precept_ui_core::Section::Rules;
    model.receive(Ok(data));
    console(signal(model))
}
#[test]
fn ten_thousand_rows_stay_virtual_while_scrolled_filtered_and_tagged() {
    let mut config = EngineConfig::new(Root::of::<Workload>());
    // The Desktop's default window: the Rules table is laid out for it.
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("Preferences · 10000").unwrap();
    let started = std::time::Instant::now();
    let shown = |app: &nsh_testing::Headless, key: &str| {
        app.screen().texts().iter().any(|t| t.contains(key))
    };
    assert!(shown(&app, "event-00000"));
    assert!(!shown(&app, "event-09999"));
    assert!(
        app.screen().texts().len() < 400,
        "screen tree grew with dataset"
    );
    // One continuous list: scrolling reveals later rows and keeps the tree bounded.
    app.scroll("event-00000", px(4000.0)).unwrap();
    app.wait_until("later rows", std::time::Duration::from_secs(5), |s| {
        s.texts()
            .iter()
            .any(|t| t.starts_with("event-000") && *t != "event-00000")
            && !s.texts().contains(&"event-00000")
    })
    .unwrap();
    assert!(app.screen().texts().len() < 400);
    // Use a suffix so the search field itself cannot satisfy the row assertion.
    app.type_text("Filter preferences", "09999").unwrap();
    app.wait_until("filtered row", std::time::Duration::from_secs(5), |s| {
        s.shows("Preferences · 1") && s.texts().iter().any(|t| t.contains("event-09999"))
    })
    .unwrap();
    // A tag the rows carry narrows nothing away; `#` matches tags only.
    app.clear("Filter preferences").unwrap();
    app.type_text("Filter preferences", "#git").unwrap();
    app.wait_for("Preferences · 10000").unwrap();
    app.clear("Filter preferences").unwrap();
    app.type_text("Filter preferences", "#event").unwrap();
    app.wait_for("Preferences · 0").unwrap();
    app.clear("Filter preferences").unwrap();
    app.type_text("Filter preferences", "event").unwrap();
    app.wait_for("Preferences · 10000").unwrap();
    // Switch projects through the single sidebar workspace switcher.
    app.press("alpha").unwrap();
    app.press("beta").unwrap();
    app.press_key("alt+1").unwrap();
    app.wait_for("What agents receive in beta").unwrap();
    println!(
        "RENDERED_WORKLOAD: 10000 rows in one virtual list, <400 text nodes, {:?}",
        started.elapsed()
    );
}

#[test]
fn shared_controls_expose_stable_ids_to_headless_interaction() {
    let mut app = nsh_testing::Headless::start(EngineConfig::new(Root::of::<Gallery>())).unwrap();
    app.wait_for("UI Gallery").unwrap();
    assert_eq!(app.screen().count("id:gallery.nav.overview").unwrap(), 1);
    app.press("id:gallery.nav.preferences").unwrap();
    app.wait_until(
        "gallery selection",
        std::time::Duration::from_secs(5),
        |s| {
            s.accessibility_state("id:gallery.nav.preferences")
                .unwrap()
                .selected
        },
    )
    .unwrap();
    app.press("id:gallery.nav.settings").unwrap();
    app.wait_until(
        "gallery selection changed",
        std::time::Duration::from_secs(5),
        |s| {
            s.accessibility_state("id:gallery.nav.settings")
                .unwrap()
                .selected
        },
    )
    .unwrap();
}

#[test]
fn navigation_separates_workspaces_review_rules_and_diagnostics() {
    let mut config = EngineConfig::new(Root::of::<App>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    let texts = app.screen().texts();
    let position = |name: &str| texts.iter().position(|text| *text == name).unwrap();
    assert!(!app.screen().shows("Context"));
    for names in [
        "alpha",
        "Overview",
        "To review",
        "Project rules",
        "Activity",
        "Memory",
        "Access control",
        "Global",
        "Global rules",
        "Project management",
        "Agents",
        "Personal sync",
        "System",
        "Runtime",
        "Diagnostics",
        "Settings",
    ]
    .windows(2)
    {
        assert!(position(names[0]) < position(names[1]), "{names:?}");
    }
    assert_eq!(app.screen().count("id:nav.runtime-checks").unwrap(), 1);
    assert_eq!(app.screen().count("id:nav.personal-sync").unwrap(), 1);
    app.press("id:nav.runtime-checks").unwrap();
    app.wait_for("Connection").unwrap();
    assert_eq!(app.screen().count("id:setup.profile").unwrap(), 1);
    app.wait_for("1/2").unwrap();
    assert!(!app.screen().shows("Checks only read status."));
    app.press("id:setup.profile").unwrap();
    app.wait_for("Connect to a daemon first").unwrap();
    app.press("Go to Connection").unwrap();
    app.wait_for("Use demo data").unwrap();
    app.press("id:nav.workspaces").unwrap();
    app.wait_for("Registered projects").unwrap();
    assert!(!app.screen().shows("Only the daemon's projects."));
    assert_eq!(app.screen().count("role:button[beta]").unwrap(), 0);
    // One Rules destination: how each rule resolves, then the reviewed
    // records; pending review is its own destination.
    assert_eq!(app.screen().count("id:nav.rules").unwrap(), 1);
    assert_eq!(app.screen().count("id:nav.preferences").unwrap(), 0);
    app.press("id:nav.rules").unwrap();
    app.wait_for("Preferences · 2").unwrap();
    for tab in ["Effective", "Conventions", "Built-in overrides"] {
        assert!(app.screen().shows(tab), "missing tab {tab}");
    }
    // Offline nothing is resolved, and nothing claims to be reading.
    assert!(!app.screen().shows("Reading how each rule resolves…"));
    assert_eq!(app.screen().count("id:global.rules.personal").unwrap(), 0);
    app.press("id:nav.global-rules").unwrap();
    app.wait_for("id:global.rules.personal").unwrap();
    assert_eq!(app.screen().count("id:rules.project").unwrap(), 0);
    app.wait_for("Live daemon required").unwrap();
    assert_eq!(app.screen().count("id:nav.rules").unwrap(), 1);
    app.press("id:nav.rules").unwrap();
    app.wait_for("Preferences · 2").unwrap();
    app.press("id:nav.review").unwrap();
    app.wait_for("Live daemon required").unwrap();
    assert!(!app.screen().shows("Review & rules"));
    app.press("id:nav.diagnostics").unwrap();
    app.wait_for("id:diagnostics.status").unwrap();
    let y = |id| app.screen().layout(id).unwrap().unwrap().bounds.origin.y;
    assert!(y("id:diagnostics.status") < y("id:doctor.checks"));
    // Agents shows offline guidance on Demo data.
    app.press("id:nav.agents").unwrap();
    app.wait_for("Connect to a daemon first").unwrap();
    // The same automation id drives navigation after the visible language changes.
    app.press_key("mod+l").unwrap();
    app.wait_until(
        "localized dashboard navigation id",
        std::time::Duration::from_secs(5),
        |s| s.count("id:nav.dashboard").unwrap_or(0) == 1,
    )
    .unwrap();
    app.press("id:nav.dashboard").unwrap();
    app.wait_for("概览").unwrap();
    assert_eq!(app.screen().count("id:nav.dashboard").unwrap(), 1);
}

#[test]
fn personal_sync_is_a_global_destination_with_honest_offline_state() {
    let mut config = EngineConfig::new(Root::of::<App>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    assert_eq!(app.screen().count("id:nav.personal-sync").unwrap(), 1);
    app.press("Personal sync").unwrap();
    app.wait_for("Manually exchange .age files to merge personal preferences across devices. Changes are previewed before they are applied.")
        .unwrap();
    assert!(app.screen().shows("Export encrypted preferences"));
    assert!(app.screen().shows("Import and merge preferences"));
    assert!(
        app.screen()
            .shows("Connect to a live daemon before using personal sync.")
    );
    assert!(app.press("Export file").unwrap_err().contains("disabled"));
    assert!(
        app.press("Decrypt and preview")
            .unwrap_err()
            .contains("disabled")
    );
    app.press("id:nav.runtime-checks").unwrap();
    app.wait_for("Connection").unwrap();
}

#[component]
fn AgentsDisclosureView() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.select(0);
    initial.live = true;
    std::sync::Arc::make_mut(initial.data.as_mut().unwrap()).directory =
        vec![precept_ui_core::ProjectEntry {
            name: "alpha".into(),
            label: None,
            root: String::new(),
            state: "ready".into(),
            agents: true,
            propose: false,
            agent_maintain: false,
            gate: false,
            builtins: Vec::new(),
            overrides: Default::default(),
            defaults: Vec::new(),
        }];
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(scroll().child(features::agents::page(model)))
                .into_element()
        })
        .into_element()
}

#[test]
fn agents_active_first_folds_unconnected_harnesses_until_configured() {
    let mut config = EngineConfig::new(Root::of::<AgentsDisclosureView>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("Agents on this computer").unwrap();
    assert!(app.screen().shows("Not set up"));
    assert_eq!(app.screen().count("id:agents.matrix").unwrap(), 1);
    assert_eq!(app.screen().count("id:agents.prompt.claude").unwrap(), 1);
    assert!(
        app.screen()
            .matches("role:switch[Claude Code correction reminder]")
            .unwrap()
    );
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|text| text.contains("never reaches Precept"))
    );
    // Unconnected harnesses sit in the "Not set up" footer until added to the matrix.
    assert_eq!(app.screen().count("id:agents.add.codex").unwrap(), 1);
    assert!(
        !app.screen()
            .matches("role:switch[Codex MCP server]")
            .unwrap()
    );
    app.press("id:agents.add.codex").unwrap();
    app.wait_until(
        "codex row in matrix",
        std::time::Duration::from_secs(5),
        |s| s.matches("role:switch[Codex MCP server]").unwrap_or(false),
    )
    .unwrap();
    assert!(app.screen().shows("Claude Code"));
    assert!(app.screen().shows("Codex"));
    assert!(
        !app.screen()
            .matches("role:switch[Codex correction reminder]")
            .unwrap()
    );
    app.press("id:agents.add.qoder").unwrap();
    app.wait_for("id:agents.prompt.qoder").unwrap();
}
