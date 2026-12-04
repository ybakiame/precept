use super::{Args, inside, resolve_checkout};
use precept_core::note_match;
use serde_json::{Value, json};

const ENGLISH: &[&str] = &[
    "that's wrong",
    "not right",
    "actually",
    "no,",
    "you misunderstood",
];
const CHINESE: &[&str] = &[
    "不对",
    "这不是",
    "那不是",
    "不是这样",
    "不是这个",
    "不是那个",
    "错了",
    "其实",
    "搞错",
    "误会",
    "应该是",
    "并不是",
];

const REMINDER: &str = "The developer may be correcting an earlier belief. If a project memory note holds it, replace it with `remember` (`replaces`) or `dispute` it. Record a durable correction as a lesson or caution, and record the decision in your work session.";

fn looks_like_correction(prompt: &str) -> bool {
    let normalized = prompt.to_ascii_lowercase().replace('’', "'");
    let word_char = |c: char| c.is_ascii_alphanumeric() || c == '_';
    ENGLISH.iter().any(|phrase| {
        normalized.match_indices(phrase).any(|(start, matched)| {
            let before = normalized[..start].chars().next_back();
            let after = normalized[start + matched.len()..].chars().next();
            !before.is_some_and(word_char)
                && (matched.ends_with(',') || !after.is_some_and(word_char))
        })
    }) || CHINESE.iter().any(|phrase| prompt.contains(phrase))
}

pub(super) async fn correction(args: &Args, stdin: &[u8]) -> Option<Value> {
    if !args.vendor.full_events {
        return None;
    }
    let root = args.root.as_ref()?;
    let input: Value = serde_json::from_slice(stdin).ok()?;
    let prompt = input.get("prompt")?.as_str()?;
    if !looks_like_correction(prompt) {
        return None;
    }
    let query = note_match::terms(prompt);
    let mut context = REMINDER.to_owned();
    let index = tokio::time::timeout(std::time::Duration::from_secs(4), async {
        let Some(mut checkout) = resolve_checkout(args, stdin).await? else {
            return Ok(None);
        };
        let mut params = json!({"client": args.label()});
        if let Some(wt) = checkout.worktree {
            params["worktree"] = json!(wt);
        }
        checkout
            .client
            .request("memory.index", params)
            .await
            .map(Some)
    })
    .await;
    let index = match index {
        Ok(Ok(Some(index))) => Some(index),
        Ok(Ok(None)) => return None,
        Ok(Err(precept_ipc::Error::ScopeMismatch)) => return None,
        _ if !inside(root, stdin) => return None,
        _ => None,
    };
    if let Some(index) = index
        && let Some(notes) = index["entries"].as_array()
    {
        let mut matches: Vec<_> = notes
            .iter()
            .filter_map(|note| {
                let (id, kind, title) = (
                    note["id"].as_str()?,
                    note["kind"].as_str()?,
                    note["title"].as_str()?,
                );
                let score = query.intersection(&note_match::terms(title)).count();
                (score > 0).then_some((score, id, kind, title))
            })
            .collect();
        matches.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        if !matches.is_empty() {
            context.push_str("\nCandidate notes (unreviewed, recall by id before relying on one):");
            for (_, id, kind, title) in matches.into_iter().take(3) {
                use std::fmt::Write;
                let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
                let _ = write!(context, "\n- [{kind}] {title} ({id})");
            }
        }
    }
    Some(json!({"hookSpecificOutput": {
        "hookEventName": "UserPromptSubmit", "additionalContext": context
    }}))
}

#[cfg(test)]
mod tests {
    use super::looks_like_correction;

    #[test]
    fn finds_corrections_with_word_boundaries() {
        for prompt in [
            "That’s wrong.",
            "It is not right.",
            "Actually, use the crate.",
            "No,use the crate.",
            "I think you misunderstood.",
            "不对，应该换一个。",
            "这不是同一个。",
            "说错了。",
            "其实可以。",
            "你搞错了。",
            "这是误会。",
            "应该是这个。",
            "并不是那个。",
        ] {
            assert!(looks_like_correction(prompt), "missed {prompt:?}");
        }
        for prompt in [
            "",
            "Check syntax, then continue.",
            "Contractually this is required.",
            "Use Reno, Nevada.",
            "That is not righteous.",
            "请检查构建缓存。",
            "是不是该先跑测试？",
            "不是很急，慢慢来。",
            "接着跑测试。",
        ] {
            assert!(!looks_like_correction(prompt), "matched {prompt:?}");
        }
    }
}
