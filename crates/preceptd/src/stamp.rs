//! Which Precept build recorded something, and on which commit of the
//! project's checkout: read by the daemon at that moment, never supplied by
//! a caller, so later review orders records by version rather than by time.
use serde::{Deserialize, Serialize};

/// This daemon's release.
pub const RELEASE: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    /// The Precept release that recorded it.
    pub release: String,
    /// The commit the project's HEAD named; absent when it could not be read
    /// exactly (no project root, a linked worktree, an unborn branch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
}

impl Stamp {
    /// The stamp for `project` now.
    pub fn now(profiles: &crate::profiles::Profiles, project: &str) -> Self {
        Self {
            release: RELEASE.into(),
            head: profiles
                .repository(project)
                .ok()
                .and_then(|r| precept_core::git_head::head(&r)),
        }
    }
}
