//! This user's conventional Precept directories and daemon coordinates, shared
//! by every binary and the Desktop so that none needs them spelled out.
//!
//! State is `$XDG_STATE_HOME/precept` (default `~/.local/state/precept`) on
//! Unix and `%LOCALAPPDATA%/precept/state` on Windows; the runtime is its
//! `runtime` directory. The endpoint is `control.sock` in that runtime on Unix
//! and the named pipe `precept` on Windows. Roots must be absolute; nothing is
//! created, canonicalized or looked up under another name. Without an absolute
//! root the paths are empty, which every runtime check refuses.
use std::path::PathBuf;

const APP_DIR: &str = "precept";
/// The Windows named pipe of the default daemon.
pub const WINDOWS_ENDPOINT: &str = "precept";

fn absolute(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// The Unix state directory from `XDG_STATE_HOME` and `HOME`.
pub fn unix_state(xdg_state_home: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    xdg_state_home
        .filter(|p| p.is_absolute())
        .or_else(|| {
            home.filter(|p| p.is_absolute())
                .map(|p| p.join(".local/state"))
        })
        .map(|p| p.join(APP_DIR))
}

/// The Windows state directory from `LOCALAPPDATA`.
pub fn windows_state(local_app_data: Option<PathBuf>) -> Option<PathBuf> {
    local_app_data
        .filter(|p| p.is_absolute())
        .map(|p| p.join(APP_DIR).join("state"))
}

/// This user's Precept state directory, if its root is set and absolute.
pub fn state_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        windows_state(absolute("LOCALAPPDATA"))
    } else {
        unix_state(absolute("XDG_STATE_HOME"), absolute("HOME"))
    }
}

/// The default daemon's runtime directory (empty without a state directory).
pub fn runtime_dir() -> PathBuf {
    state_dir().map(|s| s.join("runtime")).unwrap_or_default()
}

/// The default daemon's endpoint.
pub fn endpoint() -> String {
    if cfg!(windows) {
        WINDOWS_ENDPOINT.into()
    } else {
        runtime_dir()
            .join("control.sock")
            .to_string_lossy()
            .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Unix paths are absolute only on Unix.
    #[cfg(unix)]
    #[test]
    fn unix_state_prefers_xdg_and_falls_back_to_home() {
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(
            unix_state(Some(PathBuf::from("/xdg/state")), home.clone()),
            Some(PathBuf::from("/xdg/state/precept"))
        );
        assert_eq!(
            unix_state(None, home.clone()),
            Some(PathBuf::from("/home/u/.local/state/precept"))
        );
        assert_eq!(
            unix_state(Some(PathBuf::from("relative")), home),
            Some(PathBuf::from("/home/u/.local/state/precept"))
        );
        assert_eq!(unix_state(Some(PathBuf::from("relative")), None), None);
    }

    #[test]
    fn windows_state_lives_under_local_app_data() {
        let base = std::env::temp_dir();
        assert_eq!(
            windows_state(Some(base.clone())),
            Some(base.join("precept").join("state"))
        );
        assert_eq!(windows_state(Some(PathBuf::from("relative"))), None);
        assert_eq!(windows_state(None), None);
    }
}
