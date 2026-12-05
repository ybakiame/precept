use super::*;

#[test]
fn independent_daemons_lease_contention_process_kill_and_restart() {
    let mut f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let old = f.daemon.credential("operator.cap");
    #[cfg(unix)]
    let alias = std::path::PathBuf::from(format!(
        "{}/./profile.sqlite3",
        f.db.parent().unwrap().to_str().unwrap()
    ));
    #[cfg(windows)]
    let alias = f.db.canonicalize().unwrap();
    assert_ne!(alias.as_os_str(), f.db.as_os_str());
    // A second daemon cannot own the same Profile: it starts unselected.
    let before = logical(&f.db);
    let start = Instant::now();
    let mut other = Daemon::launch(f.temp.path(), "run-b", Some(&alias));
    other.ready();
    let info = other.control("profile.info", json!({})).unwrap();
    assert_eq!(info["selected"], false);
    assert_eq!(info["startup_failure"], "startup_refused");
    assert!(start.elapsed() < Duration::from_secs(8));
    assert_eq!(logical(&f.db), before);
    f.daemon.kill();
    other
        .control("profile.select", json!({"path":alias}))
        .unwrap();
    let next = other.binding();
    assert_eq!(next.owner_epoch, b.owner_epoch + 1);
    assert!(matches!(other.client(&old), Err(Error::Unauthorized)));
    f.daemon = Daemon::launch(f.temp.path(), "run-a", Some(&f.db));
    f.daemon.ready();
    let info = f.daemon.control("profile.info", json!({})).unwrap();
    assert_eq!(info["selected"], false);
    other.kill();
    f.daemon
        .control("profile.select", json!({"path":f.db}))
        .unwrap();
    let third = f.daemon.binding();
    assert_eq!(third.owner_epoch, next.owner_epoch + 1);
    assert!(matches!(f.daemon.client(&old), Err(Error::Unauthorized)));
}
#[test]
fn sqlite_contention_does_not_advance_epoch_or_mutate_data() {
    let mut f = Fixture::created();
    assert_eq!(f.daemon.binding().owner_epoch, 1);
    f.daemon.kill();
    let before = logical(&f.db);
    let db = rusqlite::Connection::open(&f.db).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    f.restart("run-b");
    let info = f.daemon.control("profile.info", json!({})).unwrap();
    assert_eq!(info["selected"], false);
    assert_eq!(logical(&f.db), before);
    db.execute_batch("ROLLBACK").unwrap();
    f.daemon
        .control("profile.select", json!({"path":f.db}))
        .unwrap();
    let b = f.daemon.binding();
    let before = logical(&f.db);
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(f.daemon.mutate(&b, "busy", suggest()), Err(Error::Busy));
    assert_eq!(logical(&f.db), before);
    db.execute_batch("ROLLBACK").unwrap();
    f.daemon.mutate(&b, "busy", suggest()).unwrap();
}
