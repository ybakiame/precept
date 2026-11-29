//! Which Precept build recorded something, and on which commit of the
//! project's checkout: read by the daemon at that moment, never supplied by
//! a caller, so later review orders records by version rather than by time.
use serde::{Deserialize, Serialize};

/// This daemon's release.
pub const RELEASE: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    /// The Precept release that recorded it.
    pub release: String,
    /// The commit the project's HEAD named; absent when it could not be read
    /// exactly (no project root, a linked worktree, an unborn branch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The worktree when a check was claimed: `clean`, or `dirty:` and the
    /// bounded content fingerprint (absent on other stamps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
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
            worktree: None,
        }
    }
    /// The stamp with the worktree's state, for a claimed check. Runs Git
    /// (status and the bounded fingerprint), so only claims and their
    /// currency use it, never the per-event evidence stamp.
    pub fn with_worktree(profiles: &crate::profiles::Profiles, project: &str) -> Self {
        let mut stamp = Self::now(profiles, project);
        stamp.worktree = profiles.read().ok().and_then(|(_, roots)| {
            let root = roots.get(project)?.clone();
            use precept_core::WorktreeInspector;
            let tree = crate::worktree::GitInspector::default()
                .inspect(
                    &precept_core::Project {
                        name: project.to_owned(),
                        root,
                    },
                    true,
                )
                .ok()?;
            match (tree.dirty?, tree.worktree_fingerprint) {
                (false, _) => Some("clean".to_owned()),
                (true, Some(fp)) => Some(format!("dirty:{fp}")),
                (true, None) => None,
            }
        });
        stamp
    }
    /// Whether a claim stamped `self` still describes the checkout stamped
    /// `now`: `current`, `moved` (another commit), `worktree_changed` (same
    /// commit, other uncommitted content) or `unknown`.
    pub fn currency(&self, now: &Stamp) -> &'static str {
        match (&self.head, &now.head) {
            (Some(a), Some(b)) if a != b => "moved",
            (Some(_), Some(_)) => match (&self.worktree, &now.worktree) {
                (Some(a), Some(b)) if a == b => "current",
                (Some(_), Some(_)) => "worktree_changed",
                _ => "unknown",
            },
            _ => "unknown",
        }
    }
}
