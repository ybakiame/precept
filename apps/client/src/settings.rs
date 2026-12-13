//! The connection kept between launches, in a private per-user directory:
//! `%LOCALAPPDATA%/precept/config/connection.json` on Windows (outside the
//! portable product directory), `$XDG_CONFIG_HOME/precept/connection.json` elsewhere.
//!
//! Only the target and its non-secret coordinates are stored (`Saved`); never a
//! credential, Profile path or preference value. `settings.toml` beside it
//! keeps the operator's settings (appearance, language, shortcuts). The directory and file must be
//! private (precept-ipc's owner-only checks); anything else refuses rather than
//! loosening permissions or following a link.
use precept_ipc::transport::{new_private, open_private, private_dir};
use precept_ui_core::connection::{Connection, Saved};
use precept_ui_core::settings::Settings;
use std::io::{Read, Write};
use std::path::PathBuf;

pub const FILE: &str = "connection.json";
pub const SETTINGS_FILE: &str = "settings.toml";
pub const NOT_PRIVATE: &str = "Settings directory is not private";
pub const UNAVAILABLE: &str = "Settings directory unavailable";

/// The private directory holding the saved connection.
pub fn directory() -> Option<PathBuf> {
    crate::paths::config_dir()
}

/// The saved connection, if one exists, is private, parses and is still valid.
/// Absence and any refusal both yield `None`: the app then starts unconnected.
pub fn load() -> Option<Connection> {
    load_from(&directory()?)
}
pub fn load_from(dir: &std::path::Path) -> Option<Connection> {
    serde_json::from_str::<Saved>(&read(dir, FILE)?)
        .ok()?
        .connection()
}
/// A private file's text (at most 16 KiB), if the directory and file are private.
fn read(dir: &std::path::Path, name: &str) -> Option<String> {
    private_dir(dir, false).ok()?;
    let mut file = open_private(&dir.join(name), false).ok()?;
    let mut text = String::new();
    Read::by_ref(&mut file)
        .take(16 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// The saved settings, if the file exists, is private and parses; else `None`
/// (the app then starts from its defaults and launch arguments).
pub fn load_settings() -> Option<Settings> {
    load_settings_from(&directory()?)
}
pub fn load_settings_from(dir: &std::path::Path) -> Option<Settings> {
    toml::from_str::<Settings>(&read(dir, SETTINGS_FILE)?).ok()
}
/// Saves the settings privately (a new private file renamed over the old one).
pub fn save_settings(settings: &Settings) -> Result<(), &'static str> {
    save_settings_to(&directory().ok_or(UNAVAILABLE)?, settings)
}
pub fn save_settings_to(dir: &std::path::Path, settings: &Settings) -> Result<(), &'static str> {
    let body = toml::to_string(settings).map_err(|_| UNAVAILABLE)?;
    write(dir, SETTINGS_FILE, body.as_bytes())
}

/// Saves `connection` (creating the private directory if absent). Written to a
/// new private file, then renamed over the old one.
pub fn save(connection: &Connection) -> Result<(), &'static str> {
    save_to(&directory().ok_or(UNAVAILABLE)?, connection)
}
pub fn save_to(dir: &std::path::Path, connection: &Connection) -> Result<(), &'static str> {
    if !connection.validate() {
        return Err("Invalid connection inputs");
    }
    let body = serde_json::to_vec_pretty(&Saved::new(connection)).map_err(|_| UNAVAILABLE)?;
    write(dir, FILE, &body)
}
/// Writes `body` to a new private file, then renames it over `name`.
fn write(dir: &std::path::Path, name: &str, body: &[u8]) -> Result<(), &'static str> {
    if let Some(parent) = dir.parent()
        && !parent.is_dir()
    {
        private_dir(parent, true).map_err(|_| UNAVAILABLE)?;
    }
    private_dir(dir, true).map_err(|_| NOT_PRIVATE)?;
    let temporary = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let _ = std::fs::remove_file(&temporary);
    let written = new_private(&temporary)
        .map_err(|_| NOT_PRIVATE)
        .and_then(|mut f| {
            f.write_all(body)
                .and_then(|_| f.sync_all())
                .map_err(|_| UNAVAILABLE)
        });
    if let Err(e) =
        written.and_then(|_| std::fs::rename(&temporary, dir.join(name)).map_err(|_| UNAVAILABLE))
    {
        let _ = std::fs::remove_file(&temporary);
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod directory_tests {
    use super::*;

    #[test]
    fn saving_creates_a_missing_private_parent() {
        let root =
            std::env::temp_dir().join(format!("precept-settings-parent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir(&root).unwrap();
        let dir = root.join("precept/config");
        let connection = Connection::default();
        save_to(&dir, &connection).unwrap();
        assert_eq!(load_from(&dir), Some(connection));
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use precept_ui_core::connection::Target;
    use std::os::unix::fs::PermissionsExt;
    fn scratch(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("precept-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn wsl() -> Connection {
        Connection {
            target: Target::Wsl,
            distribution: "archlinux".into(),
            user: "operator".into(),
            helper: "/usr/bin/precept-bridge".into(),
            wsl_runtime: "/home/operator/.local/state/precept/runtime".into(),
            wsl_endpoint: "/home/operator/.local/state/precept/runtime/control.sock".into(),
            ..Default::default()
        }
    }
    #[test]
    fn saves_privately_reloads_and_replaces() {
        let root = scratch("save");
        let dir = root.join("precept");
        save_to(&dir, &wsl()).unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join(FILE)), 0o600);
        assert_eq!(load_from(&dir), Some(wsl()));
        let mut other = wsl();
        other.distribution = "Ubuntu-24.04".into();
        save_to(&dir, &other).unwrap();
        assert_eq!(load_from(&dir), Some(other));
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "no temporary left"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn settings_save_as_private_toml_beside_the_connection_and_refuse_shared_files() {
        use precept_ui_core::settings::{Appearance, CustomSeeds};
        let root = scratch("settings");
        let dir = root.join("precept");
        let settings = Settings {
            format: Settings::FORMAT,
            appearance: Appearance {
                theme: Some("ledger".into()),
                style: Some("midnight".into()),
                mode: Some("light".into()),
                high_contrast: Some(false),
                language: Some("zh-CN".into()),
                sidebar_collapsed: Some(true),
                custom: Some(CustomSeeds {
                    support: None,
                    accent: "#d0457a".into(),
                    background: "#10141c".into(),
                    text: "#e6e9f0".into(),
                }),
                material: Some("mica-alt".into()),
                opacity: Some(72),
                text_size: Some(15),
            },
            shortcuts: [("reconnect".to_owned(), "mod+e".to_owned())].into(),
            tag_colors: [
                ("git".to_owned(), "oklch(68% 0.13 36)".to_owned()),
                ("测试".to_owned(), "#336699".to_owned()),
            ]
            .into(),
            launch_guide_dismissed: true,
            upgrade_summary_dismissed: Some("1700000000000".into()),
            update_export_dismissed: Some("profile-export-0.7.0-20261209T120000Z.json".into()),
        };
        save_settings_to(&dir, &settings).unwrap();
        let text = std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
        assert!(
            text.contains("[appearance]")
                && text.contains("[appearance.custom]")
                && text.contains("[shortcuts]")
                && text.contains("[tag_colors]"),
            "{text}"
        );
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir.join(SETTINGS_FILE)), 0o600);
        assert_eq!(load_settings_from(&dir), Some(settings.clone()));
        save_to(&dir, &wsl()).unwrap();
        assert_eq!(load_from(&dir), Some(wsl()), "the connection is untouched");
        std::fs::write(dir.join(SETTINGS_FILE), "format = 1\nsurprise = true\n").unwrap();
        std::fs::set_permissions(
            dir.join(SETTINGS_FILE),
            std::fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        assert_eq!(
            load_settings_from(&dir),
            None,
            "unknown fields refuse the file"
        );
        save_settings_to(&dir, &settings).unwrap();
        std::fs::set_permissions(
            dir.join(SETTINGS_FILE),
            std::fs::Permissions::from_mode(0o644),
        )
        .unwrap();
        assert_eq!(load_settings_from(&dir), None, "a shared file is refused");
        let _ = std::fs::remove_dir_all(&root);
    }
    #[test]
    fn refuses_shared_or_invalid_files_instead_of_loosening() {
        let root = scratch("refuse");
        let dir = root.join("precept");
        save_to(&dir, &wsl()).unwrap();
        std::fs::set_permissions(dir.join(FILE), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(load_from(&dir), None, "group/world readable file refused");
        std::fs::set_permissions(dir.join(FILE), std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(load_from(&dir), None, "shared directory refused");
        assert_eq!(save_to(&dir, &wsl()), Err(NOT_PRIVATE));
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(
            dir.join(FILE),
            r#"{"format":1,"connection":{"target":"wsl"}}"#,
        )
        .unwrap();
        std::fs::set_permissions(dir.join(FILE), std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(load_from(&dir), None, "invalid saved connection refused");
        let mut bad = wsl();
        bad.wsl_runtime = "relative".into();
        assert!(save_to(&dir, &bad).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
