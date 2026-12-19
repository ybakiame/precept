//! Project memory as the daemon reports it (`memories.list`): agents' notes
//! on one project (environment, cautions, lessons, attempts), weighted.
//! Parsed and bounded here; the Memory page shows, edits, pins, restores and
//! deletes them.
use crate::i18n::{Locale, Msg, tr};
use crate::presentation::sanitize;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Environment,
    Caution,
    Lesson,
    Attempt,
}
impl Kind {
    pub const ALL: [Kind; 4] = [
        Kind::Environment,
        Kind::Caution,
        Kind::Lesson,
        Kind::Attempt,
    ];
    /// The heading of the kind's group.
    pub fn heading(self) -> Msg {
        match self {
            Kind::Environment => Msg::MemoryKindEnvironment,
            Kind::Caution => Msg::MemoryKindCaution,
            Kind::Lesson => Msg::MemoryKindLesson,
            Kind::Attempt => Msg::MemoryKindAttempt,
        }
    }
    /// The kind's base weight (as the daemon weighs it).
    pub fn base(self) -> f64 {
        match self {
            Kind::Environment => 100.0,
            Kind::Caution => 60.0,
            Kind::Lesson => 40.0,
            Kind::Attempt => 20.0,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Earlier {
    pub title: Option<String>,
    pub confirmation: Option<Confirmation>,
    pub revision: Option<u64>,
    pub body: String,
    pub until_ms: u64,
    pub by: Option<String>,
    #[serde(default)]
    pub written_on: Option<crate::presentation::Stamp>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Dispute {
    pub by: Option<String>,
    pub at_ms: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Event {
    pub revision: u64,
    pub at_ms: u64,
    pub action: String,
    pub origin: Origin,
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Origin {
    pub task_id: Option<String>,
    pub session: Option<String>,
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Checkout {
    pub branch: Option<String>,
    pub linked: bool,
    pub revision_supplied: bool,
}
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Scope {
    pub check: String,
    pub toolchain: Option<String>,
    pub dependency: Option<String>,
    pub platform: Option<String>,
    pub mode: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Default)]
pub struct Confirmation {
    pub basis: Option<String>,
    pub scope: Option<Scope>,
    pub checked_in: Option<Checkout>,
    pub confirmed_ms: Option<u64>,
    pub confirmed_on: Option<crate::presentation::Stamp>,
}

impl Confirmation {
    fn sanitize(&mut self) {
        if let Some(c) = &mut self.checked_in {
            c.branch = c.branch.as_deref().map(|s| sanitize(s, 256));
        }
        self.basis = self.basis.as_deref().map(|b| block(b, 300));
        if let Some(s) = &mut self.scope {
            s.check = sanitize(&s.check, 16);
            for label in [
                &mut s.toolchain,
                &mut s.dependency,
                &mut s.platform,
                &mut s.mode,
            ]
            .into_iter()
            .flatten()
            {
                *label = sanitize(label, 64);
            }
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Entry {
    pub revision: Option<u64>,
    #[serde(flatten)]
    pub confirmation: Confirmation,
    #[serde(default)]
    pub events: Vec<Event>,
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub confirmations: u32,
    #[serde(default)]
    pub recalls: u32,
    pub updated_ms: u64,
    #[serde(default)]
    pub edited_by_operator: bool,
    pub by: Option<String>,
    #[serde(default)]
    pub history: Vec<Earlier>,
    pub weight: f64,
    #[serde(default)]
    pub unstable: bool,
    #[serde(default)]
    pub fading: bool,
    /// The suggested rule this note was filed as (it kept holding).
    #[serde(default)]
    pub proposed: Option<String>,
    /// The release and commit the body was written on, and last confirmed on.
    #[serde(default)]
    pub written_on: Option<crate::presentation::Stamp>,

    /// On an attempt: the lesson that resolved it.
    #[serde(default)]
    pub resolved_by: Option<String>,
    pub replaced_by: Option<String>,
    pub disputed: Option<Dispute>,
}

impl Entry {
    pub fn historical(&self) -> bool {
        self.resolved_by.is_some() || self.replaced_by.is_some()
    }
}

/// Text that keeps its line breaks: no other control or bidi characters,
/// at most `limit` characters.
fn block(value: &str, limit: usize) -> String {
    value
        .lines()
        .map(|l| sanitize(l, limit))
        .collect::<Vec<_>>()
        .join("\n")
        .chars()
        .take(limit)
        .collect()
}

#[derive(Deserialize)]
struct Reply {
    entries: Vec<Entry>,
}

/// Parses and bounds a daemon reply; every text is sanitized for display.
pub fn parse(v: serde_json::Value) -> Result<Vec<Entry>, &'static str> {
    let mut list = serde_json::from_value::<Reply>(v)
        .map_err(|_| "Unavailable")?
        .entries;
    if list.len() > 300 {
        return Err("Unavailable");
    }
    for e in &mut list {
        e.id = sanitize(&e.id, 16);
        e.title = sanitize(&e.title, 120);
        if e.confirmations == 0 {
            e.confirmation = Confirmation::default();
        }
        e.confirmation.sanitize();
        e.events.truncate(8);
        for event in &mut e.events {
            event.origin.session = event.origin.session.as_deref().map(|s| sanitize(s, 16));
            event.origin.task_id = event.origin.task_id.as_deref().map(|s| sanitize(s, 8));
        }
        e.body = block(&e.body, 2000);
        e.by = e.by.as_deref().map(|b| sanitize(b, 64));
        e.resolved_by = e.resolved_by.as_deref().map(|id| sanitize(id, 16));
        e.replaced_by = e.replaced_by.as_deref().map(|id| sanitize(id, 16));
        if let Some(dispute) = &mut e.disputed {
            dispute.by = dispute.by.as_deref().map(|by| sanitize(by, 64));
            dispute.reason = sanitize(&dispute.reason, 240);
        }
        e.history.truncate(5);
        for h in &mut e.history {
            h.body = block(&h.body, 2000);
            h.title = h.title.as_deref().map(|s| sanitize(s, 120));
            if let Some(c) = &mut h.confirmation {
                c.sanitize();
            }
            h.by = h.by.as_deref().map(|b| sanitize(b, 64));
        }
    }
    Ok(list)
}

impl Kind {
    /// The tag a rule proposed from a note of this kind carries.
    pub fn tag(self) -> &'static str {
        match self {
            Kind::Environment => "environment",
            Kind::Caution => "caution",
            Kind::Lesson => "lesson",
            Kind::Attempt => "attempt",
        }
    }
}

/// A rule key from a note's title: lowercase ASCII words joined by hyphens,
/// at most 60 characters; `memory-note` when nothing is left.
pub fn rule_key(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
        if out.len() >= 60 {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_owned();
    if out.is_empty() {
        "memory-note".into()
    } else {
        out
    }
}

/// Who wrote it, in words: "you" for the operator, an agent's formatted label, or "an agent".
pub fn author(locale: Locale, by: Option<&str>) -> String {
    match by {
        Some("operator") => tr(locale, Msg::MemoryByYou).to_owned(),
        Some(b) => crate::presentation::who(b).display(locale),
        None => tr(locale, Msg::MemoryByAgent).to_owned(),
    }
}

/// Why an entry weighs what it does: the kind's base and each addition.
pub fn why(locale: Locale, e: &Entry) -> String {
    let w = |m: Msg| tr(locale, m);
    let mut parts = vec![format!("{} {}", w(e.kind.heading()), e.kind.base())];
    if e.pinned {
        parts.push(w(Msg::MemoryWhyPinned).to_owned());
    }
    if e.confirmations > 0 {
        parts.push(
            w(Msg::MemoryWhyConfirmed)
                .replace("{n}", &e.confirmations.to_string())
                .replace("{w}", &(4 * e.confirmations.min(10)).to_string()),
        );
    }
    if e.edited_by_operator {
        parts.push(w(Msg::MemoryWhyEdited).to_owned());
    }
    if e.fading {
        parts.push(w(Msg::MemoryWhyFading).to_owned());
    }
    w(Msg::MemoryWeight)
        .replace("{w}", &format!("{}", e.weight.round()))
        .replace("{parts}", &parts.join(" · "))
}

/// How much the note was used: reaffirmed and recalled, in words.
pub fn usage(locale: Locale, e: &Entry) -> String {
    if e.confirmations == 0 && e.recalls == 0 {
        return tr(locale, Msg::MemoryUnused).to_owned();
    }
    tr(locale, Msg::MemoryUsage)
        .replace("{c}", &e.confirmations.to_string())
        .replace("{r}", &e.recalls.to_string())
}

/// The note linked to `e` in `list`: the lesson that resolved an attempt, or
/// the attempts a lesson resolved; each with the words that name the link.
pub fn links<'a>(list: &'a [Entry], e: &Entry) -> Vec<(&'a Entry, Msg)> {
    match &e.resolved_by {
        Some(id) => list
            .iter()
            .filter(|l| &l.id == id)
            .map(|l| (l, Msg::MemoryResolvedBy))
            .collect(),
        None => list
            .iter()
            .filter(|a| a.resolved_by.as_deref() == Some(e.id.as_str()))
            .map(|a| (a, Msg::MemoryResolves))
            .collect(),
    }
}

/// Filter applied on top of the loaded memory list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StateFilter {
    #[default]
    Current,
    Fading,
    Unstable,
    History,
    Pinned,
    Disputed,
}

/// Whether `entry` matches both the search text and `state` filter.
pub fn matches_filter(entry: &Entry, query: &str, state: StateFilter) -> bool {
    let state_ok = match state {
        StateFilter::Current => !entry.historical() || entry.disputed.is_some(),
        StateFilter::Fading => entry.fading,
        StateFilter::Unstable => entry.unstable,
        StateFilter::History => entry.historical(),
        StateFilter::Pinned => entry.pinned,
        StateFilter::Disputed => entry.disputed.is_some(),
    };
    if !state_ok {
        return false;
    }
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return true;
    }
    entry.title.to_ascii_lowercase().contains(&needle)
        || entry.body.to_ascii_lowercase().contains(&needle)
        || entry.kind.tag().contains(&needle)
}

/// IDs eligible for bulk cleanup quick-selection: fading or resolved attempts,
/// never pinned or disputed notes.
pub fn prunable_ids(list: &[Entry]) -> Vec<String> {
    list.iter()
        .filter(|e| (e.fading || e.resolved_by.is_some()) && !e.pinned && e.disputed.is_none())
        .map(|e| e.id.clone())
        .collect()
}

/// Unresolved, current, non-disputed attempt notes that failed at least twice
/// (reaffirmed once or more, or updated with recorded history).
pub fn repeated_attempts(list: &[Entry]) -> usize {
    list.iter()
        .filter(|entry| {
            entry.kind == Kind::Attempt
                && !entry.historical()
                && entry.disputed.is_none()
                && (entry.confirmations >= 1 || !entry.history.is_empty())
        })
        .count()
}

/// The Memory page's state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemoryPage {
    /// The project the loaded list belongs to.
    pub project: Option<String>,
    pub list: Option<Vec<Entry>>,
    pub busy: bool,
    pub error: Option<String>,
    /// The entry whose detail is open.
    pub open: Option<String>,
    /// The entry being edited, and its draft title and text.
    pub edit: Option<String>,
    pub title: String,
    pub body: String,
    /// The entry armed for deletion; the clear-all and batch confirmations.
    pub delete: Option<String>,
    pub clear: bool,
    pub filter: String,
    pub state_filter: StateFilter,
    pub select_mode: bool,
    pub selected: std::collections::BTreeSet<String>,
    pub delete_batch_open: bool,
    /// Cache key `(epoch, project)` for `list`.
    pub loaded_key: Option<(u64, String)>,
}
impl MemoryPage {
    pub fn opened(&self) -> Option<&Entry> {
        let id = self.open.as_deref()?;
        self.list.as_ref()?.iter().find(|e| e.id == id)
    }

    pub fn disputed_count(&self) -> usize {
        self.list
            .iter()
            .flatten()
            .filter(|entry| entry.disputed.is_some())
            .count()
    }

    pub fn repeated_attempts_count(&self) -> usize {
        self.list.as_deref().map_or(0, repeated_attempts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn usage_in_words_and_links_both_ways() {
        let list = parse(json!({"entries":[
            {"id":"aaaaaaaaaaaaaaaa","kind":"attempt","title":"Tried","body":"b","updated_ms":1,
             "by":null,"weight":20.0,"resolved_by":"bbbbbbbbbbbbbbbb"},
            {"id":"bbbbbbbbbbbbbbbb","kind":"lesson","title":"Learned","body":"b","updated_ms":1,
             "by":null,"weight":48.0,"confirmations":2,"recalls":5}
        ]}))
        .unwrap();
        let (attempt, lesson) = (&list[0], &list[1]);
        assert_eq!(
            usage(Locale::En, attempt),
            "no confirmations or search hits"
        );
        assert_eq!(usage(Locale::En, lesson), "reaffirmed 2 · 5 search hits");
        let up = links(&list, attempt);
        assert_eq!(
            (up[0].0.title.as_str(), up[0].1),
            ("Learned", Msg::MemoryResolvedBy)
        );
        let down = links(&list, lesson);
        assert_eq!(
            (down[0].0.title.as_str(), down[0].1),
            ("Tried", Msg::MemoryResolves)
        );
    }
    #[test]
    fn parses_bounds_and_explains_weight() {
        let list = parse(json!({"entries":[{
            "id":"0123456789abcdef","kind":"lesson","title":"Run\u{202e} tests","body":"a\nb\u{7}",
            "pinned":true,"confirmations":3,"recalls":2,"created_ms":1,"updated_ms":2,
            "confirmed_ms":2,"edited_by_operator":true,"by":"operator","history":[],
            "changes":[],"weight":1062.0,"unstable":false,"fading":false,"session":null
        }]}))
        .unwrap();
        let e = &list[0];
        assert_eq!(e.title, "Run tests");
        assert_eq!(e.body, "a\nb");
        assert_eq!(author(Locale::En, e.by.as_deref()), "you");
        assert_eq!(
            author(Locale::En, Some("workbuddy · precept 1.0.0")),
            "WorkBuddy · precept 1.0.0"
        );
        assert_eq!(
            author(Locale::En, Some("my-script 1")),
            "Other agent · my-script 1"
        );
        assert_eq!(author(Locale::En, None), "an agent");
        let text = why(Locale::En, e);
        assert!(
            text.starts_with(
                "Weight 1062: Lessons 40 · pinned +1000 · 3 confirmations +12 · edited by you +10"
            ),
            "{text}"
        );
        assert!(parse(json!({"entries":"x"})).is_err());
        assert_eq!(rule_key("Run  the Tests!"), "run-the-tests");
        assert_eq!(rule_key("构建路径"), "memory-note");
    }

    #[test]
    fn filter_and_prunable_selection_never_pick_pinned() {
        let list = parse(json!({"entries":[
            {"id":"aaaaaaaaaaaaaaaa","kind":"attempt","title":"Old fail","body":"build failed","updated_ms":1,"by":null,"weight":10.0,"fading":true,"pinned":false},
            {"id":"bbbbbbbbbbbbbbbb","kind":"attempt","title":"Fixed bug","body":"fixed","updated_ms":1,"by":null,"weight":15.0,"resolved_by":"cccccccccccccccc","pinned":false},
            {"id":"cccccccccccccccc","kind":"lesson","title":"Keep me","body":"critical lesson","updated_ms":1,"by":null,"weight":1040.0,"fading":true,"pinned":true}
        ]}))
        .unwrap();
        assert_eq!(
            prunable_ids(&list),
            vec!["aaaaaaaaaaaaaaaa", "bbbbbbbbbbbbbbbb"]
        );
        assert!(matches_filter(&list[0], "fail", StateFilter::Fading));
        assert!(!matches_filter(&list[0], "fail", StateFilter::Pinned));
        assert!(matches_filter(&list[1], "", StateFilter::History));
        assert!(!matches_filter(&list[1], "", StateFilter::Current));
        assert!(matches_filter(&list[2], "lesson", StateFilter::Pinned));
    }

    #[test]
    fn confirmation_stays_with_its_revision_and_legacy_creation_has_no_evidence() {
        let list=parse(serde_json::json!({"entries":[{"id":"aaaaaaaaaaaaaaaa","title":"fixture","body":"current","kind":"lesson","updated_ms":3,"weight":40.0,
            "confirmed_on":{"release":"0.8.2"},"confirmed_ms":3,"history":[{"body":"earlier","until_ms":2,"revision":1,
                "confirmation":{"basis":"old\u{202e} evidence","scope":{"check":"source","dependency":"@example/pkg@2"}}}]}]})).unwrap();
        assert_eq!(list[0].confirmation, Confirmation::default());
        let prior = list[0].history[0].confirmation.as_ref().unwrap();
        assert_eq!(prior.basis.as_deref(), Some("old evidence"));
        assert_eq!(
            prior.scope.as_ref().unwrap().dependency.as_deref(),
            Some("@example/pkg@2")
        );
    }

    #[test]
    fn parses_corrections_and_keeps_disputes_visible_for_review() {
        let list = parse(json!({"entries":[
            {"id":"aaaaaaaaaaaaaaaa","kind":"lesson","title":"Older","body":"old","updated_ms":1,
             "weight":40.0,"replaced_by":"bbbb\u{202e}bbbbbbbbbbbb"},
            {"id":"bbbbbbbbbbbbbbbb","kind":"lesson","title":"Newer","body":"new","updated_ms":2,
             "weight":39.0,"fading":true,"disputed":{"by":"codex\u{202e}","at_ms":3,
             "reason":format!("Needs\u{7} review {}", "a".repeat(240))}},
            {"id":"cccccccccccccccc","kind":"lesson","title":"Unchanged","body":"same","updated_ms":1,
             "weight":40.0}
        ]}))
        .unwrap();
        let (older, newer, unchanged) = (&list[0], &list[1], &list[2]);
        assert_eq!(older.replaced_by.as_deref(), Some(newer.id.as_str()));
        assert!(!matches_filter(older, "", StateFilter::Current));
        assert!(matches_filter(older, "", StateFilter::History));
        let dispute = newer.disputed.as_ref().unwrap();
        assert_eq!(dispute.by.as_deref(), Some("codex"));
        assert_eq!(dispute.at_ms, 3);
        assert!(dispute.reason.starts_with("Needs review "));
        assert_eq!(dispute.reason.chars().count(), 241);
        assert!(dispute.reason.ends_with('…'));
        assert!(matches_filter(newer, "new", StateFilter::Disputed));
        assert!(matches_filter(newer, "", StateFilter::Current));
        assert!(prunable_ids(&list).is_empty());
        assert!(unchanged.disputed.is_none() && unchanged.replaced_by.is_none());
    }
}
