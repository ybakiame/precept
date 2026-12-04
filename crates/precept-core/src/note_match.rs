//! Deterministic term matching for project memory suggestions.

use std::collections::BTreeSet;

fn is_cjk(c: char) -> bool {
    c.is_alphabetic()
        && matches!(
            c as u32,
            0x3040..=0x30FF | 0x31F0..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF
                | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x2EE5F | 0x30000..=0x323AF
        )
}

/// Lowercase ASCII words and overlapping pairs from runs of CJK characters.
pub fn terms(text: &str) -> BTreeSet<String> {
    let mut terms = BTreeSet::new();
    let mut word = String::new();
    let mut previous = None;
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_alphanumeric() {
            word.push(c.to_ascii_lowercase());
        } else if !word.is_empty() {
            terms.insert(std::mem::take(&mut word));
        }
        let current = is_cjk(c).then_some(c);
        if let Some((a, b)) = previous.zip(current) {
            terms.insert([a, b].into_iter().collect());
        }
        previous = current;
    }
    terms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii_words_and_cjk_pairs_have_boundaries() {
        let got = terms("Rust,rust 构建缓存! 缓-存");
        assert_eq!(
            got.into_iter().collect::<Vec<_>>(),
            ["rust", "建缓", "构建", "缓存"]
        );
    }
}
