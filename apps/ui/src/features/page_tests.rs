//! The section page is rebuilt only when what it shows changes: a long Rules
//! list must not be rebuilt by unrelated updates (a status, a read finishing),
//! which is what made switching context slow with many rules.
use super::*;
use nsh_engine::{EngineConfig, Root};
use std::sync::Arc;

fn many_rules(n: usize) -> Model {
    let mut model = Model::fixture();
    model.section = Section::Rules;
    let mut snapshot = (**model.data.as_ref().unwrap()).clone();
    let project = &mut snapshot.projects[0];
    let base = project.context.preferences[0].clone();
    project.context.preferences = (0..n)
        .map(|i| {
            let mut p = base.clone();
            p.key = format!("rule-{i:04}");
            p
        })
        .collect();
    model.data = Some(Arc::new(snapshot));
    model
}

/// The engine thread the test app renders on.
static RULES_THREAD: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static DASHBOARD_THREAD: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn builds(slot: &std::sync::Mutex<Option<String>>) -> usize {
    let thread = slot.lock().unwrap().clone().unwrap_or_default();
    PAGE_BUILDS
        .lock()
        .unwrap()
        .get(&thread)
        .copied()
        .unwrap_or(0)
}

#[component]
fn LongRules() -> impl IntoElement {
    *RULES_THREAD.lock().unwrap() = Some(format!("{:?}", std::thread::current().id()));
    let model = signal(many_rules(500));
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(
                    ui::button(model, "Unrelated update")
                        .on_press(move || model.update(|m| m.agents.busy = !m.agents.busy)),
                )
                .child(
                    ui::button(model, "Filter")
                        .on_press(move || model.update(|m| m.filter = "rule-01".into())),
                )
                .child(
                    view()
                        .h(px(600.0))
                        .child(scroll().child(section_page(model))),
                )
                .into_element()
        })
        .into_element()
}

#[component]
fn DashboardPage() -> impl IntoElement {
    *DASHBOARD_THREAD.lock().unwrap() = Some(format!("{:?}", std::thread::current().id()));
    let mut initial = Model::fixture();
    initial.section = Section::Dashboard;
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(ui::button(model, "Unrelated update").on_press(move || {
                    model.update(|m| {
                        m.agents.busy = !m.agents.busy;
                        m.filter = format!("ignored-{}", m.agents.busy);
                    })
                }))
                .child(
                    ui::button(model, "Update review")
                        .on_press(move || model.update(|m| m.review_count = Some(3))),
                )
                .child(
                    view()
                        .h(px(600.0))
                        .child(scroll().child(section_page(model))),
                )
                .into_element()
        })
        .into_element()
}

#[test]
fn unrelated_updates_do_not_rebuild_a_long_rules_page() {
    let mut config = EngineConfig::new(Root::of::<LongRules>());
    // The Desktop's default window: the Rules table is laid out for it.
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("rule-0000").unwrap();
    let built = builds(&RULES_THREAD);
    for _ in 0..20 {
        app.press("Unrelated update").unwrap();
    }
    assert_eq!(
        builds(&RULES_THREAD),
        built,
        "an unrelated update rebuilt the page"
    );
    // What the page shows still rebuilds it.
    app.press("Filter").unwrap();
    app.wait_until("filtered", std::time::Duration::from_secs(5), |s| {
        !s.texts().contains(&"rule-0000")
    })
    .unwrap();
    assert!(builds(&RULES_THREAD) > built);
}

#[test]
fn unrelated_updates_do_not_rebuild_dashboard() {
    let mut app =
        nsh_testing::Headless::start(EngineConfig::new(Root::of::<DashboardPage>())).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    let built = builds(&DASHBOARD_THREAD);
    for _ in 0..20 {
        app.press("Unrelated update").unwrap();
    }
    assert_eq!(
        builds(&DASHBOARD_THREAD),
        built,
        "an unrelated update rebuilt Dashboard"
    );
    app.press("Update review").unwrap();
    app.wait_for("3 suggestions waiting for review").unwrap();
    assert!(builds(&DASHBOARD_THREAD) > built);
}

static OPACITY_PALETTE_READS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);
static OPACITY_PREVIEW_READS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[component]
fn MaterialOpacityPreview() -> impl IntoElement {
    use std::sync::atomic::Ordering;
    let mut initial = Model::fixture();
    initial.material = precept_ui_core::appearance::Material::Mica;
    initial.opacity = 72;
    let model = signal(initial);
    crate::material::set_test_support(true);
    crate::material::follow(model);
    let palette_reads = computed(move || {
        let _ = crate::tokens::palette(model);
        OPACITY_PALETTE_READS.fetch_add(1, Ordering::Relaxed) + 1
    });
    let preview_reads = computed(move || {
        let pct = crate::material::effective_opacity(model);
        OPACITY_PREVIEW_READS.fetch_add(1, Ordering::Relaxed);
        format!("{pct}%")
    });
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(text(move || format!("palette={}", palette_reads.get())))
                .child(text(move || {
                    format!(
                        "preview-active={}",
                        crate::material::preview_opacity().is_some()
                    )
                }))
                .child(text(move || preview_reads.get()))
                .child(ui::button(model, "Preview 62").on_press(move || {
                    crate::material::set_preview_opacity(Some(62));
                }))
                .child(ui::button(model, "Commit 62").on_press(move || {
                    let next = precept_ui_core::appearance::opacity::clamp(62);
                    model.update(|m| m.opacity = next);
                    crate::material::set_preview_opacity(None);
                }))
                .into_element()
        })
        .into_element()
}

#[test]
fn opacity_preview_updates_percentage_without_invalidating_palette() {
    use std::sync::atomic::Ordering;
    let mut app =
        nsh_testing::Headless::start(EngineConfig::new(Root::of::<MaterialOpacityPreview>()))
            .unwrap();
    app.wait_for("72%").unwrap();
    app.wait_for("preview-active=false").unwrap();
    let palette_before = OPACITY_PALETTE_READS.load(Ordering::Relaxed);
    let preview_before = OPACITY_PREVIEW_READS.load(Ordering::Relaxed);

    app.press("Preview 62").unwrap();
    app.wait_for("62%").unwrap();
    app.wait_for("preview-active=true").unwrap();
    // Repeated identical preview writes must be deduplicated cleanly.
    app.press("Preview 62").unwrap();
    app.press("Preview 62").unwrap();
    assert_eq!(
        OPACITY_PREVIEW_READS.load(Ordering::Relaxed),
        preview_before + 1,
        "identical preview values should not re-trigger observers"
    );
    assert_eq!(
        OPACITY_PALETTE_READS.load(Ordering::Relaxed),
        palette_before,
        "live opacity preview must not invalidate palette(model) subscribers"
    );

    app.press("Commit 62").unwrap();
    app.wait_for("preview-active=false").unwrap();
    assert!(app.screen().shows("62%"));
    assert!(
        OPACITY_PALETTE_READS.load(Ordering::Relaxed) > palette_before,
        "committing opacity should update model subscribers once"
    );
}

#[component]
fn BuiltinRulesView() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.section = Section::Rules;
    let snapshot = Arc::make_mut(initial.data.as_mut().unwrap());
    snapshot.directory = vec![precept_ui_core::ProjectEntry {
        name: "alpha".into(),
        label: None,
        root: "/home/u/alpha".into(),
        state: "ready".into(),
        agents: true,
        propose: false,
        agent_maintain: false,
        gate: false,
        builtins: vec!["destructive-git-guard".into(), "reuse-before-build".into()],
        overrides: precept_ui_core::BuiltinOverrides {
            on: vec!["reuse-before-build".into()],
            off: vec!["retry-memory-discipline".into()],
        },
        defaults: vec![
            "destructive-git-guard".into(),
            "retry-memory-discipline".into(),
        ],
    }];
    snapshot.projects[0].context.builtin_rules = vec![
        precept_ui_core::BuiltinRule {
            id: "destructive-git-guard".into(),
            key: "destructive-git-guard".into(),
            title: "Block destructive Git history rewrites".into(),
            text: "Never rewrite shared Git history.".into(),
            tags: vec!["git".into(), "safety".into()],
            category: "safety".into(),
            enforcement: "hard".into(),
            guards: 7,
        },
        precept_ui_core::BuiltinRule {
            id: "reuse-before-build".into(),
            key: "reuse-before-build".into(),
            title: "Reuse before building".into(),
            text: "Search for an existing implementation first.".into(),
            tags: vec!["workflow".into()],
            category: "workflow".into(),
            enforcement: "advisory".into(),
            guards: 0,
        },
    ];
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(dynamic(move || {
                    if model.get().global_rules_tab == precept_ui_core::GlobalRulesTab::Builtins {
                        view()
                            .child(features::review::global_tabs(model))
                            .child(scroll().child(features::builtins::page(model)))
                            .into_element()
                    } else {
                        untracked(|| {
                            view()
                                .child(features::review::rules_tabs(model))
                                .child(
                                    view()
                                        .h(px(600.))
                                        .child(scroll().child(section_page(model))),
                                )
                                .into_element()
                        })
                    }
                }))
                .child(features::builtins::recommend_dialog(model))
                .child(features::preferences::detail_dialog(model))
                .child(features::rule_documents::dialog(model))
                .into_element()
        })
        .into_element()
}

#[test]
fn builtin_rules_tab_renders_catalog_gate_warning_and_recommend_preview() {
    let mut config = EngineConfig::new(Root::of::<BuiltinRulesView>());
    // The Desktop's default window: the Rules table is laid out for it.
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    // Effective view renders active built-in rules with source "Built-in";
    // whether each is enabled by the personal default or this project stays in
    // its tooltip and detail dialog.
    app.wait_for("Built-in · 2 of 12 on").unwrap();
    assert!(app.screen().shows("Block destructive Git history rewrites"));
    assert!(app.screen().shows("Built-in"));
    assert!(!app.screen().shows("All projects"));
    app.press("Block destructive Git history rewrites").unwrap();
    app.wait_for("Built-in · Enabled by personal default")
        .unwrap();
    app.press("Close").unwrap();
    app.wait_for_gone(
        "Built-in · Enabled by personal default",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
    app.press("Reuse before you build").unwrap();
    app.wait_for("Built-in · Enabled by this project").unwrap();
    app.press("Close").unwrap();
    app.wait_for_gone(
        "Built-in · Enabled by this project",
        std::time::Duration::from_secs(5),
    )
    .unwrap();

    // Switch to the Built-in tab and inspect the catalog, counts, and gate-off warning.
    app.press("id:rules.builtin").unwrap();
    app.wait_for("Workflow & memory discipline").unwrap();
    assert!(app.screen().shows("Safety guards (pre-tool gate)"));
    assert_eq!(
        app.screen()
            .count("id:rules.builtin.edit-global-defaults")
            .unwrap(),
        1
    );
    assert!(app.screen().shows("Default · on"));
    assert!(app.screen().shows("Default · off"));
    let screen = app.screen();
    assert_eq!(
        screen
            .count("id:rules.builtin.default.retry-memory-discipline")
            .unwrap(),
        0
    );
    assert_eq!(
        screen.count("id:rules.builtin.enable-recommended").unwrap(),
        0
    );
    for id in [
        "id:rules.builtin.off.retry-memory-discipline",
        "id:rules.builtin.on.reuse-before-build",
        "id:rules.builtin.inherit.destructive-git-guard",
    ] {
        assert!(screen.accessibility_state(id).unwrap().selected);
    }
    assert!(
        app.screen()
            .shows("The pre-tool gate is off. Review the gate in Access control.")
    );

    app.press("id:rules.builtin.edit-global-defaults").unwrap();
    app.wait_for("id:global.rules.builtins").unwrap();
    assert_eq!(
        app.screen()
            .count("id:rules.builtin.off.retry-memory-discipline")
            .unwrap(),
        0
    );
    assert_eq!(
        app.screen()
            .count("id:rules.builtin.export.retry-memory-discipline")
            .unwrap(),
        0
    );
    assert_eq!(
        app.screen()
            .accessibility_state("id:rules.builtin.default.retry-memory-discipline")
            .unwrap()
            .checked,
        Some(nsh_core::Checked::True)
    );
    // Pressing Enable recommended opens the preview dialog listing the rules.
    app.press("id:rules.builtin.enable-recommended").unwrap();
    app.wait_for("Enable recommended built-in rules").unwrap();
    assert!(app.screen().shows("Enable 3 rules"));
    assert!(app.screen().shows(
        "Add these rules to the defaults for current and future projects. Project overrides still apply."
    ));
    app.press("Cancel").unwrap();
    app.wait_for_gone(
        "Enable recommended built-in rules",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
    assert!(app.screen().shows("Default for all projects"));
}

#[test]
fn builtins_export_opens_a_read_only_repository_document() {
    let mut config = EngineConfig::new(Root::of::<BuiltinRulesView>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("id:rules.builtin").unwrap();
    app.press("id:rules.builtin").unwrap();
    app.wait_for("id:rules.builtin.export.retry-memory-discipline")
        .unwrap();
    app.press("id:rules.builtin.export.retry-memory-discipline")
        .unwrap();
    app.wait_for("id:rule-document.read-only").unwrap();
    app.wait_for("Preview file…").unwrap();
    assert!(app.screen().count("id:rule-document.body").unwrap() == 0);
    assert!(
        app.screen()
            .count("id:rule-document.destination.personal")
            .unwrap()
            == 0
    );
    app.press("Cancel").unwrap();
    app.wait_for_gone(
        "id:rule-document.read-only",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
}

#[test]
fn activity_tabs_switch_sessions_and_assess() {
    let mut config = EngineConfig::new(Root::of::<App>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    assert_eq!(app.screen().count("id:nav.sessions").unwrap(), 1);
    assert_eq!(app.screen().count("id:nav.assess").unwrap(), 0);
    assert_eq!(app.screen().count("id:nav.runtime-checks").unwrap(), 1);

    app.press("id:nav.sessions").unwrap();
    app.wait_for("id:activity.assess").unwrap();
    app.press("id:activity.assess").unwrap();
    app.wait_until(
        "assess tab selected",
        std::time::Duration::from_secs(5),
        |s| {
            s.accessibility_state("id:activity.assess")
                .ok()
                .is_some_and(|a| a.selected)
        },
    )
    .unwrap();
}

#[test]
fn command_palette_opens_filters_and_navigates() {
    let mut app = nsh_testing::Headless::start(EngineConfig::new(Root::of::<App>())).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();

    app.press_key("mod+k").unwrap();
    app.wait_for("id:palette.input").unwrap();
    app.type_text("id:palette.input", "destructive-git-guard")
        .unwrap();
    app.wait_for("Block destructive Git history rewrites")
        .unwrap();
    app.press_key("Escape").unwrap();
    app.wait_for_gone("id:palette.input", std::time::Duration::from_secs(5))
        .unwrap();

    app.press("id:palette.open").unwrap();
    app.wait_for("id:palette.input").unwrap();
    app.type_text("id:palette.input", "Settings").unwrap();
    app.press("id:palette.item.0").unwrap();
    app.wait_for_gone("id:palette.input", std::time::Duration::from_secs(5))
        .unwrap();
    app.wait_for("Appearance").unwrap();
}

#[component]
fn MemoryWorkbenchView() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.memory_page = true;
    initial.select(0);
    initial.memory.project = Some("alpha".into());
    initial.memory.loaded_key = Some((initial.epoch, "alpha".into()));
    initial.memory.list = Some(
        precept_ui_core::memory::parse(serde_json::json!({
            "entries": [
                {
                    "id": "aaaaaaaaaaaaaaaa",
                    "kind": "attempt",
                    "title": "Fading attempt note",
                    "body": "Old build command failed",
                    "updated_ms": 1,
                    "by": null,
                    "weight": 10.0,
                    "fading": true,
                    "pinned": false
                },
                {
                    "id": "bbbbbbbbbbbbbbbb",
                    "kind": "attempt",
                    "title": "Resolved attempt note",
                    "body": "Fixed by cache clean",
                    "updated_ms": 1,
                    "by": null,
                    "weight": 12.0,
                    "resolved_by": "cccccccccccccccc",
                    "pinned": false
                },
                {
                    "id": "cccccccccccccccc",
                    "kind": "lesson",
                    "title": "Pinned environment lesson",
                    "body": "Keep rustc pinned",
                    "updated_ms": 1,
                    "by": null,
                    "weight": 1040.0,
                    "fading": true,
                    "pinned": true
                }
            ]
        }))
        .unwrap(),
    );
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(scroll().child(features::memory::page(model)))
                .into_element()
        })
        .into_element()
}

#[test]
fn memory_filter_and_batch_selection_preview_dialog() {
    let mut cfg = EngineConfig::new(Root::of::<MemoryWorkbenchView>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Fading attempt note").unwrap();
    assert!(
        app.screen().shows("Pinned environment lesson"),
        "expected Pinned environment lesson in {:?}",
        app.screen().texts()
    );

    app.press("id:memory.state.resolved").unwrap();
    app.wait_for_gone("Fading attempt note", std::time::Duration::from_secs(5))
        .unwrap();
    assert!(app.screen().shows("Resolved attempt note"));

    app.press("id:memory.state.all").unwrap();
    app.wait_for("Fading attempt note").unwrap();
    app.press("id:memory.actions").unwrap();
    app.press("id:memory.select-prunable").unwrap();
    app.wait_for("2 selected").unwrap();

    app.press("id:memory.delete-selected").unwrap();
    app.wait_for("Delete selected memory notes?").unwrap();
    assert!(app.screen().shows("Delete 2 notes"));
    app.press("Cancel").unwrap();
    app.wait_for_gone(
        "Delete selected memory notes?",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
}

#[component]
fn RuleDocumentRulesView() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.connection.target = precept_ui_core::connection::Target::Local;
    initial.connection.runtime = std::env::temp_dir().to_string_lossy().into_owned();
    initial.connection.endpoint = "synthetic".into();
    initial.section = Section::Rules;
    initial.select(0);
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(scroll().child(section_page(model)))
                .child(features::rule_documents::dialog(model))
                .into_element()
        })
        .into_element()
}

#[test]
fn rules_opens_the_repository_document_and_validates_inline() {
    let mut config = EngineConfig::new(Root::of::<RuleDocumentRulesView>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("id:rules.author.open").unwrap();
    app.press("id:rules.author.open").unwrap();
    app.wait_for("id:rule-document.editable").unwrap();
    assert!(
        app.screen()
            .accessibility_state("id:rule-document.destination.repository")
            .unwrap()
            .selected
    );
    app.press("id:rule-document.primary").unwrap();
    app.wait_for("Rule key cannot be empty.").unwrap();
    app.type_text("id:rule-document.title", "Keep commits small")
        .unwrap();
    assert_eq!(
        app.screen().input_text("id:rule-document.key").unwrap(),
        Some("keep-commits-small")
    );
    app.clear("id:rule-document.key").unwrap();
    app.type_text("id:rule-document.key", "atomic-commits")
        .unwrap();
    app.type_text("id:rule-document.title", " and focused")
        .unwrap();
    assert_eq!(
        app.screen().input_text("id:rule-document.key").unwrap(),
        Some("atomic-commits")
    );

    assert!(app.screen().count("id:rule-document.shell-deny").unwrap() == 0);
    app.press("id:rule-document.enforcement.hard").unwrap();
    app.wait_for("id:rule-document.shell-deny").unwrap();
    app.press("id:rule-document.enforcement.verify").unwrap();
    assert!(app.screen().count("id:rule-document.shell-deny").unwrap() == 0);

    app.press("id:rule-document.destination.personal").unwrap();
    app.wait_for("Save").unwrap();
    app.press("id:rule-document.destination.project").unwrap();
    app.wait_for("Save").unwrap();
    app.press("id:rule-document.destination.repository")
        .unwrap();
    app.wait_for("Preview file…").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "id:rule-document.editable",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
}

#[test]
fn rule_document_escape_dismisses_the_slash_menu_before_the_dialog() {
    let mut config = EngineConfig::new(Root::of::<RuleDocumentRulesView>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("id:rules.author.open").unwrap();
    app.press("id:rules.author.open").unwrap();
    app.type_text("id:rule-document.body", "/").unwrap();
    app.wait_for("id:rule-document.slash").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:rule-document.slash", std::time::Duration::from_secs(5))
        .unwrap();
    assert!(
        app.screen().count("id:rule-document.primary").unwrap() > 0,
        "{:?}",
        app.screen().texts()
    );
    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "id:rule-document.primary",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
}

#[test]
fn rule_document_layout_keeps_compact_properties_generous_body_and_visible_footer() {
    let mut config = EngineConfig::new(Root::of::<RuleDocumentRulesView>());
    config.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(config).unwrap();
    app.wait_for("id:rules.author.open").unwrap();
    app.press("id:rules.author.open").unwrap();
    app.wait_for("id:rule-document.editable").unwrap();

    // Document header, compact properties, and footer note.
    assert!(app.screen().shows("Repository · alpha"));
    assert!(app.screen().shows("Agents are told; nothing is blocked"));
    assert!(app.screen().shows("All agents"));
    assert!(app.screen().shows("Normal · 0"));
    assert!(app.screen().shows(
        "Writes one file inside .precept/rules/ after a preview. You review and commit it; Precept never commits."
    ));
    // No four empty selector boxes or always-visible tag suggestions.
    assert_eq!(app.screen().count("id:rule-document.tags").unwrap(), 0);
    assert_eq!(
        app.screen()
            .count("id:rule-document.applies.input")
            .unwrap(),
        0
    );
    assert_eq!(app.screen().count("id:rule-document.priority").unwrap(), 0);

    // Measure dialog panel, body editor, and footer primary button.
    let bounds = |app: &nsh_testing::Headless, id: &str| {
        app.screen()
            .layout_nodes()
            .into_iter()
            .find(|n| n.test_id.as_deref() == Some(id))
            .unwrap_or_else(|| panic!("no layout node for {id}"))
            .bounds
    };
    let panel = bounds(&app, "dialog-panel");
    let body = bounds(&app, "rule-document.body");
    let primary = bounds(&app, "rule-document.primary");
    assert!(
        body.size.height.0 >= 240.0,
        "rule body should get at least 240px, got {}",
        body.size.height.0
    );
    assert!(
        primary.origin.y.0 + primary.size.height.0 <= panel.origin.y.0 + panel.size.height.0 + 0.5
            && primary.origin.y.0 + primary.size.height.0 <= 780.0,
        "footer primary button {:?} must remain visible inside panel {:?} and 780px viewport",
        primary,
        panel
    );

    // Applies-to popover adds a path chip and replaces "All agents"; Escape closes only popover.
    app.press("id:rule-document.applies.add").unwrap();
    app.wait_for("id:rule-document.applies.input").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "id:rule-document.applies.input",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
    assert!(app.screen().count("id:rule-document.editable").unwrap() > 0);

    app.press("id:rule-document.applies.add").unwrap();
    app.wait_for("id:rule-document.applies.input").unwrap();
    app.type_text("id:rule-document.applies.input", "tools/")
        .unwrap();
    app.press("id:rule-document.applies.confirm").unwrap();
    app.wait_for("tools/").unwrap();
    assert!(!app.screen().shows("All agents"));
    app.press("Remove Path tools/").unwrap();
    app.wait_for("All agents").unwrap();

    // Tags popover holds suggested tags and Escape closes it before the dialog.
    app.press("id:rule-document.tags.add").unwrap();
    app.wait_for("id:rule-document.tags").unwrap();
    app.wait_for("Suggested tags").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone("id:rule-document.tags", std::time::Duration::from_secs(5))
        .unwrap();
    assert!(app.screen().count("id:rule-document.editable").unwrap() > 0);

    // Priority popover steps and updates the compact value display.
    app.press("id:rule-document.priority.trigger").unwrap();
    app.wait_for("id:rule-document.priority.inc").unwrap();
    app.press("id:rule-document.priority.inc").unwrap();
    app.wait_for("High · 10").unwrap();
    app.press_key("escape").unwrap();
    app.wait_for_gone(
        "id:rule-document.priority",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
    assert!(app.screen().count("id:rule-document.editable").unwrap() > 0);

    // Enforcement meaning line updates and Hard guards appear only for Hard.
    app.press("id:rule-document.enforcement.verify").unwrap();
    app.wait_for("Agents are asked to check and report")
        .unwrap();
    app.press("id:rule-document.enforcement.hard").unwrap();
    app.wait_for("Checked by the pre-tool gate when enabled")
        .unwrap();
    app.wait_for("id:rule-document.shell-deny").unwrap();
    let hard_panel = bounds(&app, "dialog-panel");
    let hard_body = bounds(&app, "rule-document.body");
    let hard_primary = bounds(&app, "rule-document.primary");
    assert!(
        (hard_panel.size.height.0 - panel.size.height.0).abs() < 1.0,
        "dialog height must stay stable ({} vs {})",
        hard_panel.size.height.0,
        panel.size.height.0
    );
    assert!(
        hard_body.size.height.0 >= 240.0,
        "rule body should stay >= 240px with hard guards, got {}",
        hard_body.size.height.0
    );
    assert!(
        hard_primary.origin.y.0 + hard_primary.size.height.0
            <= hard_panel.origin.y.0 + hard_panel.size.height.0 + 0.5,
        "footer must stay visible with hard guards"
    );

    // Personal destination shows Source segmented control and Profile footer note.
    app.press("id:rule-document.destination.personal").unwrap();
    app.wait_for("id:rule-document.origin.operator").unwrap();
    app.wait_for(
        "Saves the rule confirmed in your Profile; agents receive it from their next read.",
    )
    .unwrap();
    // Recording an agent's idea stays a suggestion.
    app.press("id:rule-document.origin.agent").unwrap();
    app.wait_for(
        "Records an agent's idea as a suggestion. Review and confirm it before agents receive it.",
    )
    .unwrap();
    app.press("id:rule-document.close").unwrap();
    app.wait_for_gone(
        "id:rule-document.editable",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
}

#[component]
fn SessionsWorkbenchView() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.sessions_page = true;
    initial.select(0);
    initial.sessions.project = initial.selected_project.clone();
    initial.sessions.list = Some(
        precept_ui_core::work::parse(serde_json::json!({
            "sessions": [
                {
                    "id": "aaaaaaaaaaaaaaaa",
                    "goal": "Active rollout session",
                    "status": "open",
                    "agent": "antigravity-client v1.0.0",
                    "started_ms": 1,
                    "updated_ms": 2,
                    "items": []
                },
                {
                    "id": "bbbbbbbbbbbbbbbb",
                    "goal": "Completed historical session",
                    "status": "closed",
                    "agent": "claude-code 2.1",
                    "started_ms": 1,
                    "updated_ms": 2,
                    "items": []
                }
            ]
        }))
        .unwrap(),
    );
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(features::sessions::controls(model))
                .child(scroll().child(features::sessions::page(model)))
                .into_element()
        })
        .into_element()
}

#[test]
fn sessions_controls_show_counts_and_hide_closed_by_default() {
    let mut cfg = EngineConfig::new(Root::of::<SessionsWorkbenchView>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Active rollout session").unwrap();
    assert!(app.screen().shows("1 open · 1 closed"));
    assert!(!app.screen().shows("Completed historical session"));

    app.press("id:sessions.toggle-closed").unwrap();
    app.wait_for("Completed historical session").unwrap();
    assert!(app.screen().shows("Hide closed"));

    app.press("id:sessions.toggle-closed").unwrap();
    app.wait_for_gone(
        "Completed historical session",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
}

#[component]
fn SessionsConversationView() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.sessions_page = true;
    initial.select(0);
    initial.sessions.project = initial.selected_project.clone();
    initial.sessions.list = Some(
        precept_ui_core::work::parse(serde_json::json!({
            "sessions": [
                {
                    "id": "1111111111111111",
                    "goal": "Follow-up rollout check",
                    "status": "open",
                    "agent": "my-script 1",
                    "conversation": "conv-shared",
                    "started_ms": 1_763_640_120_000u64,
                    "updated_ms": 1_763_640_180_000u64,
                    "items": []
                },
                {
                    "id": "2222222222222222",
                    "goal": "Initial rollout setup",
                    "status": "closed",
                    "agent": "workbuddy · precept 1.0.0",
                    "conversation": "conv-shared",
                    "started_ms": 1_763_640_000_000u64,
                    "updated_ms": 1_763_640_060_000u64,
                    "items": []
                }
            ]
        }))
        .unwrap(),
    );
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(scroll().child(features::sessions::page(model)))
                .into_element()
        })
        .into_element()
}

#[test]
fn sessions_group_same_conversation_and_format_unknown_agent() {
    let mut cfg = EngineConfig::new(Root::of::<SessionsConversationView>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Follow-up rollout check").unwrap();
    assert!(app.screen().shows("2 of 2 in this conversation"));
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Other agent · my-script 1")),
        "expected formatted unknown agent in {:?}",
        app.screen().texts()
    );

    app.press("Follow-up rollout check").unwrap();
    app.wait_for("Same conversation").unwrap();
    assert!(app.screen().shows("Initial rollout setup"));

    app.press("Initial rollout setup · Closed · Started Nov 20, 2025")
        .unwrap();
    app.wait_until(
        "switched to sibling session",
        std::time::Duration::from_secs(5),
        |s| {
            s.texts()
                .iter()
                .any(|t| t.contains("WorkBuddy · precept 1.0.0"))
        },
    )
    .unwrap();
    assert!(app.screen().shows("Same conversation"));
}

fn ready_live_dashboard_model() -> Model {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.section = Section::Dashboard;
    initial.connection.target = precept_ui_core::connection::Target::Wsl;
    initial.connection.distribution = "archlinux".into();
    *initial.profile_info = Some(precept_ui_core::operator::ProfileInfo {
        selected: true,
        ..Default::default()
    });
    let snapshot = Arc::make_mut(initial.data.as_mut().unwrap());
    snapshot.directory = vec![precept_ui_core::ProjectEntry {
        name: "alpha".into(),
        label: None,
        root: "/home/u/alpha".into(),
        state: "ready".into(),
        agents: true,
        propose: true,
        agent_maintain: false,
        gate: true,
        builtins: vec!["destructive-git-guard".into()],
        overrides: Default::default(),
        defaults: vec!["destructive-git-guard".into()],
    }];
    initial.select(0);
    initial.sessions.project = Some("alpha".into());
    initial.sessions.list = Some(
        precept_ui_core::work::parse(serde_json::json!({
            "sessions": [{
                "id": "1111111111111111",
                "goal": "Ship Dashboard phase 1 redesign with shared list components",
                "status": "open",
                "agent": "claude",
                "started_ms": 1_763_640_000_000u64,
                "updated_ms": 1_763_640_180_000u64,
                "items": [
                    { "id": "t1", "text": "Core", "kind": "task", "state": "done" },
                    { "id": "t2", "text": "UI", "kind": "task", "state": "done" },
                    { "id": "t3", "text": "Shell", "kind": "task", "state": "doing" },
                    { "id": "t4", "text": "Docs", "kind": "task", "state": "todo" }
                ]
            }]
        }))
        .unwrap(),
    );
    initial.agents.project = Some("alpha".into());
    initial.agents.hooks = Some(precept_ui_core::mcp::Hooks {
        available: true,
        hooks: vec![
            precept_ui_core::mcp::HookState {
                vendor: "claude".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
            precept_ui_core::mcp::HookState {
                vendor: "codex".into(),
                installed: true,
                current: false,
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    initial.agents.mcp = Some(precept_ui_core::mcp::McpEntries {
        available: true,
        clients: vec![
            precept_ui_core::mcp::McpEntry {
                client: "claude".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
            precept_ui_core::mcp::McpEntry {
                client: "codex".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
        ],
    });
    initial.agents.activity.project = Some("alpha".into());
    initial.agents.activity.page = Some(
        precept_ui_core::activity::Page::parse(serde_json::json!({
            "daemon_started_ms": 1_763_640_000_000u64,
            "events": [{
                "id": 9,
                "at_ms": 1_763_640_240_000u64,
                "kind": "context",
                "via": "mcp",
                "project": "alpha",
                "client": "claude",
                "outcome": "ok",
                "duration_ms": 5
            }]
        }))
        .unwrap(),
    );
    initial
}

#[component]
fn DashboardAttentionWorkbench() -> impl IntoElement {
    let mut initial = ready_live_dashboard_model();
    initial.review_count = Some(2);
    initial.agents.refresh = Some(precept_ui_core::mcp::Refresh {
        hooks: vec![precept_ui_core::mcp::RefreshHook {
            vendor: "codex".into(),
            event: "session_start".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    initial.memory.project = Some("alpha".into());
    initial.memory.loaded_key = Some((initial.epoch, "alpha".into()));
    initial.memory.list = Some(
        precept_ui_core::memory::parse(serde_json::json!({
            "entries": [
                {
                    "id": "aaaaaaaaaaaaaaaa",
                    "kind": "lesson",
                    "title": "Contradicted rule",
                    "body": "Old fact",
                    "updated_ms": 1,
                    "weight": 40.0,
                    "disputed": { "by": "codex", "at_ms": 2, "reason": "No longer true" }
                },
                {
                    "id": "bbbbbbbbbbbbbbbb",
                    "kind": "attempt",
                    "title": "Build failed twice",
                    "body": "Linker issue",
                    "updated_ms": 2,
                    "weight": 24.0,
                    "confirmations": 1
                }
            ]
        }))
        .unwrap(),
    );
    Arc::make_mut(initial.data.as_mut().unwrap()).directory[0].agents = false;
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(text(move || {
                    let m = model.get();
                    format!(
                        "route={:?} mem={:?}",
                        shell::current(&m),
                        m.memory.state_filter
                    )
                }))
                .child(
                    ui::button(model, "Return Dashboard")
                        .on_press(move || shell::go(model, shell::Destination::Dashboard)),
                )
                .child(
                    view()
                        .h(px(720.0))
                        .child(scroll().child(features::overview::dashboard(model))),
                )
                .into_element()
        })
        .into_element()
}

#[test]
fn dashboard_attention_rows_fact_strip_work_and_agents_navigate() {
    let mut cfg = EngineConfig::new(Root::of::<DashboardAttentionWorkbench>());
    cfg.viewport = Size::new(px(1200.0), px(820.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("5 things need you").unwrap();
    assert!(app.screen().shows("2 suggestions waiting for review"));
    assert!(app.screen().shows("Codex's Precept entries are outdated"));
    assert!(app.screen().shows("1 memory note disputed"));
    assert!(app.screen().shows("1 unresolved attempt failed twice"));
    assert!(app.screen().shows("alpha is not shared with agents"));

    for group in ["Runtime & setup", "Workspace decisions"] {
        assert_eq!(
            app.screen().texts().iter().filter(|t| **t == group).count(),
            1
        );
    }
    // Fact strip
    assert!(app.screen().shows("What agents receive in alpha"));
    assert!(app.screen().shows("Rules in effect"));
    assert!(app.screen().shows("Repository rules"));
    assert!(app.screen().shows("Pre-tool gate"));
    assert!(app.screen().shows("On"));
    assert!(app.screen().shows("Worktree"));

    // Work in progress & Agents
    assert!(app.screen().shows("Work in progress"));
    assert!(app.screen().shows("2 done · 1 doing · 1 to do"));
    assert!(app.screen().shows("Claude Code"));
    assert!(app.screen().shows("Read context Nov 20, 2025"));
    assert!(app.screen().shows("Codex"));
    assert!(app.screen().shows("Entries outdated"));
    assert!(app.screen().shows("Hooks + MCP"));

    // Attention actions route to the right pages (and disputed opens Disputed filter).
    app.press("id:attention.disputed-memory").unwrap();
    app.wait_for("route=Memory mem=Disputed").unwrap();
    app.press("Return Dashboard").unwrap();
    app.press("id:attention.refresh-agents").unwrap();
    app.wait_for("route=Agents mem=Disputed").unwrap();
    app.press("Return Dashboard").unwrap();
    app.press("id:attention.repeated-attempts").unwrap();
    app.wait_for("route=Memory mem=Current").unwrap();
    app.press("Return Dashboard").unwrap();

    // Fact strip buttons open their pages.
    app.press("id:dashboard.fact.rules").unwrap();
    app.wait_for("route=Rules mem=Current").unwrap();
    app.press("Return Dashboard").unwrap();
    app.press("id:dashboard.fact.gate").unwrap();
    app.wait_for("route=ProjectAccess mem=Current").unwrap();
    app.press("Return Dashboard").unwrap();
    app.press("id:dashboard.fact.worktree").unwrap();
    app.wait_for("route=Diagnostics mem=Current").unwrap();
}

#[component]
fn DashboardEmptyAttentionWorkbench() -> impl IntoElement {
    let model = signal(ready_live_dashboard_model());
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(scroll().child(features::overview::dashboard(model)))
                .into_element()
        })
        .into_element()
}

#[test]
fn dashboard_empty_attention_shows_nothing_needs_you_without_empty_card() {
    let mut cfg = EngineConfig::new(Root::of::<DashboardEmptyAttentionWorkbench>());
    cfg.viewport = Size::new(px(1200.0), px(800.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Nothing needs you").unwrap();
    assert!(
        app.screen()
            .shows("Agents are reading Precept's context and no decisions are waiting.")
    );
    for id in [
        "id:attention.setup",
        "id:attention.review",
        "id:attention.refresh-agents",
        "id:attention.disputed-memory",
        "id:attention.repeated-attempts",
        "id:attention.share-workspace",
    ] {
        assert_eq!(app.screen().count(id).unwrap(), 0, "unexpected {id}");
    }
}

#[component]
fn ShellLiveWorkbench() -> impl IntoElement {
    let model = signal(ready_live_dashboard_model());
    console(model)
}

#[test]
fn sidebar_selection_status_row_and_title_bar_match_shell_contract() {
    let mut cfg = EngineConfig::new(Root::of::<ShellLiveWorkbench>());
    cfg.viewport = Size::new(px(1200.0), px(800.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();

    // Status row shows the target name alone on one line; full state is in its spoken name.
    assert!(app.screen().shows("archlinux"));
    assert!(
        !app.screen().shows("Connected · archlinux"),
        "status row must not print the status word beside the target name"
    );
    let expected = ready_live_dashboard_model();
    let spoken = format!(
        "role:button[{} {} · {} · {} · {}]",
        expected.word(Msg::StatusOpensConnection),
        expected.word(Msg::StatusConnected),
        shell::target_words(&expected),
        expected.read_label(),
        expected.read_time()
    );
    assert_eq!(
        app.screen().count(&spoken).unwrap(),
        1,
        "status row spoken name must carry full status and target: {spoken}"
    );

    // Workspace switcher carries the initial avatar, name and branch/worktree caption.
    assert!(app.screen().shows("A"));
    assert!(app.screen().shows("alpha"));
    assert!(app.screen().shows("master · changes"));

    // Selection follows navigation and pointer/UIA press leaves no focus ring.
    assert!(
        app.screen()
            .accessibility_state("id:nav.dashboard")
            .unwrap()
            .selected
    );
    app.press("id:nav.rules").unwrap();
    app.wait_until("rules selected", std::time::Duration::from_secs(5), |s| {
        s.accessibility_state("id:nav.rules")
            .ok()
            .is_some_and(|a| a.selected)
    })
    .unwrap();
    assert!(
        !app.screen()
            .accessibility_state("id:nav.dashboard")
            .unwrap()
            .selected
    );
    let rules_id = app.screen().id("id:nav.rules").unwrap();
    assert!(
        app.screen()
            .commands()
            .iter()
            .any(|(id, cmd)| *id == rules_id && matches!(cmd, nsh_core::Command::Blur)),
        "pointer/UIA activation of a sidebar destination must blur focus so no ring lingers"
    );

    for id in [
        "nav.project-access",
        "nav.global-rules",
        "nav.personal-sync",
        "nav.diagnostics",
        "nav.agents",
        "nav.settings",
    ] {
        assert_eq!(app.screen().count(&format!("id:{id}")).unwrap(), 1);
    }
    for label in ["Global", "System"] {
        assert!(app.screen().shows(label));
        assert_eq!(
            app.screen()
                .count(&format!("role:button[{label}]"))
                .unwrap(),
            0
        );
    }
    for id in ["id:nav.runtime-checks", "id:nav.workspaces"] {
        assert_eq!(app.screen().count(id).unwrap(), 1);
    }
    app.press("id:daemon.status").unwrap();
    app.wait_for("id:nav.diagnostics").unwrap();
}

#[component]
fn RulesRedesignWorkbench() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.section = Section::Rules;
    initial.select(0);
    let snapshot = Arc::make_mut(initial.data.as_mut().unwrap());
    snapshot.directory = vec![precept_ui_core::ProjectEntry {
        name: "alpha".into(),
        label: None,
        root: "/home/u/alpha".into(),
        state: "ready".into(),
        agents: true,
        propose: true,
        agent_maintain: false,
        gate: false,
        builtins: vec!["destructive-git-guard".into()],
        overrides: Default::default(),
        defaults: vec!["destructive-git-guard".into()],
    }];
    // A long repository path must stay inside the Rule column.
    snapshot.projects[0].context.repository_rules[0].file =
        ".precept/rules/vitalcare-readparams-key-format-contract-with-a-long-name.md".into();
    snapshot.projects[0].context.builtin_rules = vec![precept_ui_core::BuiltinRule {
        id: "destructive-git-guard".into(),
        key: "destructive-git-guard".into(),
        title: "Block destructive Git history rewrites".into(),
        text: "Never rewrite shared Git history.".into(),
        tags: vec!["git".into(), "safety".into()],
        category: "safety".into(),
        enforcement: "hard".into(),
        guards: 7,
    }];
    let data_ptr = Arc::as_ptr(initial.data.as_ref().unwrap()) as usize;
    initial.resolution.project = Some("alpha".into());
    initial.resolution.loaded_key = Some((data_ptr, "alpha".into(), None));
    let model = signal(initial);
    console(model)
}

#[test]
fn rules_page_table_filters_builtins_and_chinese_fit() {
    let mut cfg = EngineConfig::new(Root::of::<RulesRedesignWorkbench>());
    cfg.viewport = Size::new(px(1240.0), px(820.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Repository rules · 1").unwrap();
    // Unified table columns, repository file, preferences, and built-in group.
    for expected in [
        "Rule",
        "Source",
        "Enforcement",
        "Tags",
        "State",
        "Preferences · 2",
        "Built-in · 1 of 12 on",
    ] {
        assert!(
            app.screen().shows(expected),
            "missing `{expected}` on Rules page"
        );
    }
    // The long path truncates before the Source column instead of running
    // under it.
    let path = ".precept/rules/vitalcare-readparams-key-format-contract-with-a-long-name.md";
    let source = app.screen().layout("Source").unwrap().unwrap().bounds;
    let file = app.screen().layout(path).unwrap().unwrap().bounds;
    assert!(
        file.origin.x.0 + file.size.width.0 <= source.origin.x.0,
        "path {file:?} runs under Source {source:?}"
    );
    app.press("id:rules.scope.repository").unwrap();
    assert!(!app.screen().shows("Preferences · 2"));
    assert!(!app.screen().shows("Built-in · 1 of 12 on"));
    app.press("id:rules.scope.builtin").unwrap();
    app.wait_for("Built-in · 1 of 12 on").unwrap();
    assert!(!app.screen().shows("Repository rules · 1"));
    for id in ["id:rules.scope.personal", "id:rules.scope.project"] {
        app.press(id).unwrap();
        assert!(!app.screen().shows("Built-in · 1 of 12 on"));
    }
    app.press("id:rules.scope.all").unwrap();
    app.wait_for("Preferences · 2").unwrap();
    // Quiet state filter chips, single Tags popover chip, and empty filter state.
    assert_eq!(app.screen().count("id:rules.filter.applies").unwrap(), 1);
    assert_eq!(app.screen().count("id:rules.filter.off").unwrap(), 1);
    assert_eq!(app.screen().count("id:rules.filter.overridden").unwrap(), 1);
    assert_eq!(app.screen().count("id:rules.filter.tags").unwrap(), 1);
    assert!(!app.screen().shows("#git · 1"));
    app.press("id:rules.filter.tags").unwrap();
    app.wait_for("id:rules.tag-colors").unwrap();
    app.wait_for("#git · 1").unwrap();
    app.press_key("Escape").unwrap();
    app.wait_for_gone("id:rules.tag-colors", std::time::Duration::from_secs(5))
        .unwrap();
    app.press("id:rules.filter.off").unwrap();
    app.wait_for("Not read yet").unwrap();
    app.press("id:rules.filter.applies").unwrap();
    app.wait_for("Preferences · 2").unwrap();

    // Manage built-ins link jumps directly to the Built-in tab.
    app.press("id:rules.manage-builtins").unwrap();
    app.wait_for("Workflow & memory discipline").unwrap();
    assert_eq!(
        app.screen()
            .count("id:rules.builtin.default.destructive-git-guard")
            .unwrap(),
        0
    );
    assert_eq!(
        app.screen()
            .count("id:rules.builtin.inherit.destructive-git-guard")
            .unwrap(),
        1
    );

    // Chinese localization renders cleanly across Effective and Built-in.
    app.press_key("mod+l").unwrap();
    app.wait_for("工作流与记忆纪律").unwrap();
    app.press("id:rules.effective").unwrap();
    app.wait_for("生效情况").unwrap();
    for expected in ["规则", "来源", "强度", "状态", "管理项目覆盖"] {
        assert!(app.screen().shows(expected), "missing ZH `{expected}`");
    }
}

#[component]
fn AgentsMatrixWorkbench() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.agents_page = true;
    initial.select(0);
    let snapshot = Arc::make_mut(initial.data.as_mut().unwrap());
    snapshot.directory = vec![precept_ui_core::ProjectEntry {
        name: "alpha".into(),
        label: None,
        root: "/home/u/alpha".into(),
        state: "ready".into(),
        agents: true,
        propose: true,
        agent_maintain: false,
        gate: true,
        builtins: Vec::new(),
        overrides: Default::default(),
        defaults: Vec::new(),
    }];
    initial.agents.mcp = Some(precept_ui_core::mcp::McpEntries {
        available: true,
        clients: vec![
            precept_ui_core::mcp::McpEntry {
                client: "claude".into(),
                file: "/home/u/.claude.json".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
            precept_ui_core::mcp::McpEntry {
                client: "codex".into(),
                file: "/home/u/.codex/config.toml".into(),
                installed: true,
                current: true,
                ..Default::default()
            },
        ],
    });
    initial.agents.refresh = Some(
        serde_json::from_value(serde_json::json!({
            "hooks": [{
                "vendor": "codex",
                "project": "alpha",
                "event": "session_start",
                "file": "/home/u/.codex/hooks.json",
                "from": "/old/precept",
                "to": "/new/precept",
                "broken": false
            }],
            "mcp": [],
            "hook_files": {}
        }))
        .unwrap(),
    );
    initial.agents.project = Some("alpha".into());
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(
                    ui::button(model, "Switch ZH")
                        .test_id("test.switch-zh")
                        .on_press(move || {
                            model.update(|m| m.locale = precept_ui_core::i18n::Locale::ZhCn)
                        }),
                )
                .child(scroll().child(dynamic(move || {
                    if model.get().project_access_page {
                        features::agents::access_page(model).into_element()
                    } else {
                        features::agents::page(model).into_element()
                    }
                })))
                .into_element()
        })
        .into_element()
}

#[test]
fn agents_matrix_cells_outdated_actions_and_chinese_fit() {
    let mut cfg = EngineConfig::new(Root::of::<AgentsMatrixWorkbench>());
    cfg.viewport = Size::new(px(1240.0), px(820.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Agents on this computer").unwrap();
    assert_eq!(app.screen().count("id:agents.matrix").unwrap(), 1);
    for col in [
        "Harness",
        "MCP tools",
        "Session briefing",
        "Tool gate",
        "Read warning",
        "Compaction",
        "Correction",
        "Session end",
    ] {
        assert!(app.screen().shows(col), "missing matrix column `{col}`");
    }
    // Connected harnesses appear as matrix rows; Codex shows Outdated and em-dash for unsupported columns.
    assert!(app.screen().shows("Claude Code"));
    assert!(app.screen().shows("Codex"));
    assert!(app.screen().shows("User MCP · Entries outdated"));
    assert!(app.screen().shows("—"));
    assert!(!app.screen().shows("/home/u/alpha"));
    assert!(!app.screen().shows("Shared with agents"));
    assert!(
        !app.screen().texts().contains(&"On"),
        "matrix cells must not show On captions under switches"
    );
    // Only the two Repository rows (AGENTS.md pointer, Git exclude) show "Off";
    // none of the 9 matrix switch cells render an "Off" caption.
    assert!(
        app.screen().texts().iter().filter(|t| **t == "Off").count() <= 2,
        "matrix cells must not show Off captions under switches"
    );
    assert_eq!(app.screen().count("id:agents-refresh-apply").unwrap(), 1);
    for id in [
        "id:agents.access.share",
        "id:agents.access.propose",
        "id:agents.access.maintain",
        "id:agents.access.gate",
        "id:agents.repo.pointer",
        "id:agents.repo.exclude",
    ] {
        assert_eq!(app.screen().count(id).unwrap(), 0);
    }
    assert_eq!(app.screen().count("id:agents.add.qoder").unwrap(), 1);

    // Chinese locale renders matrix headings and controls cleanly.
    app.press("id:test.switch-zh").unwrap();
    app.wait_for("本机已安装的智能体").unwrap();
    for zh in ["智能体", "MCP 工具", "会话简报", "工具门禁", "未配置"] {
        assert!(app.screen().shows(zh), "missing ZH `{zh}`");
    }
}

#[component]
fn MemoryRedesignWorkbench() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.memory_page = true;
    initial.select(0);
    let snapshot = std::sync::Arc::make_mut(initial.data.as_mut().unwrap());
    snapshot.directory = vec![precept_ui_core::ProjectEntry {
        name: "alpha".into(),
        label: Some("Precept".into()),
        root: String::new(),
        state: "ready".into(),
        agents: false,
        propose: false,
        agent_maintain: false,
        gate: false,
        builtins: Vec::new(),
        overrides: Default::default(),
        defaults: Vec::new(),
    }];
    initial.memory.project = Some("alpha".into());
    initial.memory.loaded_key = Some((initial.epoch, "alpha".into()));
    initial.memory.list = Some(
        precept_ui_core::memory::parse(serde_json::json!({
            "entries": [
                {
                    "id": "1111111111111111",
                    "kind": "caution",
                    "title": "Never edit generated schema",
                    "body": "Read the schema first. The correction follows.",
                    "updated_ms": 1_763_640_000_000_u64,
                    "by": "codex · codex 1",
                    "weight": 82.0,
                    "recalls": 4,
                    "disputed": {
                        "by": "claude-code 2.1.0",
                        "at_ms": 1_763_640_000_000_u64,
                        "reason": "Schema moved to codegen crate"
                    }
                },
                {
                    "id": "2222222222222222",
                    "kind": "environment",
                    "title": "Workspace builds offline",
                    "body": "Build with cached crates. The second sentence stays in the sheet.",
                    "updated_ms": 1_763_640_000_000_u64,
                    "by": "codex · codex 1",
                    "weight": 100.0,
                    "recalls": 2,
                    "pinned": true
                },
                {
                    "id": "3333333333333333",
                    "kind": "lesson",
                    "title": "Old cache tip",
                    "body": "SECRET_BODY_ONLY_IN_SHEET_OLD",
                    "updated_ms": 1_763_640_000_000_u64,
                    "by": null,
                    "weight": 40.0,
                    "replaced_by": "2222222222222222"
                }
            ]
        }))
        .unwrap(),
    );
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(
                    ui::button(model, "Switch ZH")
                        .test_id("test.mem-zh")
                        .on_press(move || {
                            model.update(|m| m.locale = precept_ui_core::i18n::Locale::ZhCn)
                        }),
                )
                .child(scroll().child(features::memory::page(model)))
                .into_element()
        })
        .into_element()
}

#[test]
fn memory_state_tabs_one_line_gists_and_keyboard_detail() {
    let mut cfg = EngineConfig::new(Root::of::<MemoryRedesignWorkbench>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    cfg.environment.os = nsh_core::platform::Os::Linux;
    cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Current 2").unwrap();
    let tab = app
        .screen()
        .layout("id:memory.state.all")
        .unwrap()
        .unwrap()
        .bounds;
    let label = app.screen().layout("Current 2").unwrap().unwrap().bounds;
    assert!(
        (tab.origin.y.0 + tab.size.height.0 / 2.0 - label.origin.y.0 - label.size.height.0 / 2.0)
            .abs()
            <= 1.0,
        "tab {tab:?} label {label:?}"
    );
    assert!(app.screen().shows("Cautions · 1"));
    assert!(app.screen().shows("— Read the schema first."));
    assert!(app.screen().shows("— Build with cached crates."));
    assert!(app.screen().shows("2 search hits"));
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("notes agents keep about Precept"))
    );
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("The second sentence"))
    );
    assert_eq!(app.screen().count("id:memory.row.keep").unwrap(), 1);
    assert_eq!(app.screen().count("id:memory.row.forget").unwrap(), 1);
    assert_eq!(app.screen().count("id:memory.state.unstable").unwrap(), 0);

    assert!(
        !app.screen()
            .matches("role:checkbox[Select note Workspace builds offline]")
            .unwrap()
    );
    app.press("id:memory.select-mode").unwrap();
    app.wait_for("Done").unwrap();
    assert!(
        app.screen()
            .matches("role:checkbox[Select note Workspace builds offline]")
            .unwrap()
    );
    app.press("id:memory.select-mode").unwrap();

    app.press("id:memory.state.pinned").unwrap();
    app.wait_for_gone(
        "Never edit generated schema",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
    assert!(app.screen().shows("Workspace builds offline"));
    app.press("id:memory.state.resolved").unwrap();
    app.wait_for("Lessons · 1").unwrap();
    assert!(app.screen().shows("Old cache tip"));

    app.press("id:memory.state.all").unwrap();
    app.type_text("id:memory.filter", "cached crates").unwrap();
    app.wait_for_gone(
        "Never edit generated schema",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
    for key in ["Tab", "Tab", "Tab", "Enter"] {
        app.press_key(key).unwrap();
    }
    app.wait_for("id:memory.edit").unwrap();
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("The second sentence stays in the sheet."))
    );
    assert!(
        app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Codex 1") && !t.contains("Codex · codex"))
    );
    assert_eq!(app.screen().count("id:memory.propose").unwrap(), 1);
    assert_eq!(app.screen().count("id:memory.delete").unwrap(), 1);
    app.press_key("Escape").unwrap();
    app.wait_for_gone("id:memory.edit", std::time::Duration::from_secs(5))
        .unwrap();

    app.press("id:test.mem-zh").unwrap();
    app.wait_for("有争议 1").unwrap();
    assert!(app.screen().shows("工作环境 · 1"));
    assert!(app.screen().shows("当前 2"));
}

#[component]
fn ActivityRedesignWorkbench() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.sessions_page = true;
    initial.select(0);
    initial.sessions.project = Some("alpha".into());
    initial.sessions.loaded_key = Some((initial.epoch, "alpha".into()));
    initial.sessions.list = Some(
        precept_ui_core::work::parse(serde_json::json!({
            "sessions": [
                {
                    "id": "aaaaaaaaaaaaaaaa",
                    "status": "open",
                    "goal": "Implement desktop matrix view",
                    "agent": "codex · codex 1",
                    "started_ms": 1_763_640_000_000_u64,
                    "updated_ms": 1_763_640_120_000_u64,
                    "items": [
                        {"id": "1", "text": "Design matrix rows", "kind": "task", "state": "done"},
                        {"id": "2", "text": "Wire matrix switches", "kind": "task", "state": "doing"},
                        {"id": "3", "text": "Run headless tests", "kind": "task", "state": "todo"}
                    ],
                    "claims": [
                        {
                            "id": "c1",
                            "check": "cargo test",
                            "status": "PASS",
                            "currency": "current",
                            "by": "codex · codex 1",
                            "at_ms": 1_763_640_100_000_u64,
                            "on": {"release": "0.5.1", "head": "abcdef1234567"}
                        },
                        {"id":"c2","check":"Linux shortcut","status":"PASS","currency":"worktree_changed","at_ms":1,"on":{"release":"0.5.1"}},
                        {"id":"c3","check":"Windows shortcut","status":"NOT_RUN","currency":"current","at_ms":1,"on":{"release":"0.5.1"}},
                        {"id":"c4","check":"Unattributed tree","status":"PASS","currency":"unknown","at_ms":1,"on":{"release":"0.5.1"}},
                        {"id":"c5","check":"Optional smoke","status":"SKIPPED","currency":"current","at_ms":1,"on":{"release":"0.5.1"}},
                        {"id":"c6","check":"Device check","status":"FAIL","currency":"moved","at_ms":1,"on":{"release":"0.5.1"}}
                    ],
                    "decisions": [
                        {
                            "id": "d1",
                            "text": "Keep all harness actions in one matrix",
                            "reason": "Avoid per-harness cards",
                            "by": "codex · codex 1",
                            "at_ms": 1_763_640_110_000_u64,
                            "on": {"release": "0.5.1", "head": "abcdef1234567"}
                        }
                    ]
                }
            ]
        }))
        .unwrap(),
    );
    initial.agents.activity.project = Some("alpha".into());
    initial.agents.activity.page = Some(
        precept_ui_core::activity::Page::parse(serde_json::json!({
            "daemon_started_ms": 1_763_640_000_000u64,
            "events": [{
                "id": 1,
                "at_ms": 1_763_640_120_000u64,
                "kind": "context",
                "via": "mcp",
                "project": "alpha",
                "client": "codex · codex 1",
                "outcome": "ok",
                "duration_ms": 4,
                "counts": {
                    "preferences": 5,
                    "contracts": 1,
                    "documents": 2,
                    "contract_status": "resolved"
                },
                "session": "aaaaaaaaaaaaaaaa",
                "stamp": {"release": "0.5.1", "head": "abcdef1234567"}
            }, {
                "id": 2,
                "at_ms": 1_763_640_110_000u64,
                "kind": "started",
                "via": "mcp",
                "project": "alpha",
                "client": "codex · codex 1",
                "outcome": "ok",
                "duration_ms": 1,
                "binding_source": "cwd",
                "stamp": {"release": "0.5.1", "head": "abcdef1234567"}
            }],
            "chain": { "ok": true, "entries": 3, "broken_at": null, "dropped": 4 }
        }))
        .unwrap(),
    );
    initial.assess.project = Some("alpha".into());
    initial.assess.loaded_key = Some((initial.epoch, "alpha".into()));
    initial.assess.data = Some(
        precept_ui_core::assess::Assess::parse(serde_json::json!({
            "chain": {"ok": true, "entries": 3, "dropped": 0},
            "coverage": {"connections": 2, "sessions": 1},
            "unknown": {"done_without_claims": 0, "historical_claims": 0, "not_run": []},
            "revisions": [
                {
                    "head": "abcdef1234567890abcdef1234567890abcdef12",
                    "current": true,
                    "releases": ["0.5.1"],
                    "first_ms": 1_763_640_000_000_u64,
                    "last_ms": 1_763_640_120_000_u64,
                    "reported": {"PASS": 1},
                    "observed": {"read": 1},
                    "gate_allowed": 0,
                    "sessions": []
                }
            ]
        }))
        .unwrap(),
    );
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .child(
                            ui::tabs(model)
                                .add_fn_id(
                                    "activity.sessions",
                                    move || model.with(|m| m.word(Msg::ActivityTabSessions)).into(),
                                    move || {
                                        shell::current(&model.get()) == shell::Destination::Sessions
                                    },
                                    move || shell::go(model, shell::Destination::Sessions),
                                )
                                .add_fn_id(
                                    "activity.assess",
                                    move || model.with(|m| m.word(Msg::ActivityTabAssess)).into(),
                                    move || {
                                        shell::current(&model.get()) == shell::Destination::Assess
                                    },
                                    move || shell::go(model, shell::Destination::Assess),
                                ),
                        )
                        .child(features::sessions::controls(model))
                        .child(
                            ui::button(model, "Switch ZH")
                                .test_id("test.act-zh")
                                .on_press(move || {
                                    model.update(|m| m.locale = precept_ui_core::i18n::Locale::ZhCn)
                                }),
                        ),
                )
                .child(
                    scroll().child(dynamic(move || match shell::current(&model.get()) {
                        shell::Destination::Sessions => {
                            features::sessions::page(model).into_element()
                        }
                        _ => features::assess::page(model).into_element(),
                    })),
                )
                .into_element()
        })
        .into_element()
}

#[test]
fn activity_pages_sessions_sheet_assess_dedup_agent_and_chinese() {
    let mut cfg = EngineConfig::new(Root::of::<ActivityRedesignWorkbench>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    cfg.environment.os = nsh_core::platform::Os::Linux;
    cfg.environment.idiom = nsh_core::platform::Idiom::Desktop;
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("Implement desktop matrix view").unwrap();
    app.hover("id:activity.sessions").unwrap();
    let selected = app
        .screen()
        .view_style("id:activity.sessions")
        .unwrap()
        .unwrap();
    assert!(
        selected.background_color.is_none_or(|rgba| rgba & 255 == 0),
        "hover must leave the sliding selection visible: {selected:?}"
    );
    assert_eq!(app.screen().count("id:sessions.list").unwrap(), 1);
    assert_eq!(app.screen().count("id:activity.list").unwrap(), 1);
    assert!(app.screen().shows("1 open · 0 closed"));
    assert!(app.screen().shows("Codex · MCP"));
    assert!(app.screen().shows("MCP binding: Codex: 1 cwd"));
    assert!(
        app.screen()
            .shows("Retained chain intact · 3 entries · 4 older entries removed")
    );
    assert_eq!(app.screen().count("id:activity.refresh").unwrap(), 1);
    assert!(!app.screen().texts().iter().any(|t| t.contains("v0.5.1")));
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Codex · codex"))
    );
    let detail = app
        .screen()
        .accessibility_description("id:activity.event >> nth=0")
        .unwrap()
        .unwrap();
    assert!(detail.contains("v0.5.1 · abcdef1"));
    assert!(app.screen().shows("6 reported check(s)"));
    for label in [
        "Fail 1",
        "Not run 1",
        "Skipped 1",
        "Historical passes 1",
        "Passes with unknown currency 1",
    ] {
        assert!(app.screen().shows(label), "{label}");
    }
    assert!(app.screen().shows("1 decision(s)"));

    // Open session detail sheet: items, decisions, claims, and pinned footer buttons.
    app.press("Implement desktop matrix view").unwrap();
    app.wait_for("Design matrix rows").unwrap();
    assert!(app.screen().shows("Wire matrix switches"));
    assert!(
        app.screen()
            .shows("• Keep all harness actions in one matrix")
    );
    let texts = app.screen().texts();
    let position = |needle: &str| texts.iter().position(|s| *s == needle).unwrap();
    assert!(position("Device check") < position("Windows shortcut"));
    assert!(position("Windows shortcut") < position("Linux shortcut"));
    assert!(position("Linux shortcut") < position("cargo test"));
    assert!(app.screen().shows("cargo test"));
    assert!(app.screen().shows("Checks the agent reported"));
    assert!(app.screen().shows("Reported, not verified by Precept."));
    assert_eq!(app.screen().count("id:sessions.delete").unwrap(), 1);
    app.press_key("Escape").unwrap();
    app.wait_for_gone("Design matrix rows", std::time::Duration::from_secs(5))
        .unwrap();

    // Assess tab renders shared fact strip and revisions list.
    app.press("id:activity.assess").unwrap();
    app.wait_for("Evidence chain").unwrap();
    assert!(app.screen().shows("Coverage"));
    assert!(app.screen().shows("Still unknown"));
    assert_eq!(app.screen().count("id:assess.revisions").unwrap(), 1);
    assert!(app.screen().shows("abcdef1"));

    // Chinese locale renders cleanly across Activity tabs.
    app.press("id:test.act-zh").unwrap();
    app.wait_for("证据链").unwrap();
    assert!(app.screen().shows("覆盖范围"));
    // Each fact keeps a short value; the sentence is its detail line.
    let texts = app.screen().texts();
    assert!(
        texts.iter().any(|t| t.ends_with("次 MCP 连接")),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with("保留 ") && t.ends_with("个工作会话"))
    );
    assert!(!texts.iter().any(|t| t.contains("连接 · 保留")));
    app.press("id:activity.sessions").unwrap();
    app.wait_for("进行中 1 · 已结束 0").unwrap();
}

fn setup_model() -> Model {
    use precept_ui_core::connection::{DaemonStatus, Discovery, Target};
    use precept_ui_core::operator::{Binding, ProfileInfo};

    let mut initial = ready_live_dashboard_model();
    initial.setup_open = true;
    initial.setup_tab = precept_ui_core::SetupTab::Connection;
    initial.sync_open = false;
    initial.onboarding_open = false;
    initial.phase = Phase::Ready;
    initial.connection.target = Target::Local;
    initial.connection.runtime = "/tmp/precept-runtime".into();
    initial.connection.endpoint = "/tmp/precept.sock".into();
    initial.connection_draft = initial.connection.clone();
    initial.probe = precept_ui_core::Probe::Found(Discovery {
        version: precept_ui_core::connection::DISCOVERY_VERSION,
        user: "operator".into(),
        helper: String::new(),
        runtime: "/tmp/precept-runtime".into(),
        endpoint: "/tmp/precept.sock".into(),
        systemd: true,
        unit_installed: true,
        release: env!("CARGO_PKG_VERSION").into(),
        daemon: DaemonStatus::Ready {
            profile_selected: true,
        },
        executable: false,
    });
    initial.last_duration_ms = Some(96);
    *initial.profile_info = Some(ProfileInfo {
        selected: true,
        binding: Some(Binding {
            profile_id: "a".repeat(32),
            generation: "b".repeat(32),
            owner_epoch: 1,
        }),
        path: Some("/home/u/.local/state/precept/profile.sqlite3".into()),
        ..Default::default()
    });
    initial.project_add.profile_selected = Some(true);
    let snapshot = Arc::make_mut(initial.data.as_mut().unwrap());
    snapshot.directory = vec![
        precept_ui_core::ProjectEntry {
            name: "alpha".into(),
            label: Some("Alpha display".into()),
            root: "/home/u/alpha".into(),
            state: "ready".into(),
            agents: true,
            propose: true,
            agent_maintain: false,
            gate: true,
            builtins: Vec::new(),
            overrides: Default::default(),
            defaults: Vec::new(),
        },
        precept_ui_core::ProjectEntry {
            name: "beta".into(),
            label: None,
            root: "/home/u/beta".into(),
            state: "unregistered".into(),
            agents: false,
            propose: false,
            agent_maintain: false,
            gate: false,
            builtins: Vec::new(),
            overrides: Default::default(),
            defaults: Vec::new(),
        },
    ];
    initial
}

#[component]
fn SetupWorkbench() -> impl IntoElement {
    console(signal(setup_model()))
}

#[component]
fn RuntimeErrorWorkbench() -> impl IntoElement {
    let mut initial = setup_model();
    initial.probe = precept_ui_core::Probe::Failed(
        precept_ui_core::connection::discovery_status::NO_EXECUTABLE,
    );
    console(signal(initial))
}

#[component]
fn EmptyWorkspacesWorkbench() -> impl IntoElement {
    let mut initial = setup_model();
    initial.setup_tab = precept_ui_core::SetupTab::Workspaces;
    initial.selected_project = None;
    let snapshot = Arc::make_mut(initial.data.as_mut().unwrap());
    snapshot.directory.clear();
    snapshot.projects.clear();
    console(signal(initial))
}

#[component]
fn UnavailableWorkspacesWorkbench() -> impl IntoElement {
    let mut initial = setup_model();
    initial.setup_tab = precept_ui_core::SetupTab::Workspaces;
    initial.phase = Phase::Unavailable;
    console(signal(initial))
}

#[component]
fn OfflineSyncWorkbench() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = false;
    initial.sync_open = true;
    *initial.profile_info = None;
    console(signal(initial))
}

#[component]
fn SyncErrorWorkbench() -> impl IntoElement {
    let mut initial = setup_model();
    initial.setup_open = false;
    initial.sync_open = true;
    initial.sync.error = Some("InvalidRequest".into());
    console(signal(initial))
}

fn desktop_config(root: Root) -> EngineConfig {
    let mut config = EngineConfig::new(root);
    config.viewport = Size::new(px(1180.0), px(780.0));
    config
}

fn assert_horizontal_fit(app: &nsh_testing::Headless, selectors: &[&str]) {
    for selector in selectors {
        let bounds = app
            .screen()
            .layout(selector)
            .unwrap()
            .unwrap_or_else(|| panic!("no layout for {selector}"))
            .bounds;
        assert!(bounds.origin.x.0 >= 0.0, "{selector}: {bounds:?}");
        assert!(
            bounds.origin.x.0 + bounds.size.width.0 <= 1180.0,
            "{selector} exceeds Desktop width: {bounds:?}"
        );
    }
}

#[test]
fn runtime_setup_is_status_led_listed_keyboard_reachable_and_chinese_fits() {
    let mut app =
        nsh_testing::Headless::start(desktop_config(Root::of::<SetupWorkbench>())).unwrap();
    app.wait_for("Precept is running").unwrap();
    app.wait_for("Connected to This computer · Profile selected")
        .unwrap();
    // A local daemon on Windows and macOS has no systemd row and names its
    // executable.
    let executable_mode = cfg!(any(target_os = "windows", target_os = "macos"));
    let service = if executable_mode {
        "Daemon executable"
    } else {
        "Daemon service"
    };
    for text in [service, "Daemon", "Profile", "Answering · 96 ms", "In use"] {
        assert!(app.screen().shows(text), "missing check {text}");
    }
    assert_eq!(app.screen().shows("systemd user session"), !executable_mode);
    assert!(
        !app.screen().shows("Version"),
        "separate Version row should be merged into Daemon service"
    );
    for id in [
        "id:setup.guide.reopen",
        "id:setup.connection",
        "id:setup.profile",
        "id:connection.target.local",
        "id:connection.target.synthetic",
        "id:connection.check-again",
    ] {
        app.wait_for(id).unwrap();
    }
    // This computer is the first target; every coordinate comes from the
    // checks, so there are no manual fields.
    let x = |app: &nsh_testing::Headless, id: &str| {
        app.screen().layout(id).unwrap().unwrap().bounds.origin.x.0
    };
    assert!(x(&app, "id:connection.target.local") < x(&app, "id:connection.target.synthetic"));
    for removed in ["id:connection.advanced", "id:connection.runtime"] {
        assert_eq!(app.screen().count(removed).unwrap(), 0, "{removed}");
    }
    // No duplicate bottom Reconnect/Reload button while already connected with these settings.
    assert_eq!(app.screen().count("id:connection.connect").unwrap(), 0);
    app.press("id:setup.profile").unwrap();
    app.wait_for("id:profile.copy-path").unwrap();
    app.wait_for("/home/u/.local/state/precept/profile.sqlite3")
        .unwrap();

    app.press_key("mod+l").unwrap();
    app.wait_for("已连接 本机 · 已选择 Profile").unwrap();
    assert_horizontal_fit(&app, &["id:setup.status", "id:setup.profile"]);

    let mut app =
        nsh_testing::Headless::start(desktop_config(Root::of::<RuntimeErrorWorkbench>())).unwrap();
    app.wait_for("Install preceptd beside Precept Desktop.")
        .unwrap();
    assert!(app.screen().shows("Checks"));
}

#[test]
fn workspaces_use_row_menus_folder_names_and_cover_empty_unavailable_and_chinese() {
    let mut app =
        nsh_testing::Headless::start(desktop_config(Root::of::<SetupWorkbench>())).unwrap();
    app.wait_for("Precept is running").unwrap();
    app.press("id:nav.workspaces").unwrap();
    app.wait_for("2 project(s) registered. Switch the active project in the sidebar.")
        .unwrap();
    app.wait_for("Alpha display").unwrap();
    app.wait_for("alpha · alpha · master · Shared with agents · suggestions on")
        .unwrap();
    app.wait_for("beta · master · Not shared").unwrap();
    assert!(!app.screen().shows("/home/u/alpha"));
    assert_eq!(app.screen().count("id:workspace.row").unwrap(), 2);

    let center = |id: &str| {
        let bounds = app
            .screen()
            .layout(&format!("id:{id} >> nth=0"))
            .unwrap()
            .unwrap()
            .bounds;
        bounds.origin.y.0 + bounds.size.height.0 / 2.
    };
    for id in ["workspace.row-status", "workspace.row-actions"] {
        assert!((center(id) - center("workspace.row")).abs() <= 1., "{id}");
    }
    let beta_actions = "id:workspace.row-actions >> nth=1";
    app.press(beta_actions).unwrap();
    app.wait_for("id:workspace.register").unwrap();
    app.wait_for("id:workspace.edit").unwrap();
    app.wait_for("id:workspace.remove").unwrap();
    app.press("id:workspace.edit").unwrap();
    app.wait_for("id:project.edit.label").unwrap();
    app.press("id:workspace.edit.cancel").unwrap();
    app.wait_for_gone("id:project.edit.label", std::time::Duration::from_secs(5))
        .unwrap();

    app.press("id:workspace.row-actions >> nth=0").unwrap();
    app.press("id:workspace.remove").unwrap();
    app.wait_for("id:workspace.remove.confirm").unwrap();
    app.press("id:workspace.remove.cancel").unwrap();
    app.press("id:workspace.add-page").unwrap();
    for id in [
        "id:workspace.add.folder",
        "id:workspace.add.choose",
        "id:workspace.add.check",
        "id:workspace.add.name",
        "id:workspace.add.confirm",
        "id:workspace.add.cancel",
    ] {
        app.wait_for(id).unwrap();
    }
    // Add workspace opens over the page as a dialog.
    assert!(app.screen().matches("role:dialog").unwrap());
    app.press("id:workspace.add.cancel").unwrap();
    app.wait_for_gone("id:workspace.add.folder", std::time::Duration::from_secs(5))
        .unwrap();

    app.press_key("mod+l").unwrap();
    app.wait_for("已登记 2 个项目。可在左侧栏切换当前项目。")
        .unwrap();
    assert_horizontal_fit(&app, &["id:workspace.status", "id:workspace.list"]);

    let mut empty =
        nsh_testing::Headless::start(desktop_config(Root::of::<EmptyWorkspacesWorkbench>()))
            .unwrap();
    empty
        .wait_for("No projects registered yet. Add an existing Git checkout.")
        .unwrap();
    empty.wait_for("id:workspace.add-empty").unwrap();
    assert_eq!(empty.screen().count("id:workspace.row").unwrap(), 0);

    let mut unavailable =
        nsh_testing::Headless::start(desktop_config(Root::of::<UnavailableWorkspacesWorkbench>()))
            .unwrap();
    unavailable
        .wait_for("The project list could not be read. Reconnect, then try again.")
        .unwrap();
}

#[test]
fn personal_sync_forms_status_errors_offline_recovery_and_chinese_fit() {
    let mut app =
        nsh_testing::Headless::start(desktop_config(Root::of::<SetupWorkbench>())).unwrap();
    app.wait_for("Precept is running").unwrap();
    app.press("id:nav.personal-sync").unwrap();
    app.wait_for("Move preferences between devices").unwrap();
    app.wait_for("Connected to This computer · Profile selected. Export or import an encrypted preferences file.")
        .unwrap();
    for id in [
        "id:sync.export.password",
        "id:sync.export.output",
        "id:sync.export.choose",
        "id:sync.export.generate",
        "id:sync.export.show-password",
        "id:sync.export.confirm",
        "id:sync.import.file",
        "id:sync.import.choose",
        "id:sync.import.password",
        "id:sync.import.preview",
    ] {
        app.wait_for(id).unwrap();
    }
    app.type_text("id:sync.export.password", "desktop-test-passphrase")
        .unwrap();
    app.press("id:sync.export.show-password").unwrap();
    app.wait_for("Hide password").unwrap();
    app.type_text("id:sync.import.file", "preferences.age")
        .unwrap();
    app.type_text("id:sync.import.password", "desktop-test-passphrase")
        .unwrap();
    assert!(app.screen().enabled("id:sync.import.preview").unwrap());

    app.press_key("mod+l").unwrap();
    app.wait_for("在设备之间迁移偏好").unwrap();
    app.wait_for("导出加密偏好").unwrap();
    app.wait_for("导入并合并偏好").unwrap();
    assert_horizontal_fit(
        &app,
        &[
            "id:sync.status",
            "id:sync.export.confirm",
            "id:sync.import.preview",
        ],
    );

    let mut offline =
        nsh_testing::Headless::start(desktop_config(Root::of::<OfflineSyncWorkbench>())).unwrap();
    offline
        .wait_for("Connect to a live daemon before using personal sync.")
        .unwrap();
    offline.press("id:sync.go-connection").unwrap();
    offline
        .wait_for("Not connected. Choose where the daemon runs, then connect.")
        .unwrap();

    let mut error =
        nsh_testing::Headless::start(desktop_config(Root::of::<SyncErrorWorkbench>())).unwrap();
    error.wait_for("id:sync.error").unwrap();
    assert!(
        error
            .screen()
            .texts()
            .iter()
            .any(|text| text.starts_with("Personal sync failed:"))
    );
    assert_horizontal_fit(&error, &["id:sync.error"]);
}

#[component]
fn AgentTrustSettingsWorkbench() -> impl IntoElement {
    let mut initial = Model::fixture();
    initial.live = true;
    initial.settings = true;
    initial.select(0);
    let snapshot = Arc::make_mut(initial.data.as_mut().unwrap());
    let name = snapshot.projects[0].name.clone();
    snapshot.directory = vec![precept_ui_core::ProjectEntry {
        name: name.clone(),
        label: None,
        root: "/home/u/project".into(),
        state: "ready".into(),
        agents: true,
        propose: true,
        agent_maintain: true,
        gate: true,
        builtins: Vec::new(),
        overrides: Default::default(),
        defaults: Vec::new(),
    }];
    initial.daemon_settings.agent_maintain_personal = false;
    initial.daemon_settings.agent_maintained_personal_count = 2;
    initial
        .daemon_settings
        .agent_maintained_project_counts
        .insert(name, 3);
    initial.daemon_settings.loaded_epoch = Some(initial.epoch);
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            let destination = computed(move || model.with(shell::current));
            view()
                .flex_1()
                .child(scroll().flex_1().child(dynamic(move || {
                    if destination.get() == shell::Destination::Settings {
                        untracked(|| features::settings::appearance(model).into_element())
                    } else if destination.get() == shell::Destination::ProjectAccess {
                        features::agents::access_page(model).into_element()
                    } else {
                        features::settings::personal_trust(model).into_element()
                    }
                })))
        })
        .into_element()
}

#[test]
fn settings_and_agents_show_agent_maintain_warnings_and_counts() {
    let mut app =
        nsh_testing::Headless::start(desktop_config(Root::of::<AgentTrustSettingsWorkbench>()))
            .unwrap();
    app.wait_for("id:settings.tab.appearance").unwrap();
    assert_eq!(
        app.screen().count("id:settings.session-caps.save").unwrap(),
        0
    );
    app.press("id:settings.tab.application").unwrap();
    app.wait_for("id:settings.shortcuts").unwrap();
    app.wait_for("id:settings.tab.daemon").unwrap();
    app.press("id:settings.tab.daemon").unwrap();
    app.wait_for("Agent rule trust").unwrap();
    for id in [
        "id:global.agent-maintain.personal",
        "id:agents.access.maintain",
        "id:settings.agent-maintain.personal",
        "id:settings.agent-maintain.project",
    ] {
        assert_eq!(app.screen().count(id).unwrap(), 0);
    }
    app.wait_for("Off · 2 agent-confirmed rule(s) active")
        .unwrap();
    app.wait_for("On · 3 agent-confirmed rule(s) active")
        .unwrap();
    app.press("id:settings.trust.personal").unwrap();
    app.wait_for("id:global.agent-maintain.personal").unwrap();
    assert_eq!(app.screen().count("id:agents.access.maintain").unwrap(), 0);
    let mut agents =
        nsh_testing::Headless::start(desktop_config(Root::of::<AgentsMatrixWorkbench>())).unwrap();
    agents.wait_for("id:agents.project-access").unwrap();
    agents.press("id:agents.project-access").unwrap();
    for id in [
        "id:agents.access.share",
        "id:agents.access.propose",
        "id:agents.access.maintain",
        "id:agents.access.gate",
        "id:agents.repo.pointer",
        "id:agents.repo.exclude",
    ] {
        assert_eq!(agents.screen().count(id).unwrap(), 1);
    }
    assert_eq!(agents.screen().count("id:agents.matrix").unwrap(), 0);
    agents
        .wait_for("Rules, contracts and memory reach agents working in ~/alpha")
        .unwrap();
    agents.wait_for("Not recommended").unwrap();
    let title = "Allow suggestions & work sessions";
    assert!(agents.screen().shows(title));
    assert_eq!(
        agents
            .screen()
            .count(&format!("role:button[{title}]"))
            .unwrap(),
        0
    );
}

#[test]
fn settings_session_caps_controls_validate_and_enable_save() {
    let mut app =
        nsh_testing::Headless::start(desktop_config(Root::of::<AgentTrustSettingsWorkbench>()))
            .unwrap();
    app.wait_for("id:settings.tab.daemon").unwrap();
    app.press("id:settings.tab.daemon").unwrap();
    app.wait_for("Work-session limits").unwrap();
    for id in [
        "id:settings.session-caps.sessions",
        "id:settings.session-caps.items",
        "id:settings.session-caps.claims",
        "id:settings.session-caps.constraints",
        "id:settings.session-caps.takeovers",
        "id:settings.session-caps.decisions",
        "id:settings.session-caps.inactive-decisions",
        "id:settings.session-caps.save",
        "id:settings.session-caps.reset",
    ] {
        app.wait_for(id).unwrap();
    }

    // Out-of-range value surfaces inline validation message.
    app.clear("id:settings.session-caps.claims").unwrap();
    app.type_text("id:settings.session-caps.claims", "0")
        .unwrap();
    app.wait_for("Enter whole numbers within each limit's valid range.")
        .unwrap();

    app.clear("id:settings.session-caps.claims").unwrap();
    app.type_text("id:settings.session-caps.claims", "999")
        .unwrap();
    app.wait_for("Enter whole numbers within each limit's valid range.")
        .unwrap();

    // Valid edited value clears the validation message.
    app.clear("id:settings.session-caps.claims").unwrap();
    app.type_text("id:settings.session-caps.claims", "36")
        .unwrap();
    app.wait_for_gone(
        "Enter whole numbers within each limit's valid range.",
        std::time::Duration::from_secs(5),
    )
    .unwrap();
}

#[test]
fn cancelling_a_harness_preview_leaves_the_observed_entry_installed() {
    let mut app =
        nsh_testing::Headless::start(desktop_config(Root::of::<AgentsMatrixWorkbench>())).unwrap();
    app.wait_for("id:agents.mcp.claude").unwrap();
    app.press("id:agents.mcp.claude").unwrap();
    app.wait_for("Remove this Precept entry?").unwrap();
    app.press("id:agents.preview.cancel").unwrap();
    app.wait_for_gone("id:agents.preview.apply", std::time::Duration::from_secs(5))
        .unwrap();
    app.press("id:agents.mcp.claude").unwrap();
    app.wait_for("Remove this Precept entry?").unwrap();
}

#[test]
fn sidebar_scrolls_between_the_pinned_switcher_and_footer() {
    let mut cfg = EngineConfig::new(Root::of::<ShellLiveWorkbench>());
    cfg.viewport = Size::new(px(960.), px(600.));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.wait_for("What agents receive in alpha").unwrap();
    let bounds =
        |app: &nsh_testing::Headless, id: &str| app.screen().layout(id).unwrap().unwrap().bounds;
    let foot = bounds(&app, "id:nav.settings");
    let status = bounds(&app, "id:palette.open");
    assert!(foot.origin.y.0 + foot.size.height.0 <= status.origin.y.0);
    assert!(status.origin.y.0 + status.size.height.0 <= 600.);
    app.scroll("id:nav.dashboard", px(1500.)).unwrap();
    app.wait_until(
        "last destination above settings",
        std::time::Duration::from_secs(5),
        |s| {
            let last = s.layout("id:nav.diagnostics").unwrap().unwrap().bounds;
            last.origin.y.0 + last.size.height.0 <= foot.origin.y.0
        },
    )
    .unwrap();
    assert_eq!(bounds(&app, "id:nav.settings"), foot);
}
