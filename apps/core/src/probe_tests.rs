use super::*;
use connection::{DISCOVERY_VERSION, DaemonStatus, Discovery, RELEASE, Target};
fn report() -> Discovery {
    Discovery {
        version: DISCOVERY_VERSION,
        user: "operator".into(),
        helper: "/usr/bin/precept-bridge".into(),
        runtime: "/home/operator/.local/state/precept/runtime".into(),
        endpoint: "/home/operator/.local/state/precept/runtime/control.sock".into(),
        systemd: true,
        unit_installed: true,
        release: RELEASE.into(),
        daemon: DaemonStatus::Ready {
            profile_selected: false,
        },
        executable: false,
    }
}
#[test]
fn stale_or_superseded_checks_never_overwrite_the_draft() {
    let mut m = Model::loading();
    m.select_target(Target::Wsl, Some("archlinux"));
    let first = m.begin_probe(false);
    // Another distribution is chosen before the first result arrives.
    m.select_target(Target::Wsl, Some("Ubuntu-24.04"));
    let second = m.begin_probe(false);
    m.finish_probe(first, Ok(report()));
    assert_eq!(m.probe, Probe::Checking);
    assert!(m.connection_draft.wsl_runtime.is_empty());
    m.finish_probe(second, Ok(report()));
    assert!(matches!(m.probe, Probe::Found(_)));
    assert_eq!(m.connection_draft.distribution, "Ubuntu-24.04");
    assert!(m.connection_draft.validate());
    // Choosing another distribution during a check wins over its late result.
    let third = m.begin_probe(false);
    m.select_target(Target::Wsl, Some("archlinux"));
    m.finish_probe(third, Ok(report()));
    assert_eq!(m.connection_draft.distribution, "archlinux");
    assert_eq!(m.probe, Probe::Idle);
    // An invalid report fails closed and changes nothing.
    let fourth = m.begin_probe(false);
    m.finish_probe(
        fourth,
        Ok(Discovery {
            user: "-x".into(),
            ..report()
        }),
    );
    assert_eq!(
        m.probe,
        Probe::Failed(connection::discovery_status::INVALID_REPORT)
    );
    assert_eq!(m.connection_draft.wsl_runtime, report().runtime);
    // Applying never happens implicitly.
    assert_eq!(m.connection.target, Target::Synthetic);
}

#[test]
fn wsl_probes_record_per_distribution_notes_and_duration() {
    let mut m = Model::loading();
    m.select_target(Target::Wsl, Some("archlinux"));
    let epoch = m.begin_probe(false);
    m.finish_probe(epoch, Ok(report()));
    m.record_probe_duration(epoch, 84);
    assert_eq!(
        m.distribution_notes.get("archlinux"),
        Some(&DistributionNote::Daemon(RELEASE.into()))
    );
    assert_eq!(m.probe_duration_ms, Some(84));

    m.select_target(Target::Wsl, Some("precept-accept"));
    assert_eq!(m.probe_duration_ms, None);
    let epoch2 = m.begin_probe(false);
    m.finish_probe(epoch2, Err(connection::wsl_status::HELPER_MISSING));
    assert_eq!(
        m.distribution_notes.get("precept-accept"),
        Some(&DistributionNote::NoDaemon)
    );
    // Earlier distribution note stays intact for display when switching back.
    assert_eq!(
        m.distribution_notes.get("archlinux"),
        Some(&DistributionNote::Daemon(RELEASE.into()))
    );
}

#[test]
fn a_start_for_the_connection_in_use_reads_again_but_a_draft_never_applies() {
    let mut m = Model::loading();
    m.select_target(Target::Wsl, Some("archlinux"));
    let epoch = m.begin_probe(true);
    m.finish_probe(epoch, Ok(report()));
    // The draft is not the connection in use: nothing is applied implicitly.
    assert!(!m.started_connection_in_use());
    m.connection = m.connection_draft.clone();
    m.live = true;
    assert!(m.started_connection_in_use());
    // A stopped daemon, or a check that did not find one, reads nothing.
    let epoch = m.begin_probe(true);
    m.finish_probe(
        epoch,
        Ok(Discovery {
            daemon: DaemonStatus::NotRunning,
            ..report()
        }),
    );
    assert!(!m.started_connection_in_use());
}

#[test]
fn a_local_start_connects_the_local_connection_in_use_whatever_its_coordinates() {
    let mut m = Model::loading();
    // Launch on this computer before the daemon reported its coordinates.
    m.connection.target = Target::Local;
    m.live = true;
    m.select_target(Target::Local, None);
    let epoch = m.begin_probe(true);
    let local = Discovery {
        helper: String::new(),
        ..report()
    };
    m.finish_probe(epoch, Ok(local.clone()));
    if cfg!(unix) {
        assert!(m.connection_draft.validate());
        assert!(m.started_connection_in_use());
    }
    // A local check while WSL is in use never connects by itself.
    m.connection.target = Target::Wsl;
    assert!(!m.started_connection_in_use());
}
