use super::super::denied;
use super::super::support::Fixture;
use precept_ipc::Error;
use serde_json::json;

#[test]
fn the_daemon_creates_and_selects_its_profile_at_start_and_never_switches() {
    let f = Fixture::created();
    // The Profile was absent, so the daemon created it, and serves it.
    assert!(f.db.exists());
    assert_eq!(
        f.daemon.control("daemon.health", json!({})).unwrap()["profile_selected"],
        true
    );
    let info = f.daemon.control("profile.info", json!({})).unwrap();
    assert_eq!(info["selected"], true);
    assert_eq!(
        info["path"].as_str().unwrap(),
        f.db.canonicalize().unwrap().to_str().unwrap()
    );
    // Selecting takes the write owner for this run: the first epoch.
    assert_eq!(info["binding"]["owner_epoch"], 1);
    assert!(info.get("failure").is_none());
    // No method creates, selects or forgets a Profile.
    for method in ["profile.create", "profile.select", "profile.startup.forget"] {
        denied(&f, method, json!({"path":f.db}), Error::Unsupported);
    }
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon
            .call(&agent, "profile.create", json!({"path":f.db})),
        Err(Error::Unauthorized)
    );
}
