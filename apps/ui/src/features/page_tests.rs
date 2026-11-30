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
    let mut app = nsh_testing::Headless::start(EngineConfig::new(Root::of::<LongRules>())).unwrap();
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
    app.wait_for("Effective context").unwrap();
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
    app.wait_for("3 waiting").unwrap();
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
                    let current = model.get_untracked();
                    if current.opacity != next || current.opacity_preview.is_some() {
                        model.update(|m| {
                            m.opacity = next;
                            m.opacity_preview = None;
                        });
                    }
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
        gate: false,
        builtins: vec!["destructive-git-guard".into()],
    }];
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
    let model = signal(initial);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || {
            view()
                .flex_1()
                .child(features::review::rules_tabs(model))
                .child(
                    view()
                        .h(px(600.0))
                        .child(scroll().child(section_page(model))),
                )
                .child(features::builtins::recommend_dialog(model))
                .child(features::preferences::detail_dialog(model))
                .into_element()
        })
        .into_element()
}

#[test]
fn builtin_rules_tab_renders_catalog_gate_warning_and_recommend_preview() {
    let mut app =
        nsh_testing::Headless::start(EngineConfig::new(Root::of::<BuiltinRulesView>())).unwrap();
    // Effective view renders the active built-in rule.
    app.wait_for("Built-in rules").unwrap();
    assert!(app.screen().shows("Block destructive Git history rewrites"));

    // Switch to the Built-in tab and inspect the catalog, counts, and gate-off warning.
    app.press("id:rules.builtin").unwrap();
    app.wait_for("Workflow & memory discipline").unwrap();
    assert!(app.screen().shows("Safety guards (pre-tool gate)"));
    assert!(app.screen().shows("1/7 enabled"));
    assert!(app.screen().shows(
        "Pre-tool gate is off for this workspace — turn it on in Agents to enforce safety guards."
    ));

    // Pressing Enable recommended opens the preview dialog listing the rules.
    app.press("id:rules.builtin.enable-recommended").unwrap();
    app.wait_for("Enable recommended built-in rules").unwrap();
    assert!(app.screen().shows("Enable 7 rules"));
}
