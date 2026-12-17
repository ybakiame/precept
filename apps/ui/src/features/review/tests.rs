use super::actions::error_msg;
use super::delete::delete_dialog;
use super::*;
use nsh_engine::{EngineConfig, Root};
use precept_ui_core::operator::{
    Binding, PeerDemotion, PreferencePage, PreferenceRecord, ProfileInfo, ReviewEvidence,
    ReviewInspect, ReviewQueue, ReviewRelated, ReviewRelation, digest_hex, proposal_digest,
};
use std::time::Duration;

fn binding() -> Binding {
    Binding {
        profile_id: "a".repeat(32),
        generation: "b".repeat(32),
        owner_epoch: 1,
    }
}
fn record(id: i64, status: &str, revision: i64) -> PreferenceRecord {
    let key = format!("synthetic-key-{id}");
    PreferenceRecord {
        rule: Default::default(),
        enabled: true,
        id,
        scope: Scope::Global,
        key: key.clone(),
        value: "synthetic-value".into(),
        tags: vec!["synthetic".into()],
        status: status.into(),
        revision,
        origin: Origin::Agent,
        proposal_digest: digest_hex(&proposal_digest(
            &Scope::Global,
            None,
            &key,
            "synthetic-value",
            Origin::Agent,
            &["synthetic".to_owned()],
            &Default::default(),
        )),
        created_at: "2026-01-01T00:00:00Z".into(),
        updated_at: "2026-01-01T00:00:00Z".into(),
        agent_confirmation: None,
    }
}
fn observe_inspect(m: &mut Model) {
    let inspect = m.operator.inspect.clone().unwrap();
    let request = m.operator_read("profile.review.inspect").unwrap();
    assert!(m.complete_operator(&request, Ok(serde_json::to_value(inspect).unwrap()),));
}
/// A local, write-granted operator with one suggested queue row and its exact
/// inspect snapshot. No daemon: these tests exercise rendering and the
/// prepare/refuse guards, never a real submit.
fn queue_model() -> Model {
    let mut m = Model::loading();
    m.connection.target = Target::Local;
    m.connection.runtime = std::env::temp_dir().to_str().unwrap().into();
    m.connection.endpoint = "synthetic".into();
    m.operator.open = true;
    m.operator.global = true;
    m.operator.info = Some(ProfileInfo {
        selected: true,
        binding: Some(binding()),
        ..Default::default()
    });
    m.operator.queue = Some(ReviewQueue {
        binding: binding(),
        commit_sequence: 5,
        records: vec![record(7, "suggested", 1)],
        next_after_id: None,
    });
    m.operator.queue_watermark = 5;
    m.operator.selected_id = Some(7);
    m.operator.inspect = Some(ReviewInspect {
        binding: binding(),
        commit_sequence: 6,
        record: record(7, "suggested", 1),
        decisions: vec![],
        peer_demotions: vec![],
        peer_demotion_total: 0,
        related: vec![],
        related_total: 0,
        evidence: None,
    });
    m.operator.inspect_revision = 1;
    observe_inspect(&mut m);
    m
}
fn peer_model() -> Model {
    let mut m = queue_model();
    m.operator.review_tab = ReviewTab::Detail;
    let inspect = m.operator.inspect.as_mut().unwrap();
    inspect.peer_demotions = vec![
        PeerDemotion {
            id: 100,
            revision: 1,
        },
        PeerDemotion {
            id: 101,
            revision: 1,
        },
    ];
    inspect.peer_demotion_total = 20;
    m
}
fn confirmed_model() -> Model {
    let mut m = queue_model();
    m.operator.review_tab = ReviewTab::Detail;
    m.operator.queue = None;
    m.operator.inspect = Some(ReviewInspect {
        binding: binding(),
        commit_sequence: 6,
        record: record(7, "confirmed", 2),
        decisions: vec![],
        peer_demotions: vec![],
        peer_demotion_total: 0,
        related: vec![],
        related_total: 0,
        evidence: None,
    });
    m.operator.inspect_revision = 2;
    observe_inspect(&mut m);
    m
}
fn empty_queue_model() -> Model {
    let mut m = queue_model();
    m.operator.queue = Some(ReviewQueue {
        binding: binding(),
        commit_sequence: 5,
        records: vec![],
        next_after_id: None,
    });
    m.operator.inspect = None;
    m.operator.selected_id = None;
    m
}
fn stale_arm_model() -> Model {
    let mut m = queue_model();
    m.operator.delete_arm = Some(DeleteArm {
        retype: "7".into(),
        id: 7,
        revision: 2,
        proposal_digest: record(7, "suggested", 1).proposal_digest,
    });
    m
}

#[component]
fn QueueConsole() -> impl IntoElement {
    crate::console(signal(queue_model()))
}
#[component]
fn SelectedListConsole() -> impl IntoElement {
    let mut m = queue_model();
    m.operator.pane = Pane::Preferences;
    m.operator.mode = ReviewMode::Personal;
    m.operator.review_tab = ReviewTab::Detail;
    m.operator.page = Some(PreferencePage {
        binding: binding(),
        records: vec![record(7, "suggested", 1)],
        next_after_id: None,
    });
    crate::console(signal(m))
}
#[component]
fn PeerConsole() -> impl IntoElement {
    crate::console(signal(peer_model()))
}
#[component]
fn DuplicateQueueConsole() -> impl IntoElement {
    let mut m = queue_model();
    let mut duplicate = record(8, "suggested", 1);
    duplicate.key = record(7, "suggested", 1).key;
    duplicate.value = record(7, "suggested", 1).value;
    m.operator.queue.as_mut().unwrap().records.push(duplicate);
    crate::console(signal(m))
}
#[component]
fn EvidenceConsole() -> impl IntoElement {
    let mut m = queue_model();
    m.selected_project = Some("alpha".into());
    m.operator.global = false;
    m.operator.mode = ReviewMode::Project;
    m.operator.review_tab = ReviewTab::Detail;
    let scope = Scope::Project {
        name: "alpha".into(),
    };
    let mut inspected = record(7, "suggested", 1);
    inspected.scope = scope.clone();
    inspected.rule.applies_to.paths = vec!["src/".into(), "Cargo.toml".into()];
    m.operator.queue.as_mut().unwrap().records[0] = inspected.clone();
    let inspect = m.operator.inspect.as_mut().unwrap();
    inspect.record = inspected;
    inspect.related = vec![ReviewRelated {
        id: 8,
        revision: 1,
        key: "synthetic-key-7".into(),
        relation: ReviewRelation::Duplicate,
    }];
    inspect.related_total = 1;
    inspect.evidence = Some(ReviewEvidence {
        gate_denials: 2,
        last_gate_denial_ms: Some(1_763_640_000_000),
    });
    observe_inspect(&mut m);
    crate::console(signal(m))
}
#[component]
fn ConfirmedConsole() -> impl IntoElement {
    crate::console(signal(confirmed_model()))
}
#[component]
fn EmptyQueueConsole() -> impl IntoElement {
    crate::console(signal(empty_queue_model()))
}
#[component]
fn UnobservedQueueConsole() -> impl IntoElement {
    let mut m = empty_queue_model();
    m.operator.queue = None;
    crate::console(signal(m))
}
#[component]
fn DriftedEmptyQueueConsole() -> impl IntoElement {
    let mut m = empty_queue_model();
    m.operator.queue.as_mut().unwrap().commit_sequence = 8;
    crate::console(signal(m))
}
#[component]
fn SwitchedHistoryConsole() -> impl IntoElement {
    let mut m = queue_model();
    m.operator.selected_id = Some(8);
    m.operator.review_tab = ReviewTab::History;
    crate::console(signal(m))
}
#[component]
fn LiteralSourceConsole() -> impl IntoElement {
    let mut m = peer_model();
    m.operator.inspect.as_mut().unwrap().record.value =
        format!("{}\n\u{202e}source-tail", "s".repeat(490));
    crate::console(signal(m))
}
#[component]
fn StaleDeleteDialog() -> impl IntoElement {
    let model = signal(stale_arm_model());
    let delete_open = signal(true);
    view()
        .child(text("delete-tier-fixture"))
        .child(delete_dialog(model, delete_open, element_ref()))
}
#[component]
fn HiddenDeleteDialog() -> impl IntoElement {
    let model = signal(stale_arm_model());
    let delete_open = signal(false);
    view()
        .child(text("delete-tier-fixture"))
        .child(delete_dialog(model, delete_open, element_ref()))
}
fn start<C: nsh_core::element::Component>() -> nsh_testing::Headless
where
    C::Props: Default,
{
    let mut cfg = EngineConfig::new(Root::of::<C>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    nsh_testing::Headless::start(cfg).unwrap()
}

#[test]
fn a_selected_record_opens_one_sheet_with_detail_and_history() {
    let mut app = start::<QueueConsole>();
    // Detail and history together in the record's sheet (no tabs).
    app.wait_for("Show full digest").unwrap();
    app.wait_for("No decisions recorded for this record")
        .unwrap();
    app.press("Close detail").unwrap();
    app.wait_for_gone("Show full digest", Duration::from_secs(5))
        .unwrap();
    // The list stays; the row reopens it with a fresh exact read (no
    // daemon in this fixture, so that read is covered by the real-process
    // tests).
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
}

#[test]
fn detail_digest_prefix_expands_and_peer_disclosure_names_total() {
    let mut app = start::<PeerConsole>();
    app.wait_for("Show full digest").unwrap();
    let full = record(7, "suggested", 1).proposal_digest;
    // Only the 16-hex prefix is shown until an explicit expand.
    assert!(!app.screen().texts().iter().any(|t| t.contains(&full)));
    assert!(app.screen().texts().iter().any(|t| t.contains(&full[..16])));
    app.press("Show full digest").unwrap();
    app.wait_until("full digest", Duration::from_secs(5), |s| {
        s.texts().iter().any(|t| t.contains(&full))
    })
    .unwrap();
    // A truncated peer preview still discloses the authoritative total.
    app.wait_for("Deprecates 20 same-key confirmed records (ids 100, 101, …)")
        .unwrap();
}

#[test]
fn duplicate_queue_rows_are_marked_without_implicit_selection() {
    let mut app = start::<DuplicateQueueConsole>();
    app.wait_for("Duplicates ×2").unwrap();
    app.wait_for("Possible duplicates in the loaded queue are marked; each record still requires its own exact review.")
        .unwrap();
    assert!(app.screen().shows("#7 · synthetic-key-7"));
    assert!(!app.screen().shows("Confirm 2…"));
}

#[test]
fn detail_shows_scope_related_records_and_retained_gate_evidence() {
    let mut app = start::<EvidenceConsole>();
    app.wait_for("id:rule-document.read-only").unwrap();
    app.wait_for("Applies to paths src/, Cargo.toml").unwrap();
    app.wait_for("Duplicate content · #8 · synthetic-key-7 · r1")
        .unwrap();
    app.wait_until("gate evidence", Duration::from_secs(5), |s| {
        let texts = s.texts();
        texts
            .iter()
            .any(|t| t.contains("2 gate denial(s) exist in retained project evidence."))
            && texts
                .iter()
                .any(|t| t.contains("Last gate denial: Nov 20, 2025"))
    })
    .unwrap();
}

#[test]
fn deprecate_confirmed_discloses_impact_and_prepares() {
    let mut app = start::<ConfirmedConsole>();
    app.wait_for("Deprecation makes the record inactive in agent effective context.")
        .unwrap();
    app.press("Deprecate preference…").unwrap();
    app.wait_for("Nothing is written until you apply it")
        .unwrap();
    // The prepared destructive-tier card repeats the impact disclosure.
    assert!(
        app.screen()
            .shows("Deprecation makes the record inactive in agent effective context.")
    );
}

#[test]
fn delete_tier_refuses_blind_enter_and_wrong_retype_then_arms_exact() {
    let mut app = start::<QueueConsole>();
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
    app.press_key("alt+shift+q").unwrap();
    app.wait_for("Delete global preference #7?").unwrap();
    app.wait_for("Type the ID exactly to arm deletion").unwrap();
    // A blind Enter on the focused, empty retype field prepares nothing.
    app.type_text("Retype the exact ID", "").unwrap();
    app.press_key("Enter").unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
    // The exact id arms the tier; Enter prepares the delete (no submit here).
    app.type_text("Retype the exact ID", "7").unwrap();
    app.wait_for("Deletion armed; apply to commit").unwrap();
    app.press_key("Enter").unwrap();
    app.wait_for("Nothing is written until you apply it")
        .unwrap();
    assert!(app.screen().shows(
            "This permanently removes the record's content and its decision history. Receipts remain as identity-only proof; the database file is not securely erased."
        ));
    // Cancelling the prepared delete disarms; a fresh tier refuses a wrong id.
    app.press("Cancel").unwrap();
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
    app.press_key("alt+shift+q").unwrap();
    app.wait_for("Delete global preference #7?").unwrap();
    app.type_text("Retype the exact ID", "8").unwrap();
    app.wait_for("The typed ID does not match").unwrap();
    app.press_key("Enter").unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
}

#[test]
fn delete_dialog_stale_arm_never_arms_even_with_exact_text() {
    let mut app = start::<StaleDeleteDialog>();
    app.wait_for("Delete global preference #7?").unwrap();
    // The armed revision no longer matches the reviewed record: the exact
    // retype text still cannot arm the commitment.
    app.type_text("Retype the exact ID", "").unwrap();
    app.press_key("Enter").unwrap();
    assert!(!app.screen().shows("Deletion armed; apply to commit"));
    assert!(!app.screen().shows("Nothing is written until you apply it"));
}

#[test]
fn delete_dialog_hidden_when_not_open() {
    let mut app = start::<HiddenDeleteDialog>();
    app.wait_for("delete-tier-fixture").unwrap();
    assert!(!app.screen().shows("Delete global preference #7?"));
    assert!(!app.screen().shows("Type the ID exactly to arm deletion"));
}

#[test]
fn empty_queue_is_a_valid_state_never_unavailable() {
    let mut app = start::<EmptyQueueConsole>();
    app.wait_for("No pending suggestions").unwrap();
    assert!(!app.screen().shows("Unavailable"));
    app.press_key("mod+l").unwrap();
    app.wait_for("没有待审建议").unwrap();
}

#[test]
fn review_copy_ships_in_english_and_chinese() {
    let mut app = start::<QueueConsole>();
    app.wait_for("This project").unwrap();
    app.wait_for("Personal").unwrap();
    // Scope tab carries the observed count for the loaded scope.
    assert!(app.screen().shows("1"));
    app.wait_for("Show full digest").unwrap();
    app.press_key("mod+l").unwrap();
    app.wait_for("本项目").unwrap();
    app.wait_for("个人").unwrap();
    app.wait_for("显示完整摘要").unwrap();
    app.wait_for("该记录尚无决定历史").unwrap();
}

#[test]
fn compact_and_large_viewports_render_the_review_workspace() {
    let mut app = start::<QueueConsole>();
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
    app.set_viewport(Size::new(px(640.0), px(480.0))).unwrap();
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
    app.press_key("alt+ArrowRight").unwrap();
    app.wait_for("Show full digest").unwrap();
    app.set_viewport(Size::new(px(1080.0), px(760.0))).unwrap();
    app.wait_for("Show full digest").unwrap();
}

#[test]
fn delete_dialog_escape_dismisses_and_disarms() {
    let mut app = start::<QueueConsole>();
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
    app.press_key("alt+shift+q").unwrap();
    app.wait_for("Delete global preference #7?").unwrap();
    app.type_text("Retype the exact ID", "7").unwrap();
    app.press_key("Escape").unwrap();
    app.wait_for_gone("Delete global preference #7?", Duration::from_secs(5))
        .unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
    app.press_key("alt+shift+q").unwrap();
    app.wait_for("Delete global preference #7?").unwrap();
    assert_eq!(
        app.screen().input_text("Retype the exact ID").unwrap(),
        Some("")
    );
    app.press_key("Enter").unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
}

#[test]
fn unloaded_queue_does_not_claim_no_pending_suggestions() {
    let mut app = start::<UnobservedQueueConsole>();
    app.wait_for("Loading pending suggestions…").unwrap();
    assert!(!app.screen().shows("No pending suggestions"));
}

#[test]
fn empty_later_queue_page_still_discloses_drift() {
    let mut app = start::<DriftedEmptyQueueConsole>();
    app.wait_for("No pending suggestions").unwrap();
    app.wait_for("The Profile changed 3 time(s) since this list loaded; refresh to see it.")
        .unwrap();
    // Implementation detail stays out of the page.
    assert!(!app.screen().texts().iter().any(|t| t.contains("watermark")));
    app.press_key("mod+l").unwrap();
    app.wait_for("此列表加载后 Profile 又变化了 3 次；请刷新查看。")
        .unwrap();
}

#[test]
fn history_never_renders_the_previous_selection() {
    let mut app = start::<SwitchedHistoryConsole>();
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
    // Selection 8 is not the inspected record: no sheet, and never #7's
    // detail or history in its place.
    assert!(!app.screen().shows("No decisions recorded for this record"));
    assert!(!app.screen().shows("Show full digest"));
}

#[test]
fn exact_detail_preserves_value_characters_and_explains_authority() {
    let mut app = start::<LiteralSourceConsole>();
    app.wait_for("Show full digest").unwrap();
    app.wait_until("escaped source tail", Duration::from_secs(5), |s| {
        s.texts()
            .iter()
            .any(|t| t.contains("\\n\\u{202e}source-tail"))
    })
    .unwrap();
    // The authority notes sit behind the record's info button.
    assert!(
        app.screen()
            .count("role:button[About this record]")
            .unwrap()
            > 0
    );
    app.wait_for("synthetic").unwrap();
    app.wait_until("origin named", Duration::from_secs(5), |s| {
        s.texts().iter().any(|t| t.ends_with("· Source Agent"))
    })
    .unwrap();
    app.press_key("mod+l").unwrap();
    app.wait_until("localized revision", Duration::from_secs(5), |s| {
        s.texts().iter().any(|t| t.contains("修订 1"))
    })
    .unwrap();
}

#[test]
fn focus_shortcut_disarms_delete_before_apply() {
    let mut app = start::<QueueConsole>();
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
    app.press_key("alt+shift+q").unwrap();
    app.wait_for("Delete global preference #7?").unwrap();
    app.type_text("Retype the exact ID", "7").unwrap();
    app.wait_for("Deletion armed; apply to commit").unwrap();
    app.press_key("Escape").unwrap();
    app.wait_for_gone("Delete global preference #7?", Duration::from_secs(5))
        .unwrap();
    app.press_key("alt+shift+v").unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
    app.press_key("alt+shift+q").unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
    assert!(!app.screen().shows("Deletion armed; apply to commit"));
}

#[test]
fn precise_review_errors_map_without_raw_diagnostics() {
    for (code, expected) in [
        ("ReviewMismatch", Msg::ReviewMismatch),
        ("Conflict", Msg::ReviewErrorConflict),
        ("InvalidTransition", Msg::ReviewErrorInvalidTransition),
        ("Unauthorized", Msg::ReviewErrorUnauthorized),
        ("Busy", Msg::ReviewErrorBusy),
        ("Capacity", Msg::ReviewErrorCapacity),
        ("Unavailable", Msg::ReviewErrorUnavailable),
        ("OutcomeUnknown", Msg::OperatorUnknown),
        ("unknown", Msg::ReviewErrorGeneric),
    ] {
        assert_eq!(error_msg(code, false), expected);
    }
}

#[test]
fn preparing_a_decision_does_not_implicitly_expand_its_digest() {
    let mut app = start::<QueueConsole>();
    app.wait_for("#7 · synthetic-key-7 · r1").unwrap();
    let full = record(7, "suggested", 1).proposal_digest;
    app.press_key("alt+shift+y").unwrap();
    app.wait_for("Nothing is written until you apply it")
        .unwrap();
    assert!(!app.screen().texts().join("").contains(&full));
    app.press("Cancel").unwrap();
    app.wait_for_gone(
        "Nothing is written until you apply it",
        Duration::from_secs(5),
    )
    .unwrap();
    app.press("Show full digest").unwrap();
    app.press_key("alt+shift+y").unwrap();
    app.wait_for("Nothing is written until you apply it")
        .unwrap();
    assert!(app.screen().texts().join("").contains(&full));
}

#[test]
fn selected_list_uses_one_exact_inspector_and_one_set_of_decisions() {
    let mut app = start::<SelectedListConsole>();
    app.set_viewport(Size::new(px(640.0), px(480.0))).unwrap();
    app.wait_for("#7 · synthetic-key-7 · suggested · r1")
        .unwrap();
    app.wait_for("Show full digest").unwrap();
    assert!(!app.screen().shows("Check before writing"));
    assert_eq!(
        app.screen()
            .count("role:button[Confirm preference…]")
            .unwrap(),
        1
    );
    assert_eq!(
        app.screen()
            .count("role:button[Reject preference…]")
            .unwrap(),
        1
    );
    app.press("Confirm preference…").unwrap();
    app.wait_for("Nothing is written until you apply it")
        .unwrap();
}

#[test]
fn compact_delete_tier_keeps_retype_validation_and_explicit_apply() {
    let mut app = start::<SelectedListConsole>();
    app.set_viewport(Size::new(px(640.0), px(480.0))).unwrap();
    app.press_key("alt+shift+q").unwrap();
    app.wait_for("Delete global preference #7?").unwrap();
    app.type_text("Retype the exact ID", "8").unwrap();
    app.wait_for("The typed ID does not match").unwrap();
    app.press_key("Enter").unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
    app.press_key("alt+shift+v").unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
    app.press_key("Escape").unwrap();
    app.wait_for_gone("Delete global preference #7?", Duration::from_secs(5))
        .unwrap();
}

#[test]
fn duplicates_are_counted_by_exact_content() {
    let same = |id: i64| {
        let mut r = record(id, "suggested", 1);
        r.key = "shared".into();
        r
    };
    let mut other_tags = same(4);
    other_tags.tags = vec!["other".into()];
    let records = vec![
        same(1),
        record(2, "suggested", 1),
        same(3),
        other_tags,
        same(5),
    ];
    assert_eq!(
        super::queue::duplicate_counts(&records),
        vec![2, 0, 2, 0, 2]
    );
    assert!(super::queue::duplicate_counts(&[]).is_empty());
}

#[component]
fn ReviewRedesignConsole() -> impl IntoElement {
    let mut m = queue_model();
    m.selected_project = Some("alpha".into());
    m.operator.global = true;
    m.operator.selected_id = None;
    let mut second = record(8, "suggested", 1);
    second.key = "test-discipline".into();
    second.value = "Run cargo test before finishing.".into();
    second.tags = vec!["testing".into()];
    m.operator.queue.as_mut().unwrap().records.push(second);
    crate::console(signal(m))
}

#[test]
fn review_page_groups_by_scope_filters_opens_decision_sheet_and_localizes() {
    let mut app = start::<ReviewRedesignConsole>();
    app.wait_for("synthetic-key-7").unwrap();
    assert!(app.screen().shows("#7 · r1"));
    assert!(app.screen().shows("test-discipline"));
    assert!(app.screen().shows("#8 · r1"));
    // Scope group header and relative time (never raw RFC3339 or UTC stamp).
    assert!(app.screen().shows("global · 2"));
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("2026-01-01 00:00 UTC"))
    );
    // The inbox has no deprecated-record filter; scoped record lists do.
    assert_eq!(app.screen().count("Show deprecated").unwrap(), 0);
    assert!(
        app.screen()
            .shows("Confirming here affects all projects in this Profile.")
    );
    assert_eq!(app.screen().count("id:review.scope.notice").unwrap(), 1);
    // Stable test_ids for scope switcher and filter input.
    assert_eq!(app.screen().count("id:review.scope.personal").unwrap(), 1);
    assert_eq!(app.screen().count("id:review.filter").unwrap(), 1);

    // Filter narrows rows cleanly.
    app.type_text("id:review.filter", "test-discipline")
        .unwrap();
    app.wait_for_gone("synthetic-key-7", Duration::from_secs(5))
        .unwrap();
    assert!(app.screen().shows("test-discipline"));
    app.clear("id:review.filter").unwrap();
    app.wait_for("synthetic-key-7").unwrap();

    app.press_key("mod+l").unwrap();
    app.wait_for("全局 · 2").unwrap();
    assert!(app.screen().shows("1月1日"));
}

#[test]
fn review_decision_sheet_shows_one_decision_pair_and_localizes() {
    let mut app = start::<QueueConsole>();
    app.wait_for("Rule text").unwrap();
    assert!(app.screen().shows("Applies to (optional)"));
    assert!(
        app.screen()
            .count("id:rule-document.block.actions")
            .unwrap()
            == 0
    );
    assert!(app.screen().count("id:rule-document.format").unwrap() == 0);
    assert!(app.screen().count("id:rule-document.slash").unwrap() == 0);
    assert!(app.screen().count("id:rule-document.body").unwrap() == 0);
    assert!(app.screen().shows("Checks"));
    assert!(app.screen().shows("Provenance and digest"));
    assert_eq!(app.screen().count("id:review.confirm").unwrap(), 1);
    assert_eq!(app.screen().count("id:review.reject").unwrap(), 1);
    assert_eq!(app.screen().count("id:review.edit").unwrap(), 1);
    assert_eq!(app.screen().count("id:review.delete").unwrap(), 1);
    assert_eq!(app.screen().count("id:review.digest-toggle").unwrap(), 1);
    app.press_key("mod+l").unwrap();
    app.wait_for("规则正文").unwrap();
    assert!(app.screen().shows("适用范围（可选）"));
    assert!(app.screen().shows("核查"));
    assert_eq!(app.screen().count("id:review.confirm").unwrap(), 1);
    assert_eq!(app.screen().count("id:review.reject").unwrap(), 1);
}

#[component]
fn RuleDocumentReview() -> impl IntoElement {
    let mut initial = queue_model();
    initial.selected_project = Some("alpha".into());
    initial.operator.selected_id = None;
    let model = signal(initial);
    view()
        .flex_1()
        .child(crate::console(model))
        .child(text(move || {
            use precept_ui_core::operator::Command;
            let m = model.get();
            match m
                .operator
                .review
                .as_ref()
                .and_then(|r| r.mutation.as_ref())
                .map(|m| &m.command)
            {
                Some(Command::AuthorPreference {
                    scope: Scope::Global,
                    ..
                }) => "Prepared personal rule",
                Some(Command::AuthorPreference {
                    scope: Scope::Project { name },
                    ..
                }) if name == "alpha" => "Prepared project rule",
                Some(Command::RevisePreference { id: 7, .. }) => "Prepared exact revision",
                _ => "",
            }
        }))
}

#[test]
fn review_new_rule_prepares_the_selected_profile_destination() {
    for (destination, expected) in [
        (
            "id:rule-document.destination.personal",
            "Prepared personal rule",
        ),
        (
            "id:rule-document.destination.project",
            "Prepared project rule",
        ),
    ] {
        let mut app = start::<RuleDocumentReview>();
        app.wait_for("id:review.add").unwrap();
        app.press("id:review.add").unwrap();
        app.wait_for("id:rule-document.editable").unwrap();
        assert!(
            app.screen()
                .accessibility_state("id:rule-document.destination.personal")
                .unwrap()
                .selected
        );
        app.press(destination).unwrap();
        app.type_text("id:rule-document.title", "Synthetic rule")
            .unwrap();
        app.press("id:rule-document.tags.add").unwrap();
        app.wait_for("id:rule-document.tags").unwrap();
        app.type_text("id:rule-document.tags", "synthetic,")
            .unwrap();
        app.press_key("escape").unwrap();
        app.wait_for_gone("id:rule-document.tags", Duration::from_secs(5))
            .unwrap();
        app.type_text("id:rule-document.body", "Keep one change per commit.")
            .unwrap();
        app.press("id:rule-document.primary").unwrap();
        app.wait_for(expected).unwrap();
        app.wait_for("Nothing is written until you apply it")
            .unwrap();
    }
}

#[test]
fn review_edit_locks_destination_and_keeps_exact_record() {
    let mut app = start::<QueueConsole>();
    app.wait_for("id:review.edit").unwrap();
    app.press("id:review.edit").unwrap();
    app.wait_for("id:rule-document.destination.locked").unwrap();
    assert_eq!(
        app.screen()
            .count("id:rule-document.destination.repository")
            .unwrap(),
        0
    );
    assert_eq!(
        app.screen().input_text("id:rule-document.key").unwrap(),
        Some("synthetic-key-7")
    );
    app.press("id:rule-document.primary").unwrap();
    app.wait_for(
        "Your edit is saved as a new suggestion and #7 is closed as replaced by it, with the note above. You confirm the new one next.",
    )
    .unwrap();
    app.wait_for("Nothing is written until you apply it")
        .unwrap();
}

/// Closing the app with the rule editor open disposes the dialog before the
/// editor's cleanups run; they must not write signals the dialog owned (that
/// panicked the engine thread on Windows when the window closed).
#[test]
fn closing_the_surface_with_the_rule_editor_open_does_not_panic() {
    use std::sync::{Arc, Mutex};
    let panics = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = panics.clone();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        seen.lock().unwrap().push(info.to_string());
    }));
    {
        let mut app = start::<RuleDocumentReview>();
        for _ in 0..2 {
            app.wait_for("id:review.add").unwrap();
            app.press("id:review.add").unwrap();
            app.wait_for("id:rule-document.editable").unwrap();
            app.press_key("escape").unwrap();
            app.wait_for_gone("id:rule-document.editable", Duration::from_secs(5))
                .unwrap();
        }
        app.press("id:review.add").unwrap();
        app.wait_for("id:rule-document.editable").unwrap();
        drop(app);
    }
    std::thread::sleep(Duration::from_millis(300));
    std::panic::set_hook(previous);
    let panics = panics.lock().unwrap();
    assert!(panics.is_empty(), "{panics:?}");
}

#[component]
fn AgentConfirmedConsole() -> impl IntoElement {
    let mut m = queue_model();
    m.operator.queue = Some(ReviewQueue {
        binding: binding(),
        records: vec![],
        next_after_id: None,
        commit_sequence: 4,
    });
    let mut ac = record(19, "confirmed", 2);
    ac.agent_confirmation = Some(precept_ui_core::operator::AgentConfirmation {
        agent: "claude".into(),
        session: Some("sess-9".into()),
        confirmed_at: "2026-12-06T00:00:00Z".into(),
        switch: precept_ui_core::operator::AgentMaintainSwitch::PersonalPreferences,
    });
    m.operator.agent_confirmed = Some(PreferencePage {
        binding: binding(),
        records: vec![ac.clone()],
        next_after_id: None,
    });
    m.operator.selected_id = Some(ac.id);
    m.operator.inspect = Some(ReviewInspect {
        binding: binding(),
        commit_sequence: 6,
        record: ac,
        decisions: vec![],
        peer_demotions: vec![],
        peer_demotion_total: 0,
        related: vec![],
        related_total: 0,
        evidence: None,
    });
    m.operator.inspect_revision = 2;
    let model = signal(m);
    nsh_core::element::desktop::window()
        .id("main")
        .content(move || panel(model))
        .into_element()
}

#[test]
fn agent_confirmed_rules_disclose_provenance_and_one_action_revoke() {
    let mut app = start::<AgentConfirmedConsole>();
    app.wait_for("Agent-confirmed rules (1)").unwrap();
    app.wait_for("Agent-confirmed").unwrap();
    app.wait_for("Revoke").unwrap();
    app.wait_for("id:review.revoke").unwrap();
    assert!(app.screen().shows("Agent confirmation"));
}

#[test]
fn inbox_prefers_the_only_nonempty_scope_on_entry() {
    let mut m = Model::fixture();
    m.select(0);
    m.operator.global = true;
    m.review_count_personal = Some(0);
    m.review_count_project = Some(2);
    assert!(!inbox_personal(&m));
    m.operator.open = true;
    m.operator.mode = ReviewMode::Inbox;
    assert!(inbox_personal(&m));
    m.operator.open = false;
    m.operator.global = false;
    m.review_count_personal = Some(3);
    assert!(!inbox_personal(&m));
    m.review_count_project = None;
    assert!(!inbox_personal(&m));
    m.review_count_project = Some(0);
    assert!(inbox_personal(&m));
    m.selected_project = None;
    m.review_count_project = Some(1);
    assert!(inbox_personal(&m));
}

#[test]
fn scoped_search_aligns_with_tabs_and_actions_stay_on_the_next_row() {
    for (root, tab) in [
        (Root::of::<SelectedListConsole>(), "global.rules.personal"),
        (Root::of::<EvidenceConsole>(), "rules.project"),
    ] {
        let mut cfg = EngineConfig::new(root);
        cfg.viewport = Size::new(px(960.), px(600.));
        let mut app = nsh_testing::Headless::start(cfg).unwrap();
        app.wait_for("id:review.filter").unwrap();
        assert_eq!(app.screen().count("id:review.filter").unwrap(), 1);
        let rect = |id: &str| {
            app.screen()
                .layout(&format!("id:{id}"))
                .unwrap()
                .unwrap()
                .bounds
        };
        let tabs = rect(tab);
        let search = rect("review.filter");
        let add = rect("review.add");
        let refresh = rect("review.refresh");
        let center = |b: Bounds<Points>| b.origin.y.0 + b.size.height.0 / 2.;
        assert!(
            (center(tabs) - center(search)).abs() <= 2.,
            "{tabs:?} {search:?}"
        );
        assert!(search.origin.x.0 >= tabs.origin.x.0 + tabs.size.width.0);
        assert!(add.origin.y.0 >= search.origin.y.0 + search.size.height.0);
        assert!(add.origin.x.0 > refresh.origin.x.0);
        assert!((center(add) - center(refresh)).abs() <= 2.);
    }
}
