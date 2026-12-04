//! Which Precept build recorded something, and on which commit of the
//! project's checkout: read by the daemon at that moment, never supplied by
//! a caller, so later review orders records by version rather than by time.
use precept_core::git_head::LinkedWorktree;
use serde::{Deserialize, Serialize};

/// This daemon's release.
pub const RELEASE: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stamp {
    /// The Precept release that recorded it.
    pub release: String,
    /// The commit the project's HEAD named; absent when it could not be read
    /// exactly (no project root, an unborn branch, an unexpected ref).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The worktree when a check was claimed: `clean`, or `dirty:` and the
    /// bounded content fingerprint (absent on other stamps).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
}

impl Stamp {
    /// The stamp for `project`'s main checkout now.
    pub fn now(profiles: &crate::profiles::Profiles, project: &str) -> Self {
        Self::now_in(profiles, project, None)
    }
    /// The stamp for `project` now, from `worktree` when given.
    pub fn now_in(
        profiles: &crate::profiles::Profiles,
        project: &str,
        worktree: Option<&LinkedWorktree>,
    ) -> Self {
        let head = match worktree {
            Some(wt) => wt.head.clone(),
            None => profiles
                .repository(project)
                .ok()
                .and_then(|r| precept_core::git_head::head(&r)),
        };
        Self {
            release: RELEASE.into(),
            head,
            worktree: None,
        }
    }
    /// The stamp with the worktree's state, for a claimed check. Runs Git
    /// (status and the bounded fingerprint), so only claims and their
    /// currency use it, never the per-event evidence stamp.
    pub fn with_worktree(profiles: &crate::profiles::Profiles, project: &str) -> Self {
        Self::with_worktree_in(profiles, project, None)
    }
    /// [`Self::with_worktree`] for `worktree` when given, else the main checkout.
    pub fn with_worktree_in(
        profiles: &crate::profiles::Profiles,
        project: &str,
        worktree: Option<&LinkedWorktree>,
    ) -> Self {
        let mut stamp = Self::now_in(profiles, project, worktree);
        let root = match worktree {
            Some(wt) => Some(wt.root.clone()),
            None => profiles
                .read()
                .ok()
                .and_then(|(_, roots)| roots.get(project).cloned()),
        };
        stamp.worktree = root.and_then(|root| {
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
