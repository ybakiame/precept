//! A Precept-marked block inside a text file someone else owns: find it,
//! replace or append it, remove it. Everything outside the markers is kept
//! byte for byte, and writing the same block twice changes nothing.

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// No file, or a file without the block.
    Absent,
    /// The current block.
    Current,
    /// A Precept block of another version or text.
    Outdated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed;

/// One kind of block: what its first marker starts with (any version) and
/// its end marker.
#[derive(Clone, Copy)]
pub struct Markers {
    pub begin_prefix: &'static str,
    pub end: &'static str,
}

impl Markers {
    /// The byte range of the existing block (markers included), if exactly one.
    fn span(self, text: &str) -> Result<Option<(usize, usize)>, Malformed> {
        let begins: Vec<usize> = text
            .match_indices(self.begin_prefix)
            .map(|(i, _)| i)
            .collect();
        let ends: Vec<usize> = text.match_indices(self.end).map(|(i, _)| i).collect();
        match (begins.as_slice(), ends.as_slice()) {
            ([], []) => Ok(None),
            ([b], [e]) if b < e => Ok(Some((*b, e + self.end.len()))),
            _ => Err(Malformed),
        }
    }

    pub fn state(self, existing: Option<&str>, block: &str) -> Result<State, Malformed> {
        let Some(text) = existing else {
            return Ok(State::Absent);
        };
        Ok(match self.span(text)? {
            None => State::Absent,
            Some((b, e)) if text[b..e] == *block => State::Current,
            Some(_) => State::Outdated,
        })
    }

    /// `existing` (or a new file) with `block` in place of an old one, or
    /// appended after a blank line.
    pub fn upsert(self, existing: Option<&str>, block: &str) -> Result<String, Malformed> {
        let Some(text) = existing else {
            return Ok(format!("{block}\n"));
        };
        Ok(match self.span(text)? {
            Some((b, e)) => format!("{}{block}{}", &text[..b], &text[e..]),
            None if text.trim().is_empty() => format!("{block}\n"),
            None => {
                let base = text.trim_end_matches('\n');
                format!("{base}\n\n{block}\n")
            }
        })
    }

    /// `existing` without the block (and the blank line before it), or `None`
    /// when nothing else would remain (the file can be deleted).
    pub fn remove(self, existing: &str) -> Result<Option<String>, Malformed> {
        let Some((b, e)) = self.span(existing)? else {
            return Ok(Some(existing.to_owned()));
        };
        let before = existing[..b].trim_end_matches('\n');
        let after = existing[e..].trim_start_matches('\n');
        let joined = match (before.is_empty(), after.is_empty()) {
            (true, true) => return Ok(None),
            (true, false) => after.to_owned(),
            (false, true) => format!("{before}\n"),
            (false, false) => format!("{before}\n\n{after}"),
        };
        Ok(Some(joined))
    }
}
