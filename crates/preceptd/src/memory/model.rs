use crate::stamp::Stamp;
use serde::{Deserialize, Serialize};

/// The most entries kept per project.
pub const MAX_ENTRIES: usize = 300;
pub const MAX_TITLE: usize = 120;
pub const MAX_BODY: usize = 2000;
/// A reaffirmation's stated basis (what verified the note).
pub const MAX_BASIS: usize = 300;
pub const MAX_DISPUTE_REASON: usize = 240;
/// Earlier bodies kept per entry.
pub const MAX_HISTORY: usize = 5;
/// Environment entries a context carries (all of them, up to this).
pub const BRIEF_ENVIRONMENT: usize = 8;
/// Other entries a context carries, by weight.
pub const BRIEF_RELEVANT: usize = 5;
/// The most text the memory in a context carries, in bytes.
pub const BRIEF_BYTES: usize = 2560;

pub(super) const DAY_MS: u64 = 86_400_000;
/// Confirmation window for reaffirmed, pinned and operator-edited notes.
pub const FADE_AFTER_DAYS: u64 = 60;
/// Confirmation window for notes that have never been reaffirmed.
pub const UNUSED_FADE_AFTER_DAYS: u64 = 30;
/// Age in days after which an un-recalled, un-reaffirmed note appears in upkeep.
pub const UNUSED_UPKEEP_DAYS: u64 = 14;
/// Days an agent-forgotten note stays recoverable by the operator.
pub const FORGOTTEN_RETENTION_DAYS: u64 = 14;
pub const FORGOTTEN_RETENTION_MS: u64 = FORGOTTEN_RETENTION_DAYS * DAY_MS;
/// Maximum recently forgotten notes retained per project.
pub const MAX_FORGOTTEN: usize = 64;
/// Days without confirmation after which reads carry a verify-first notice.
pub const NOTICE_AFTER_DAYS: u64 = 7;
/// Confirmations after which a caution, lesson or attempt is filed once as a
/// suggested project rule (it held in that many more sessions).
pub const PROPOSE_AFTER: u32 = 3;
/// Changes within this window that make an entry unstable.
pub(super) const UNSTABLE_WINDOW_MS: u64 = 7 * DAY_MS;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Facts about this machine: toolchains, paths, services.
    Environment,
    /// Pitfalls and steps that must come first.
    Caution,
    /// Ways of working that proved right.
    Lesson,
    /// What was tried and how it went (failures included).
    Attempt,
}
impl Kind {
    pub const ALL: [Kind; 4] = [
        Kind::Environment,
        Kind::Caution,
        Kind::Lesson,
        Kind::Attempt,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Environment => "environment",
            Kind::Caution => "caution",
            Kind::Lesson => "lesson",
            Kind::Attempt => "attempt",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Earlier {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<super::evidence::Confirmation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    pub body: String,
    pub until_ms: u64,
    pub by: Option<String>,
    /// The release and project commit it was written on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_on: Option<Stamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dispute {
    pub by: Option<String>,
    pub at_ms: u64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    #[serde(
        default = "super::evidence::first_revision",
        skip_serializing_if = "super::evidence::initial"
    )]
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<super::evidence::Event>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<super::evidence::Scope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_in: Option<super::evidence::Checkout>,
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub confirmations: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ever_reaffirmed: bool,
    #[serde(default)]
    pub recalls: u32,
    pub created_ms: u64,
    pub updated_ms: u64,
    pub confirmed_ms: u64,
    #[serde(default)]
    pub edited_by_operator: bool,
    /// Who wrote the current body: the agent's client label, `operator`, or
    /// none when unknown.
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_by: Option<String>,
    /// The work session it was written in, if any.
    #[serde(default)]
    pub session: Option<String>,
    #[serde(default)]
    pub history: Vec<Earlier>,
    /// When the body last changed (within the unstable window).
    #[serde(default)]
    pub changes: Vec<u64>,
    /// The suggested rule this note was filed as, once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proposed: Option<String>,
    /// The basis stated at the last reaffirmation, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    /// The release and project commit the current body was written on, and
    /// last confirmed on. Absent on notes kept before stamps existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written_on: Option<Stamp>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmed_on: Option<Stamp>,
    /// On an attempt: the lesson (its id) that resolved it. A resolved
    /// attempt leaves the context brief; its lesson carries what was learned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disputed: Option<Dispute>,
}

impl Entry {
    pub(super) fn current(&self) -> bool {
        self.replaced_by.is_none() && self.disputed.is_none()
    }

    pub(super) fn confirm(&mut self, now: u64, stamp: &Stamp) {
        self.basis = None;
        self.scope = None;
        self.checked_in = None;
        self.ever_reaffirmed = true;
        self.confirmations = self.confirmations.saturating_add(1);
        self.confirmed_ms = now;
        self.confirmed_on = Some(stamp.clone());
    }

    pub(super) fn replace(&mut self, id: String, by: Option<String>, now: u64) {
        self.history.insert(
            0,
            Earlier {
                revision: Some(self.revision),
                confirmation: None,
                title: None,
                body: self.body.clone(),
                until_ms: now,
                by,
                written_on: self.written_on.clone(),
                replaced_by: Some(id.clone()),
            },
        );
        self.history.truncate(MAX_HISTORY);
        self.replaced_by = Some(id);
        self.updated_ms = now;
    }

    /// A new body: the earlier one goes to history; a correction resets
    /// confirmations (they were for the old text) but keeps the pin.
    pub(super) fn correct(
        &mut self,
        body: String,
        by: Option<String>,
        session: Option<String>,
        now: u64,
        stamp: &Stamp,
    ) -> Result<(), precept_ipc::Error> {
        let next = self
            .revision
            .checked_add(1)
            .ok_or(precept_ipc::Error::Capacity)?;
        let confirmation = (self.confirmations > 0).then(|| super::evidence::Confirmation {
            confirmed_ms: self.confirmed_ms,
            confirmed_on: self.confirmed_on.take(),
            basis: self.basis.take(),
            scope: self.scope.take(),
            checked_in: self.checked_in.take(),
        });
        self.history.insert(
            0,
            Earlier {
                revision: Some(self.revision),
                confirmation,
                title: None,
                body: std::mem::take(&mut self.body),
                until_ms: now,
                by: self.by.take(),
                written_on: self.written_on.take(),
                replaced_by: None,
            },
        );
        self.history.truncate(MAX_HISTORY);
        self.revision = next;
        self.scope = None;
        self.checked_in = None;
        self.body = body;
        self.by = by;
        self.session = session;
        self.ever_reaffirmed |= self.confirmations > 0;
        self.confirmations = 0;
        self.basis = None;
        self.updated_ms = now;
        self.confirmed_ms = now;
        self.written_on = Some(stamp.clone());
        self.confirmed_on = None;
        self.changes
            .retain(|t| now.saturating_sub(*t) <= UNSTABLE_WINDOW_MS);
        self.changes.push(now);
        Ok(())
    }
}

#[derive(Serialize)]
pub(super) struct NoteSummary<'a> {
    id: &'a str,
    kind: Kind,
    title: &'a str,
}

impl Entry {
    pub(super) fn summary(&self) -> NoteSummary<'_> {
        NoteSummary {
            id: &self.id,
            kind: self.kind,
            title: &self.title,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Forgotten {
    pub entry: Entry,
    pub forgotten_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forgotten_by: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resolved_attempts: Vec<String>,
}

impl Forgotten {
    pub fn view(&self, now: u64) -> serde_json::Value {
        let mut v = self.entry.view(now);
        v["forgotten_ms"] = serde_json::json!(self.forgotten_ms);
        v["forgotten_by"] = serde_json::json!(self.forgotten_by);
        v["expires_ms"] =
            serde_json::json!(self.forgotten_ms.saturating_add(FORGOTTEN_RETENTION_MS));
        v
    }
}

/// What `remember` did.
#[derive(Debug, PartialEq, Eq)]
pub enum Remembered {
    Added,
    Reaffirmed,
    Corrected,
}
impl Remembered {
    pub fn as_str(&self) -> &'static str {
        match self {
            Remembered::Added => "added",
            Remembered::Reaffirmed => "reaffirmed",
            Remembered::Corrected => "corrected",
        }
    }
}
