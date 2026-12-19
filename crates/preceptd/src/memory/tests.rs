use super::*;
use crate::state::StateDir;
use precept_ipc::Error;

fn stamp() -> crate::stamp::Stamp {
    crate::stamp::Stamp {
        release: "0.4.10".into(),
        head: None,
        worktree: None,
    }
}

fn state() -> (precept_test_support::TempDir, StateDir) {
    let temp = precept_test_support::tempdir().unwrap();
    let s = StateDir::open(&temp.path().join("state")).unwrap();
    (temp, s)
}

#[test]
fn same_body_is_unchanged_changed_body_corrects_and_keeps_history() {
    let (_t, s) = state();
    let m = Memory::new();
    let (e, what) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Run tests",
            "cargo test",
            Some("a".into()),
            None,
            &stamp(),
        )
        .unwrap();
    assert_eq!(what, Remembered::Added);
    let (again, what) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "run  TESTS",
            "cargo test",
            Some("b".into()),
            None,
            &stamp(),
        )
        .unwrap();
    assert_eq!(what, Remembered::Unchanged);
    assert_eq!(again.id, e.id);
    assert_eq!(again.confirmations, 0);
    m.edit(&s, "alpha", &e.id, None, None, Some(true), &stamp())
        .unwrap();
    let (fixed, what) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Run tests",
            "cargo nextest run",
            Some("c".into()),
            None,
            &stamp(),
        )
        .unwrap();
    assert_eq!(what, Remembered::Corrected);
    assert_eq!(
        fixed.confirmations, 0,
        "confirmations were for the old text"
    );
    assert!(fixed.pinned, "the pin stays");
    assert_eq!(fixed.history[0].body, "cargo test");
    assert_eq!(fixed.history[0].by.as_deref(), Some("a"));
    // The same title in another kind is another entry.
    let (other, what) = m
        .remember(
            &s,
            "alpha",
            Kind::Caution,
            "Run tests",
            "x",
            None,
            None,
            &stamp(),
        )
        .unwrap();
    assert_eq!(what, Remembered::Added);
    assert_ne!(other.id, e.id);
    let restored = m.restore(&s, "alpha", &e.id, Some(0), &stamp()).unwrap();
    assert_eq!(restored.body, "cargo test");
    assert!(restored.edited_by_operator);
}

#[test]
fn weight_follows_kind_pin_confirmations_and_fades() {
    let now = 1_000 * DAY_MS;
    let entry = |kind, confirmed_days_ago: u64| Entry {
        id: "0".repeat(16),
        kind,
        title: "t".into(),
        body: "b".into(),
        pinned: false,
        confirmations: 0,
        ever_reaffirmed: false,
        revision: 1,
        events: vec![],
        scope: None,
        checked_in: None,
        recalls: 0,
        created_ms: 0,
        updated_ms: 0,
        confirmed_ms: now - confirmed_days_ago * DAY_MS,
        edited_by_operator: false,
        by: None,
        created_by: None,
        session: None,
        history: vec![],
        changes: vec![],
        proposed: None,
        basis: None,
        written_on: None,
        confirmed_on: None,
        resolved_by: None,
        replaced_by: None,
        disputed: None,
    };
    let env = entry(Kind::Environment, 0);
    let lesson = entry(Kind::Lesson, 0);
    assert!(env.weight(now) > lesson.weight(now));
    let mut pinned = entry(Kind::Attempt, 0);
    pinned.pinned = true;
    assert!(pinned.weight(now) > env.weight(now));
    let mut old = entry(Kind::Lesson, 100);
    old.recalls = 1;
    assert!(old.fading(now));
    assert_eq!(old.weight(now), 40.0 - 35.0);
    let fresh_until = entry(Kind::Lesson, 30);
    assert!(!fresh_until.fading(now));
    let unused = entry(Kind::Lesson, 31);
    assert!(unused.fading(now));
    assert_eq!(unused.weight(now), 39.5);
    for used in [
        Entry {
            confirmations: 1,
            ..unused.clone()
        },
        Entry {
            ever_reaffirmed: true,
            ..unused.clone()
        },
        Entry {
            pinned: true,
            ..unused.clone()
        },
        Entry {
            edited_by_operator: true,
            ..unused
        },
    ] {
        assert!(!used.fading(now));
        assert!(used.fading(now + 30 * DAY_MS));
    }
    let mut busy = entry(Kind::Lesson, 0);
    busy.changes = vec![now - DAY_MS, now - 2 * DAY_MS, now - 3 * DAY_MS];
    assert!(busy.unstable(now));
    assert_eq!(
        busy.weight(now),
        lesson.weight(now),
        "never boosted for changing"
    );
}

#[test]
fn replacement_and_dispute_stay_in_history_without_serving() {
    let (_temp, state) = state();
    let memory = Memory::new();
    let add = |title: &str, replaces: Option<&str>| {
        memory
            .remember_linked(
                &state,
                "alpha",
                Kind::Lesson,
                title,
                "A synthetic observation.",
                Some("test agent".into()),
                &Origin::default(),
                &stamp(),
                None,
                replaces,
            )
            .map(|(entry, _)| entry)
    };
    let old = add("Old compiler flag", None).unwrap();
    assert_eq!(
        add("OLD compiler flag", Some(&old.id)),
        Err(Error::MemorySelfReplacement)
    );
    let new = add("Current compiler flag", Some(&old.id)).unwrap();
    assert_ne!(new.id, old.id);
    assert_eq!(
        add("Another compiler flag", Some(&old.id)),
        Err(Error::MemoryReplaced)
    );
    let archived = memory.get(&state, "alpha", &old.id).unwrap();
    assert_eq!(archived.replaced_by.as_deref(), Some(new.id.as_str()));
    assert_eq!(archived.history[0].replaced_by, archived.replaced_by);
    assert_eq!(archived.history[0].by.as_deref(), Some("test agent"));
    assert_eq!(archived.body, old.body);

    let dispute = |reason: &str| {
        memory.dispute(
            &state,
            "alpha",
            Challenge {
                id: new.id.clone(),
                revision: new.revision,
                reason: reason.into(),
                scope: None,
                client: None,
            },
            Some("reviewer".into()),
            &Origin::default(),
        )
    };
    assert_eq!(dispute(&"x".repeat(241)), Err(Error::InvalidRequest));
    assert_eq!(dispute("bad\u{7}"), Err(Error::InvalidRequest));
    assert_eq!(
        dispute("  Checked\n\t against the test. ")
            .unwrap()
            .disputed
            .unwrap()
            .reason,
        "Checked against the test."
    );
    assert_eq!(dispute("Another reason"), Err(Error::MemoryDisputed));
    assert_eq!(
        memory.reaffirm(&state, "alpha", &new.id, "Fresh check", &stamp()),
        Err(Error::MemoryDisputed)
    );
    assert_eq!(
        memory.forget(&state, "alpha", &new.id, true),
        Err(Error::MemoryDisputed)
    );
    assert!(
        memory
            .recall(&state, "alpha", None, None, 20)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        memory.for_context(&state, "alpha")["relevant"],
        serde_json::json!([])
    );
    let restored = memory
        .restore(&state, "alpha", &new.id, None, &stamp())
        .unwrap();
    assert_eq!(restored.body, new.body);
    assert!(restored.disputed.is_none());
}

#[test]
fn relevant_notes_match_ascii_and_cjk_without_counting_recalls() {
    let (_temp, state) = state();
    let memory = Memory::new();
    let add = |title: &str, body: &str| {
        memory
            .remember(
                &state,
                "alpha",
                Kind::Lesson,
                title,
                body,
                None,
                None,
                &stamp(),
            )
            .unwrap()
            .0
    };
    let body_only = add("Build tips", "Use the compiler cache.");
    let title_match = add("Compiler cache", "Reuse the tested configuration.");
    let chinese = add("存储说明", "复用构建缓存。");
    let nonmatch = add("Recompilers", "A different workflow.");
    let ascii_hits = memory.relevant(&state, "alpha", "COMPILER, cache?");
    assert_eq!(
        ascii_hits,
        serde_json::json!([
            {"id":title_match.id,"kind":"lesson","title":title_match.title},
            {"id":body_only.id,"kind":"lesson","title":body_only.title},
        ])
    );
    let cjk_hits = memory.relevant(&state, "alpha", "检查构建缓存。");
    assert_eq!(cjk_hits[0]["id"], chinese.id);
    assert!(!ascii_hits.to_string().contains(&nonmatch.id));
    assert!(
        memory
            .list(&state, "alpha")
            .unwrap()
            .iter()
            .all(|e| e.recalls == 0)
    );
}

#[test]
fn recall_ranks_counts_and_the_context_keeps_environment_first() {
    let (_t, s) = state();
    let m = Memory::new();
    m.remember(
        &s,
        "alpha",
        Kind::Environment,
        "Node",
        "Node 22 via mise",
        None,
        None,
        &stamp(),
    )
    .unwrap();
    m.remember(
        &s,
        "alpha",
        Kind::Attempt,
        "Tried pnpm",
        "pnpm broke the lockfile",
        None,
        None,
        &stamp(),
    )
    .unwrap();
    m.remember(
        &s,
        "alpha",
        Kind::Caution,
        "WSL 路径",
        "在 WSL 中使用 /mnt/c 很慢",
        None,
        None,
        &stamp(),
    )
    .unwrap();
    let hits = m.recall(&s, "alpha", Some("wsl"), None, 5).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(
        m.recall(&s, "alpha", Some("很慢"), None, 5).unwrap().len(),
        1
    );
    // Words in any order; a phrase finds notes using its parts; the
    // better match first.
    let hits = m
        .recall(&s, "alpha", Some("lockfile pnpm"), None, 5)
        .unwrap();
    assert_eq!(hits[0].title, "Tried pnpm");
    assert_eq!(
        m.recall(&s, "alpha", Some("构建很慢吗"), None, 5)
            .unwrap()
            .len(),
        1
    );
    assert!(
        m.recall(&s, "alpha", Some("nothing-here"), None, 5)
            .unwrap()
            .is_empty()
    );
    let mut want = vec!["wsl", "构建很慢", "构建", "建很", "很慢"];
    want.sort();
    assert_eq!(terms("WSL 构建很慢"), want);
    assert_eq!(m.list(&s, "alpha").unwrap()[0].kind, Kind::Environment);
    let ctx = m.for_context(&s, "alpha");
    assert_eq!(ctx["counts"]["environment"], 1);
    assert_eq!(ctx["environment"][0]["title"], "Node");
    assert_eq!(ctx["relevant"][0]["kind"], "caution");
    assert_eq!(
        m.recall(&s, "alpha", None, Some(Kind::Attempt), 5).unwrap()[0].recalls,
        2,
        "the pnpm query above counted one"
    );
}

#[test]
fn get_reads_one_note_and_only_the_latest_confirmation_supplies_a_basis() {
    let (_t, s) = state();
    let m = Memory::new();
    let (e, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Run tests",
            "cargo test",
            None,
            None,
            &stamp(),
        )
        .unwrap();
    assert_eq!(m.get(&s, "alpha", &e.id).unwrap().body, "cargo test");
    assert_eq!(m.get(&s, "alpha", "zz").unwrap_err(), Error::InvalidRequest);
    assert_eq!(
        m.get(&s, "alpha", &"0".repeat(16)).unwrap_err(),
        Error::NotFound
    );
    let affirmed = m
        .reaffirm(&s, "alpha", &e.id, "ran it on this machine", &stamp())
        .unwrap();
    assert_eq!(affirmed.confirmations, 1);
    assert_eq!(affirmed.basis.as_deref(), Some("ran it on this machine"));
    let again = m
        .reaffirm(&s, "alpha", &e.id, "Fresh check", &stamp())
        .unwrap();
    assert_eq!(again.confirmations, 2);
    assert_eq!(again.basis.as_deref(), Some("Fresh check"));
    assert_eq!(
        m.reaffirm(&s, "alpha", &e.id, "bad\u{7}", &stamp())
            .unwrap_err(),
        Error::InvalidRequest
    );
    let (fixed, what) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Run tests",
            "cargo nextest run",
            None,
            None,
            &stamp(),
        )
        .unwrap();
    assert_eq!(what, Remembered::Corrected);
    assert!(fixed.basis.is_none(), "the basis was for the old text");
}

#[test]
fn reads_carry_a_verify_notice_after_a_week_without_confirmation() {
    let now = 1_000 * DAY_MS;
    let mut e = Entry {
        id: "0".repeat(16),
        kind: Kind::Lesson,
        title: "t".into(),
        body: "b".into(),
        pinned: false,
        confirmations: 0,
        ever_reaffirmed: false,
        revision: 1,
        events: vec![],
        scope: None,
        checked_in: None,
        recalls: 0,
        created_ms: 0,
        updated_ms: 0,
        confirmed_ms: now - 8 * DAY_MS,
        edited_by_operator: false,
        by: None,
        created_by: None,
        session: None,
        history: vec![],
        changes: vec![],
        proposed: None,
        basis: None,
        written_on: None,
        confirmed_on: None,
        resolved_by: None,
        replaced_by: None,
        disputed: None,
    };
    let v = e.view(now);
    assert_eq!(v["unverified_days"], 8);
    assert!(
        v["notice"]
            .as_str()
            .unwrap()
            .contains("Not verified for 8 days")
    );
    e.confirmed_ms = now;
    let v = e.view(now);
    assert_eq!(v["unverified_days"], 0);
    assert!(v.get("notice").is_none());
}

#[test]
fn malformed_input_and_unknown_ids_are_refused() {
    let (_t, s) = state();
    let m = Memory::new();
    assert_eq!(
        m.remember(&s, "a", Kind::Lesson, " ", "b", None, None, &stamp())
            .unwrap_err(),
        Error::InvalidRequest
    );
    assert_eq!(
        m.remember(&s, "a", Kind::Lesson, "t", "bad\u{7}", None, None, &stamp())
            .unwrap_err(),
        Error::InvalidRequest
    );
    assert_eq!(
        m.forget(&s, "a", "zz", true).unwrap_err(),
        Error::InvalidRequest
    );
    assert_eq!(
        m.forget(&s, "a", &"0".repeat(16), true).unwrap_err(),
        Error::NotFound
    );
    let (e, _) = m
        .remember(&s, "a", Kind::Lesson, "x", "1", None, None, &stamp())
        .unwrap();
    m.remember(&s, "a", Kind::Lesson, "y", "2", None, None, &stamp())
        .unwrap();
    assert_eq!(
        m.edit(&s, "a", &e.id, Some("Y"), None, None, &stamp())
            .unwrap_err(),
        Error::Conflict
    );
    assert_eq!(m.clear(&s, "a").unwrap(), 2);
    assert_eq!(
        m.forget_batch(&s, "a", &[]).unwrap_err(),
        Error::InvalidRequest
    );
    assert_eq!(
        m.forget_batch(&s, "a", &["zz".into()]).unwrap_err(),
        Error::InvalidRequest
    );
}

#[test]
fn forget_batch_removes_selected_unlinks_attempts_and_keeps_others() {
    let (_t, s) = state();
    let m = Memory::new();
    let (attempt, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Attempt,
            "Try cached build",
            "failed on missing crate",
            None,
            None,
            &stamp(),
        )
        .unwrap();
    let (lesson, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Clear cargo target",
            "resolved build cache error",
            None,
            Some(attempt.id.clone()),
            &stamp(),
        )
        .unwrap();
    let (kept, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Environment,
            "Pinned toolchain",
            "Rust 1.92",
            None,
            None,
            &stamp(),
        )
        .unwrap();
    m.edit(&s, "alpha", &kept.id, None, None, Some(true), &stamp())
        .unwrap();
    let removed = m
        .forget_batch(&s, "alpha", &[lesson.id.clone(), attempt.id.clone()])
        .unwrap();
    assert_eq!(removed, 2);
    let remaining = m.list(&s, "alpha").unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, kept.id);
    assert!(remaining[0].pinned);
}

#[test]
fn a_note_records_the_release_and_commit_it_was_written_and_confirmed_on() {
    let (_t, s) = state();
    let m = Memory::new();
    let at = |release: &str, head: Option<&str>| crate::stamp::Stamp {
        release: release.into(),
        head: head.map(str::to_owned),
        worktree: None,
    };
    let first = at("0.4.10", Some("0123456789abcdef0123456789abcdef01234567"));
    let (e, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Gates",
            "Run fmt first",
            None,
            None,
            &first,
        )
        .unwrap();
    assert_eq!(
        (e.written_on.as_ref(), e.confirmed_on.as_ref()),
        (Some(&first), None)
    );
    // A reaffirmation on a later commit moves only the confirmation.
    let later = at("0.4.11", Some("89abcdef0123456789abcdef0123456789abcdef"));
    let e = m
        .reaffirm(&s, "alpha", &e.id, "Fresh check", &later)
        .unwrap();
    assert_eq!(e.written_on, Some(first.clone()));
    assert_eq!(e.confirmed_on, Some(later.clone()));
    // A correction is written now; the earlier body keeps its own stamp.
    let e = m
        .edit(
            &s,
            "alpha",
            &e.id,
            None,
            Some("Run fmt and clippy first"),
            None,
            &later,
        )
        .unwrap();
    assert_eq!(e.written_on, Some(later));
    assert_eq!(e.history[0].written_on, Some(first));
    // Title or pin edits are no new text: no new stamp.
    let pinned = m
        .edit(
            &s,
            "alpha",
            &e.id,
            None,
            None,
            Some(true),
            &at("0.5.0", None),
        )
        .unwrap();
    assert_eq!(pinned.written_on, e.written_on);
}

#[test]
fn a_lesson_resolves_an_attempt_which_leaves_the_brief_until_the_lesson_goes() {
    let (_t, s) = state();
    let m = Memory::new();
    let note = |kind, title: &str, resolves: Option<&str>| {
        m.remember_linked(
            &s,
            "alpha",
            kind,
            title,
            "body",
            None,
            &Origin::default(),
            &stamp(),
            resolves,
            None,
        )
    };
    let (attempt, _) = note(Kind::Attempt, "Tried the fork cargo", None).unwrap();
    let (caution, _) = note(Kind::Caution, "Check PATH first", None).unwrap();
    let brief = |m: &Memory| m.for_context(&s, "alpha")["relevant"].to_string();
    assert!(brief(&m).contains(&attempt.id));
    // Only a lesson resolves, and only an attempt.
    assert_eq!(
        note(Kind::Caution, "Not a lesson", Some(&attempt.id)).err(),
        Some(Error::InvalidRequest)
    );
    assert_eq!(
        note(Kind::Lesson, "Wrong target", Some(&caution.id)).err(),
        Some(Error::InvalidRequest)
    );
    assert_eq!(
        note(Kind::Lesson, "Missing target", Some("0123456789abcdef")).err(),
        Some(Error::NotFound)
    );
    let (lesson, _) = note(Kind::Lesson, "Use the stock cargo", Some(&attempt.id)).unwrap();
    let resolved = m.get(&s, "alpha", &attempt.id).unwrap();
    assert_eq!(resolved.resolved_by.as_deref(), Some(lesson.id.as_str()));
    assert!(!brief(&m).contains(&attempt.id), "the lesson carries it");
    assert!(brief(&m).contains(&lesson.id));
    // Recall still finds it, marked.
    let found = m.recall(&s, "alpha", Some("fork"), None, 5).unwrap();
    assert_eq!(found[0].resolved_by.as_deref(), Some(lesson.id.as_str()));
    // Without its lesson the attempt is open again.
    m.forget(&s, "alpha", &lesson.id, true).unwrap();
    assert_eq!(m.get(&s, "alpha", &attempt.id).unwrap().resolved_by, None);
    assert!(brief(&m).contains(&attempt.id));
}

#[test]
fn agent_forget_is_recoverable_for_14_days_while_operator_delete_is_immediate() {
    let (_t, s) = state();
    let m = Memory::new();
    let (a, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Caution,
            "Agent note",
            "Recoverable body",
            Some("claude".into()),
            None,
            &stamp(),
        )
        .unwrap();
    let (b, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Operator deleted",
            "Immediate body",
            Some("claude".into()),
            None,
            &stamp(),
        )
        .unwrap();
    // Agent forget moves note to recently forgotten; invisible to agents.
    m.forget_by(&s, "alpha", &a.id, true, Some("codex".into()))
        .unwrap();
    assert_eq!(m.get(&s, "alpha", &a.id), Err(Error::NotFound));
    assert!(
        m.recall(&s, "alpha", None, None, 10)
            .unwrap()
            .iter()
            .all(|e| e.id != a.id)
    );
    assert!(!m.for_context(&s, "alpha").to_string().contains(&a.id));
    let forgotten = m.list_forgotten(&s, "alpha").unwrap();
    assert_eq!(forgotten.len(), 1);
    assert_eq!(forgotten[0].entry.id, a.id);
    assert_eq!(forgotten[0].forgotten_by.as_deref(), Some("codex"));

    // Operator delete is immediate (never lands in forgotten).
    m.forget_by(&s, "alpha", &b.id, false, None).unwrap();
    assert_eq!(m.list_forgotten(&s, "alpha").unwrap().len(), 1);

    // Operator can restore a recently forgotten note (conflict if same kind+title exists).
    let (dup, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Caution,
            "agent  NOTE",
            "Replacement",
            None,
            None,
            &stamp(),
        )
        .unwrap();
    assert_eq!(
        m.restore_forgotten(&s, "alpha", &a.id),
        Err(Error::Conflict)
    );
    m.forget_by(&s, "alpha", &dup.id, false, None).unwrap();
    let restored = m.restore_forgotten(&s, "alpha", &a.id).unwrap();
    assert_eq!(restored.id, a.id);
    assert_eq!(restored.body, "Recoverable body");
    assert!(m.list_forgotten(&s, "alpha").unwrap().is_empty());

    // Operator permanent delete from recently forgotten.
    m.forget_by(&s, "alpha", &a.id, true, Some("claude".into()))
        .unwrap();
    m.delete_forgotten(&s, "alpha", &a.id).unwrap();
    assert!(m.list_forgotten(&s, "alpha").unwrap().is_empty());
    assert_eq!(m.delete_forgotten(&s, "alpha", &a.id), Err(Error::NotFound));

    // Notes forgotten > 14 days ago expire automatically on load.
    let (old_note, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Expired note",
            "Gone after 14d",
            None,
            None,
            &stamp(),
        )
        .unwrap();
    m.forget_by(&s, "alpha", &old_note.id, true, None).unwrap();
    let raw = s.read("memory-alpha.json").unwrap().unwrap();
    let mut doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
    let expired_ts = now_ms().saturating_sub(FORGOTTEN_RETENTION_MS + DAY_MS);
    doc["forgotten"][0]["forgotten_ms"] = serde_json::json!(expired_ts);
    s.write("memory-alpha.json", doc.to_string().as_bytes())
        .unwrap();
    assert!(m.list_forgotten(&s, "alpha").unwrap().is_empty());
    assert_eq!(
        m.restore_forgotten(&s, "alpha", &old_note.id),
        Err(Error::NotFound)
    );
    let pruned: serde_json::Value =
        serde_json::from_str(&s.read("memory-alpha.json").unwrap().unwrap()).unwrap();
    assert!(pruned.get("forgotten").is_none());
}

#[test]
fn upkeep_orders_six_categories() {
    let now = 200 * DAY_MS;
    let make = |id: &str, kind: Kind, title: &str| Entry {
        id: id.into(),
        kind,
        title: title.into(),
        body: "body".into(),
        pinned: false,
        confirmations: 0,
        ever_reaffirmed: false,
        revision: 1,
        events: vec![],
        scope: None,
        checked_in: None,
        recalls: 0,
        created_ms: now - 2 * DAY_MS,
        updated_ms: now - 2 * DAY_MS,
        confirmed_ms: now - 2 * DAY_MS,
        edited_by_operator: false,
        by: Some("claude".into()),
        created_by: None,
        session: None,
        history: vec![],
        changes: vec![],
        proposed: None,
        basis: None,
        written_on: None,
        confirmed_on: None,
        resolved_by: None,
        replaced_by: None,
        disputed: None,
    };
    let mut e_session = make("0000000000000001", Kind::Lesson, "Session note");
    e_session.session = Some("sess-1".into());
    let e_dup_a = make(
        "0000000000000002",
        Kind::Caution,
        "Cargo offline build flags",
    );
    let e_dup_b = make(
        "0000000000000003",
        Kind::Caution,
        "Cargo offline build flag",
    );
    let mut e_unused = make("0000000000000004", Kind::Lesson, "Old unused note");
    e_unused.confirmed_ms = now - 20 * DAY_MS;
    e_unused.updated_ms = now - 20 * DAY_MS;
    let mut e_fading = make("0000000000000005", Kind::Lesson, "Fading note");
    e_fading.recalls = 3;
    e_fading.confirmed_ms = now - 70 * DAY_MS;
    e_fading.updated_ms = now - 70 * DAY_MS;
    let mut e_attempt = make("0000000000000006", Kind::Attempt, "Unresolved try");
    e_attempt.by = Some("codex".into());
    let mut e_disputed = make("0000000000000007", Kind::Caution, "Contested note");
    e_disputed.disputed = Some(model::Dispute {
        by: Some("codex".into()),
        at_ms: now - DAY_MS,
        reason: "Code changed".into(),
    });
    let mut e_healthy = make("0000000000000008", Kind::Environment, "Healthy rustc");
    e_healthy.recalls = 1;
    let all = vec![
        e_disputed, e_attempt, e_fading, e_unused, e_dup_b, e_dup_a, e_session, e_healthy,
    ];
    let list = store::build_upkeep(&all, now, Some("sess-1"), None, None, None, 50);
    let categories: Vec<&str> = list
        .iter()
        .map(|v| v["category"].as_str().unwrap())
        .collect();
    assert_eq!(
        categories,
        vec![
            "this_session",
            "duplicate",
            "duplicate",
            "unused",
            "fading",
            "unresolved_attempt",
            "disputed",
        ]
    );
    assert!(list.iter().all(|v| v["id"] != "0000000000000008"));
    assert!(
        list.iter()
            .all(|v| !v["reason"].as_str().unwrap().is_empty())
    );
    let codex = store::build_upkeep(&all, now, None, None, Some(Some("codex")), None, 50);
    assert_eq!(codex.len(), 1);
    assert_eq!(codex[0]["id"], "0000000000000006");
}

#[test]
fn recall_filters_by_original_or_current_author_and_since_ms() {
    let (_t, s) = state();
    let m = Memory::new();
    let (n1, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Claude note",
            "text",
            Some("claude".into()),
            None,
            &stamp(),
        )
        .unwrap();
    let (n2, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Codex note",
            "text",
            Some("codex".into()),
            None,
            &stamp(),
        )
        .unwrap();
    m.remember(
        &s,
        "alpha",
        Kind::Lesson,
        "Claude note",
        "updated text",
        Some("codex".into()),
        None,
        &stamp(),
    )
    .unwrap();
    let only_claude = m
        .recall_filtered(
            &s,
            "alpha",
            None,
            None,
            Some(Some("claude")),
            None,
            Some(10),
            false,
            &Origin::default(),
        )
        .unwrap();
    assert_eq!(only_claude.len(), 1);
    assert_eq!(only_claude[0].id, n1.id);
    assert_eq!(
        m.recall_filtered(
            &s,
            "alpha",
            None,
            None,
            Some(Some("codex")),
            None,
            Some(10),
            false,
            &Origin::default()
        )
        .unwrap()
        .len(),
        2
    );
    let future = m
        .recall_filtered(
            &s,
            "alpha",
            None,
            None,
            None,
            Some(n2.updated_ms.saturating_add(60_000)),
            Some(10),
            false,
            &Origin::default(),
        )
        .unwrap();
    assert!(future.is_empty());
}

#[test]
fn reuse_counts_current_notes_by_creation_without_recording_reads() {
    let (_t, s) = state();
    let m = Memory::new();
    let (e, _) = m
        .remember(
            &s,
            "alpha",
            Kind::Lesson,
            "Run tests",
            "cargo test",
            None,
            None,
            &stamp(),
        )
        .unwrap();
    m.get(&s, "alpha", &e.id).unwrap();
    let stats = || m.reuse_stats(&s, "alpha", e.created_ms).unwrap();
    assert_eq!(
        {
            let mut result = stats();
            assert_eq!(result["retained"]["written"], 1);
            result.as_object_mut().unwrap().remove("retained");
            result
        },
        serde_json::json!({"notes":1,"lessons":1,"recalled":0,"reaffirmed":0,"neither":1})
    );
    assert_eq!(
        m.reuse_stats(&s, "alpha", e.created_ms + 1).unwrap()["notes"],
        0
    );
    assert_eq!(m.reuse_stats(&s, "beta", 0).unwrap()["notes"], 0);
    m.recall(&s, "alpha", None, None, 1).unwrap();
    assert_eq!(stats()["recalled"], 1);
    assert_eq!(stats()["neither"], 0);
    m.reaffirm(&s, "alpha", &e.id, "Fresh check", &stamp())
        .unwrap();
    assert_eq!(stats()["reaffirmed"], 1);
    assert_eq!(m.get(&s, "alpha", &e.id).unwrap().recalls, 1);
    m.dispute(
        &s,
        "alpha",
        Challenge {
            id: e.id.clone(),
            revision: e.revision,
            reason: "Needs review".into(),
            scope: None,
            client: None,
        },
        None,
        &Origin::default(),
    )
    .unwrap();
    assert_eq!(stats()["notes"], 0);
}

#[test]
fn legacy_creation_is_not_a_confirmation_and_traces_yield_to_note_capacity() {
    let (_temp, state) = state();
    let memory = Memory::new();
    let origin = Origin {
        session: Some("a".repeat(16)),
        task_id: Some("b".repeat(8)),
    };
    let file = "memory-alpha.json";
    let notes: Vec<_> = (0..MAX_ENTRIES)
        .map(|i| {
            serde_json::json!({
                "id":format!("{i:016x}"),"kind":"lesson","title":format!("Fixture {i}"),
                "body":"x".repeat(MAX_BODY),"created_ms":1,"updated_ms":1,"confirmed_ms":1,
                "confirmed_on":stamp(),"written_on":stamp()
            })
        })
        .collect();
    let old = serde_json::json!({"format":1,"entries":notes});
    state
        .write_bounded(file, &serde_json::to_vec(&old).unwrap(), 768 * 1024)
        .unwrap();
    let mut doc: serde_json::Value =
        serde_json::from_str(&state.read_bounded(file, 768 * 1024).unwrap().unwrap()).unwrap();
    let first = memory.list(&state, "alpha").unwrap().remove(0);
    assert_eq!(first.revision, 1);
    assert!(first.events.is_empty());
    assert!(first.view(now_ms())["confirmed_on"].is_null());
    for note in doc["entries"].as_array_mut().unwrap() {
        let mut e: Entry = serde_json::from_value(note.clone()).unwrap();
        for i in 0..6 {
            e.record(super::evidence::Action::Index, &origin, i);
        }
        *note = serde_json::to_value(&e).unwrap();
    }
    let size = serde_json::to_vec(&doc).unwrap().len();
    assert!(size > 768 * 1024);
    // Approach the limit with some free space, then force compaction on a search.
    let mut bytes = size;
    for e in doc["entries"].as_array_mut().unwrap() {
        if bytes <= 768 * 1024 {
            break;
        }
        let before = serde_json::to_vec(e).unwrap().len();
        e.as_object_mut().unwrap().remove("events");
        bytes -= before - serde_json::to_vec(e).unwrap().len();
    }
    state
        .write_bounded(file, &serde_json::to_vec(&doc).unwrap(), 768 * 1024)
        .unwrap();
    let started = std::time::Instant::now();
    let hits = memory
        .recall_filtered(
            &state,
            "alpha",
            None,
            None,
            None,
            None,
            Some(20),
            true,
            &origin,
        )
        .unwrap();
    let elapsed = started.elapsed();
    assert_eq!(hits.len(), 20);
    let after = memory.list(&state, "alpha").unwrap();
    assert_eq!(after.len(), MAX_ENTRIES);
    assert!(
        after
            .iter()
            .all(|e| e.events.len() <= 2 && e.body.len() == MAX_BODY)
    );
    let retained = state.read_bounded(file, 768 * 1024).unwrap().unwrap().len();
    eprintln!(
        "Synthetic capacity replay: {bytes} bytes before, {retained} after, {elapsed:?} search"
    );
}
