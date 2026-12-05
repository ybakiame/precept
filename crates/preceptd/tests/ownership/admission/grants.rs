use super::super::support::{Fixture, logical};
use serde_json::{Value, json};
use std::fs;

/// The daemon restarted on a Profile it can no longer own starts unselected:
/// no writer, no epoch advance, no change to the file.
fn refused_at_start(f: &mut Fixture, id: &str, before: &[u8]) {
    f.restart(id);
    let info = f.daemon.control("profile.info", json!({})).unwrap();
    assert_eq!(info["selected"], false);
    assert_ne!(info["startup_failure"], Value::Null);
    assert_eq!(logical(&f.db), before);
}

#[test]
fn epoch_overflow_at_selection_never_activates_a_writer() {
    let mut f = Fixture::created();
    assert_eq!(f.daemon.binding().owner_epoch, 1);
    f.daemon.kill();
    let db = rusqlite::Connection::open(&f.db).unwrap();
    db.execute("UPDATE acp_profile SET owner_epoch=?1", [i64::MAX])
        .unwrap();
    drop(db);
    let before = logical(&f.db);
    refused_at_start(&mut f, "run-b", &before);
    assert_eq!(
        precept_store::SqliteStore::open(&f.db)
            .unwrap()
            .metadata()
            .unwrap()
            .commit_sequence,
        0
    );
}

#[test]
fn unsafe_existing_lease_files_fail_before_epoch_admission() {
    let mut f = Fixture::created();
    f.daemon.binding();
    f.daemon.kill();
    let lock = fs::read_dir(f.db.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| {
            p.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(".acp-writer-")
        })
        .unwrap();
    let before = logical(&f.db);
    let linked = lock.with_extension("linked");
    fs::hard_link(&lock, &linked).unwrap();
    refused_at_start(&mut f, "run-b", &before);
    f.daemon.kill();
    fs::remove_file(linked).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o644)).unwrap();
        refused_at_start(&mut f, "run-c", &before);
        f.daemon.kill();
        fs::set_permissions(&lock, fs::Permissions::from_mode(0o600)).unwrap();
        let saved = lock.with_extension("saved");
        fs::rename(&lock, &saved).unwrap();
        symlink(&saved, &lock).unwrap();
        refused_at_start(&mut f, "run-d", &before);
        f.daemon.kill();
        fs::remove_file(&lock).unwrap();
        fs::rename(saved, &lock).unwrap();
    }
    #[cfg(windows)]
    {
        fs::remove_file(&lock).unwrap();
        fs::write(&lock, b"").unwrap();
        refused_at_start(&mut f, "run-c", &before);
    }
}
