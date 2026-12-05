use super::harness::Cli;
use super::support::{Fixture, logical};
use precept_core::operator::{Origin, Receipt, RecordVersion, Scope};
use precept_ipc::Error;
use precept_write::{Binding, Command, Expected, Request};
use rusqlite::{Connection, params};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn relocate(root: &str, expected: Expected) -> Command {
    Command::RelocateProject {
        name: "alpha".into(),
        root: root.into(),
        expected,
    }
}

/// Contained fixture injection, not 4093 production mutations or native evidence.
/// Build a complete structurally valid revision/receipt chain in one transaction
/// up to commit 4095; the daemon then commits the 4096th, an ordinary suggestion.
fn seed_receipt_ceiling(f: &Fixture, binding: &Binding) -> (Request, Value) {
    let mut db = Connection::open(&f.db).unwrap();
    let tx = db.transaction().unwrap();
    let root: String = tx
        .query_row("SELECT root FROM projects WHERE name='alpha'", [], |r| {
            r.get(0)
        })
        .unwrap();
    for sequence in 2..=4095 {
        let request = Request {
            version: 2,
            binding: binding.clone(),
            operation_id: format!("s3-capacity-{sequence}"),
            command: relocate(&root, Expected::Revision(sequence - 1)),
        };
        let receipt = Receipt {
            generation: binding.generation.clone(),
            operation_id: request.operation_id.clone(),
            commit_sequence: sequence,
            affected: vec![RecordVersion {
                kind: "project".into(),
                project: String::new(),
                record_id: "alpha".into(),
                revision: sequence,
                deleted: false,
            }],
        };
        tx.execute(
            "INSERT INTO acp_receipts VALUES(?1,?2,?3,?4,?5)",
            params![
                request.operation_id,
                binding.generation,
                Sha256::digest(serde_json::to_vec(&request).unwrap()).to_vec(),
                sequence,
                serde_json::to_string(&receipt).unwrap()
            ],
        )
        .unwrap();
    }
    tx.execute_batch(
        "UPDATE projects SET revision=4095 WHERE name='alpha';
         UPDATE acp_profile SET commit_sequence=4095",
    )
    .unwrap();
    tx.commit().unwrap();
    // No validation seam is bypassed when admitting the injected fixture.
    let metadata = precept_store::SqliteStore::open(&f.db)
        .unwrap()
        .metadata()
        .unwrap();
    assert_eq!(metadata.commit_sequence, 4095);
    let request = Request {
        version: 2,
        binding: binding.clone(),
        operation_id: "s3-capacity-4096".into(),
        command: Command::SuggestPreference {
            scope: Scope::Global,
            key: "synthetic-capacity".into(),
            value: "synthetic".into(),
            tags: vec!["synthetic".into()],
            origin: Origin::Agent,
            rule: Default::default(),
            expected: Expected::Absent,
        },
    };
    let receipt = f
        .daemon
        .call(
            &f.daemon.credential("operator.cap"),
            "profile.mutate",
            serde_json::to_value(&request).unwrap(),
        )
        .unwrap();
    assert_eq!(receipt["commit_sequence"], 4096);
    (request, receipt)
}

#[test]
fn s3_contained_4096_fixture_process_capacity_conflict_and_exact_replay() {
    let mut f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    let (request, receipt) = seed_receipt_ceiling(&f, &binding);
    let write = f.daemon.credential("operator.cap");
    let before = logical(&f.db);
    let replay = f
        .daemon
        .call(
            &write,
            "profile.mutate",
            serde_json::to_value(&request).unwrap(),
        )
        .unwrap();
    assert_eq!(replay, receipt);
    let mut changed = request.clone();
    if let Command::SuggestPreference { value, .. } = &mut changed.command {
        *value = "changed".into();
    }
    assert_eq!(
        f.daemon.call(
            &write,
            "profile.mutate",
            serde_json::to_value(changed).unwrap()
        ),
        Err(Error::IdempotencyConflict)
    );
    let denied = Cli::start(
        &f,
        &binding,
        "capacity-refused",
        &[
            "preference-suggest",
            "--scope",
            "global",
            "--key",
            "synthetic",
            "--value",
            "synthetic",
            "--tag",
            "synthetic",
            "--origin",
            "agent",
        ],
    )
    .finish();
    assert!(!denied.0);
    assert_eq!(denied.1["error"], "Capacity");
    assert_eq!(denied.1["operation_id"], "capacity-refused");
    assert_eq!(denied.1["outcome_unknown"], false);
    assert_eq!(logical(&f.db), before);
    // A new run advances the epoch; the earlier run's request is refused.
    f.restart("run-b");
    let next = f.daemon.binding();
    assert_eq!(next.owner_epoch, binding.owner_epoch + 1);
    let before = logical(&f.db);
    assert_eq!(
        f.daemon.call(
            &f.daemon.credential("operator.cap"),
            "profile.mutate",
            serde_json::to_value(request).unwrap(),
        ),
        Err(Error::Unauthorized)
    );
    assert_eq!(logical(&f.db), before);
}
