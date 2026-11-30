//! The Git exclude block: a Precept-marked block in the repository's own
//! `.git/info/exclude` that keeps the machine-local agent configuration
//! Precept writes into the checkout (Qoder's project MCP entry) out of
//! commits. `.git/info/exclude` is never committed or shared, so the block
//! changes only this clone. Pure text functions; the daemon does the file I/O,
//! only on an explicit operator action.
pub use crate::marked::{Malformed, State};

/// The repository-relative exclude file of a checkout whose `.git` is a
/// directory (a linked worktree's lives outside the checkout: unsupported).
pub const FILE: &str = ".git/info/exclude";
/// The checkout-relative paths the block keeps out of commits.
pub const PATHS: [&str; 1] = [".qoder/settings.local.json"];
pub const BEGIN: &str = "# precept:begin v1";
const BEGIN_PREFIX: &str = "# precept:begin";
pub const END: &str = "# precept:end";

const MARKERS: crate::marked::Markers = crate::marked::Markers {
    begin_prefix: BEGIN_PREFIX,
    end: END,
};

/// The block (no trailing newline): each path anchored at the checkout root.
pub fn block() -> String {
    let mut text = format!(
        "{BEGIN}\n# Machine-local agent configuration written by Precept; never commit it.\n"
    );
    for path in PATHS {
        text.push('/');
        text.push_str(path);
        text.push('\n');
    }
    text.push_str(END);
    text
}

pub fn state(existing: Option<&str>) -> Result<State, Malformed> {
    MARKERS.state(existing, &block())
}

/// `existing` (or a new file) with the current block.
pub fn upsert(existing: Option<&str>) -> Result<String, Malformed> {
    MARKERS.upsert(existing, &block())
}

/// `existing` without the block, or `None` when nothing else would remain.
pub fn remove(existing: &str) -> Result<Option<String>, Malformed> {
    MARKERS.remove(existing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_block_keeps_git_defaults_and_round_trips() {
        let git_default = "# git ls-files --others --exclude-from=.git/info/exclude\n\
# Lines that start with '#' are comments.\n";
        let with = upsert(Some(git_default)).unwrap();
        assert!(with.starts_with(git_default));
        assert!(with.contains("\n/.qoder/settings.local.json\n"));
        assert_eq!(state(Some(&with)), Ok(State::Current));
        assert_eq!(upsert(Some(&with)).unwrap(), with);
        assert_eq!(remove(&with).unwrap().unwrap(), git_default);
        assert_eq!(remove(&upsert(None).unwrap()), Ok(None));
        let older = with.replace("/.qoder/settings.local.json", "/.qoder/old");
        assert_eq!(state(Some(&older)), Ok(State::Outdated));
        assert_eq!(upsert(Some(&older)).unwrap(), with);
        // Another tool's comment that merely mentions Precept is not a marker.
        assert_eq!(state(Some("# precept docs\n")), Ok(State::Absent));
        assert_eq!(
            state(Some(&format!("{BEGIN}\n{BEGIN}\n{END}\n"))),
            Err(Malformed)
        );
    }
}
