//! The AGENTS.md pointer: a short, fixed, Precept-marked block telling any
//! agent that reads `AGENTS.md` where this project's reviewed context is and
//! when to read it. Pure text functions; the daemon does the file I/O, only on
//! an explicit operator action. Everything outside the markers is preserved
//! byte for byte; writing the same block twice changes nothing.
use sha2::{Digest, Sha256};

pub const FILE: &str = "AGENTS.md";
pub const BEGIN: &str = "<!-- precept:begin v1 -->";
const BEGIN_PREFIX: &str = "<!-- precept:begin";
pub const END: &str = "<!-- precept:end -->";
/// The largest AGENTS.md Precept edits.
pub const MAX_BYTES: usize = 1024 * 1024;

pub use crate::marked::{Malformed, State};

const MARKERS: crate::marked::Markers = crate::marked::Markers {
    begin_prefix: BEGIN_PREFIX,
    end: END,
};

/// The block (no trailing newline); the same for every project, since one
/// `precept` server serves the project of the session's folder.
pub fn block() -> String {
    format!(
        "{BEGIN}\n## Precept\n\nThis project's confirmed engineering context (the developer's reviewed \
preferences and the repository's contracts) is served by Precept. Before planning or editing, call \
`get_effective_context` on the `precept` MCP server, and again after your context is \
compacted. Current repository files and contracts outrank those preferences: report a conflict \
instead of choosing silently.\n{END}"
    )
}

/// Lowercase hex SHA-256 of `bytes` (the preview's identity of a file).
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn state(existing: Option<&str>) -> Result<State, Malformed> {
    MARKERS.state(existing, &block())
}

/// `existing` (or a new file) with the current block in place of an old one,
/// or appended after a blank line.
pub fn upsert(existing: Option<&str>) -> Result<String, Malformed> {
    MARKERS.upsert(existing, &block())
}

/// `existing` without the block (and the blank line before it), or `None`
/// when nothing else would remain (the file can be deleted).
pub fn remove(existing: &str) -> Result<Option<String>, Malformed> {
    MARKERS.remove(existing)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_is_idempotent_and_preserves_everything_else() {
        let created = upsert(None).unwrap();
        assert_eq!(state(Some(&created)), Ok(State::Current));
        assert_eq!(upsert(Some(&created)).unwrap(), created);
        assert_eq!(remove(&created), Ok(None));

        let prose = "# Repo rules\n\nUse tabs.\n";
        let with = upsert(Some(prose)).unwrap();
        assert!(with.starts_with(prose));
        assert_eq!(upsert(Some(&with)).unwrap(), with);
        assert_eq!(remove(&with).unwrap().unwrap(), prose);

        let middle = format!("Top\n\n{BEGIN}\n## Precept\n\nAn older text.\n{END}\n\nBottom\n");
        assert_eq!(state(Some(&middle)), Ok(State::Outdated));
        let updated = upsert(Some(&middle)).unwrap();
        assert_eq!(updated, format!("Top\n\n{}\n\nBottom\n", block()));
        assert_eq!(remove(&updated).unwrap().unwrap(), "Top\n\nBottom\n");
        let v0 = middle.replace("precept:begin v1", "precept:begin v0");
        assert_eq!(state(Some(&v0)), Ok(State::Outdated));
    }

    #[test]
    fn unbalanced_markers_are_refused() {
        for bad in [
            format!("x\n{BEGIN}\n"),
            format!("{END}\n{BEGIN}\n"),
            format!("{}\n{}\n", block(), block()),
        ] {
            assert_eq!(upsert(Some(&bad)), Err(Malformed));
            assert_eq!(remove(&bad), Err(Malformed));
            assert_eq!(state(Some(&bad)), Err(Malformed));
        }
        assert_eq!(state(None), Ok(State::Absent));
        assert_eq!(digest(b"").len(), 64);
    }
}
