//! Agent activity as the daemon reports it (`activity.list`): when an MCP
//! client started `precept-mcp` for a project, what it read (by count only) and
//! what was refused. The daemon keeps it in memory since it started; this only
//! parses and words it. Client names are self-reported labels, sanitized.
use crate::i18n::Msg;
use crate::presentation::sanitize;
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Counts {
    pub preferences: usize,
    pub contracts: usize,
    pub documents: usize,
    pub contract_status: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Event {
    pub id: u64,
    pub at_ms: u64,
    /// `started`, `context` or `refused`, among others.
    pub kind: String,
    /// `mcp`, `session` or `unknown`.
    pub via: String,
    pub project: Option<String>,
    pub client: Option<String>,
    /// `ok`, else an IPC error code.
    pub outcome: String,
    pub duration_ms: u64,
    #[serde(default)]
    pub counts: Option<Counts>,
    /// The work session the request belonged to, when the agent had one.
    #[serde(default)]
    pub session: Option<String>,
    /// The key of the rule a gate denial came from.
    #[serde(default)]
    pub rule: Option<String>,
    /// The release and commit it happened on.
    #[serde(default)]
    pub stamp: Option<crate::presentation::Stamp>,
    /// How this MCP session bound to the project, with no path recorded.
    #[serde(default)]
    pub binding_source: Option<precept_core::agents::BindingSource>,
}

/// Whether the project's persisted evidence chain still verifies.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Chain {
    pub ok: bool,
    pub entries: usize,
    pub dropped: u64,
    pub broken_at: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Page {
    pub daemon_started_ms: u64,
    pub events: Vec<Event>,
    #[serde(default)]
    pub more: bool,
    /// The chain's state (project lists only).
    #[serde(default)]
    pub chain: Option<Chain>,
}

/// The activity panel's state on the Agents page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// The project the loaded events belong to.
    pub project: Option<String>,
    pub page: Option<Page>,
    pub busy: bool,
    /// The last refusal (a fixed code).
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BindingCount {
    pub agent: Option<&'static precept_core::agents::Agent>,
    pub roots: u64,
    pub cwd: u64,
    pub config: u64,
}

impl Page {
    /// Started MCP sessions by harness and binding source; older entries with
    /// no recorded source and unknown clients are not guessed.
    pub fn binding_counts(&self) -> Vec<BindingCount> {
        use precept_core::agents::BindingSource;
        let mut counts = std::collections::BTreeMap::<&'static str, BindingCount>::new();
        for event in self.events.iter().filter(|event| {
            event.kind == "started" && event.outcome == "ok" && event.binding_source.is_some()
        }) {
            let Some(agent) = event
                .client
                .as_deref()
                .and_then(|label| crate::presentation::who(label).agent)
            else {
                continue;
            };
            let count = counts.entry(agent.name).or_insert_with(|| BindingCount {
                agent: Some(agent),
                ..Default::default()
            });
            match event.binding_source.unwrap() {
                BindingSource::Roots => count.roots += 1,
                BindingSource::Cwd => count.cwd += 1,
                BindingSource::Config => count.config += 1,
            }
        }
        counts.into_values().collect()
    }

    /// Parses and bounds a daemon reply.
    pub fn parse(value: serde_json::Value) -> Result<Self, &'static str> {
        let mut page: Self = serde_json::from_value(value).map_err(|_| "Unavailable")?;
        if page.events.len() > 500 {
            return Err("Unavailable");
        }
        for e in &mut page.events {
            e.client = e.client.as_deref().map(|c| sanitize(c, 64));
            e.session = e.session.as_deref().map(|s| sanitize(s, 32));
            e.outcome = sanitize(outcome_code(&e.outcome), 32);
        }
        Ok(page)
    }
    /// The most recent successful read, if any.
    pub fn last_read(&self) -> Option<&Event> {
        self.events
            .iter()
            .find(|e| e.outcome == "ok" && e.kind == "context")
    }
}

/// The code an outcome starts with: `ok`, a gate word or an IPC error
/// code, without any fields an error's text may carry after it.
fn outcome_code(outcome: &str) -> &str {
    let end = outcome
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(outcome.len());
    &outcome[..end]
}

/// How an outcome is marked in a list: routine results carry no mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Neutral,
    Warning,
    Danger,
}

/// `HH:MM:SS UTC` of a Unix millisecond time.
pub fn clock(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02} UTC",
        (ms / 3_600_000) % 24,
        (ms / 60_000) % 60,
        (ms / 1000) % 60
    )
}

/// `YYYY-MM-DD HH:MM UTC` of a Unix millisecond time.
pub fn date_time(ms: u64) -> String {
    let (y, m, d) = crate::presentation::civil_from_days((ms / 86_400_000) as i64);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        (ms / 3_600_000) % 24,
        (ms / 60_000) % 60
    )
}

impl crate::Model {
    pub fn chain_summary(&self, chain: &Chain) -> String {
        if !chain.ok {
            return match chain.broken_at {
                Some(at) => self.word(Msg::ChainBroken).replace("{n}", &at.to_string()),
                None => self.word(Msg::ChainInvalid).to_owned(),
            };
        }
        self.word(if chain.dropped > 0 {
            Msg::ChainOkDropped
        } else {
            Msg::ChainOk
        })
        .replace("{n}", &chain.entries.to_string())
        .replace("{dropped}", &chain.dropped.to_string())
    }

    /// What happened, in the operator's words.
    pub fn activity_summary(&self, e: &Event) -> String {
        let ok = e.outcome == "ok";
        match (e.kind.as_str(), ok) {
            ("started", true) => match e.binding_source {
                Some(source) => {
                    format!("{} ({})", self.word(Msg::ActivityStarted), source.as_str())
                }
                None => self.word(Msg::ActivityStarted).to_owned(),
            },
            ("started", false) => self.word(Msg::ActivityStartFailed).to_owned(),
            ("context", true) => {
                let c = e.counts.clone().unwrap_or_default();
                self.word(Msg::ActivityContext)
                    .replace("{preferences}", &c.preferences.to_string())
                    .replace("{contracts}", &c.contracts.to_string())
                    .replace("{documents}", &c.documents.to_string())
            }
            ("context", false) => self.word(Msg::ActivityContextFailed).to_owned(),
            ("refused", _) => self.word(Msg::ActivityRefused).to_owned(),
            ("gate", _) => match e.outcome.as_str() {
                "deny" => self.word(Msg::ActivityGateDeny),
                "allow" => self.word(Msg::ActivityGateAllow),
                "off" => self.word(Msg::ActivityGateOff),
                _ => self.word(Msg::ActivityOther),
            }
            .to_owned(),
            ("session", true) => self.word(Msg::ActivitySession).to_owned(),
            ("session", false) => self.word(Msg::ActivitySessionFailed).to_owned(),
            ("memory", true) => self.word(Msg::ActivityMemory).to_owned(),
            ("memory", false) => self.word(Msg::ActivityMemoryFailed).to_owned(),
            ("suggested", true) => self.word(Msg::ActivitySuggested).to_owned(),
            ("suggested", false) => match e.outcome.as_str() {
                "Unauthorized" => self.word(Msg::ActivitySuggestOff),
                "Unavailable" => self.word(Msg::ActivitySuggestNoProfile),
                "Conflict" => self.word(Msg::ActivitySuggestDuplicate),
                "Capacity" => self.word(Msg::ActivitySuggestLimit),
                _ => self.word(Msg::ActivitySuggestFailed),
            }
            .to_owned(),
            _ => self.word(Msg::ActivityOther).to_owned(),
        }
    }
    /// The mark an event's outcome earns, in words: none for a routine
    /// success or an allowed gate; the exceptions only.
    pub fn activity_outcome(&self, e: &Event) -> Option<(String, Tone)> {
        let (key, tone) = match (e.kind.as_str(), e.outcome.as_str()) {
            (_, "ok") | ("gate", "allow") => return None,
            ("gate", "off") => (Msg::OutcomeOff, Tone::Neutral),
            ("gate", "deny") => (Msg::OutcomeDenied, Tone::Warning),
            ("refused", _) | (_, "Unauthorized") => (Msg::OutcomeRefused, Tone::Danger),
            (_, "InvalidRequest" | "InvalidWorkState" | "InvalidTransition" | "TooLarge") => {
                (Msg::OutcomeInvalid, Tone::Warning)
            }
            (
                _,
                "Conflict"
                | "StaleGeneration"
                | "IdempotencyConflict"
                | "ReviewMismatch"
                | "ScopeMismatch"
                | "OwnerMismatch",
            ) => (Msg::OutcomeConflict, Tone::Warning),
            (_, "NotFound") => (Msg::OutcomeNotFound, Tone::Warning),
            (_, "Capacity" | "StorageFull") => (Msg::OutcomeLimit, Tone::Warning),
            (_, "Unavailable" | "Timeout" | "Busy") => (Msg::OutcomeUnavailable, Tone::Warning),
            _ => (Msg::OutcomeFailed, Tone::Warning),
        };
        let word = self.word(key);
        Some(match &e.rule {
            Some(rule) => (format!("{word} · {}", sanitize(rule, 64)), tone),
            None => (word.to_owned(), tone),
        })
    }
    /// Compact actor and source for a timeline row.
    pub fn activity_actor(&self, e: &Event) -> String {
        let actor = e.client.as_deref().map(crate::presentation::who);
        let via = match e.via.as_str() {
            "mcp" => Msg::ActivitySourceMcp,
            "session" => Msg::ActivityViaSession,
            _ => Msg::ActivityUnknownClient,
        };
        let Some(actor) = actor.as_ref() else {
            return self
                .word(match via {
                    Msg::ActivitySourceMcp => Msg::ActivityViaMcp,
                    other => other,
                })
                .into();
        };
        let name = actor
            .agent
            .map(|a| a.label)
            .or(actor.client.as_deref())
            .unwrap_or_else(|| self.word(Msg::ActorOtherAgent));
        let source = self.word(if actor.via_hook { Msg::ActorHook } else { via });
        match via {
            Msg::ActivityUnknownClient if !actor.via_hook => name.into(),
            _ => format!("{name} · {source}"),
        }
    }

    /// Who asked: the formatted actor label, else how it arrived.
    pub fn activity_who(&self, e: &Event) -> String {
        let who = match (&e.client, e.via.as_str()) {
            (Some(c), _) => crate::presentation::who(c).display(self.locale),
            (None, "session") => self.word(Msg::ActivityViaSession).to_owned(),
            (None, "unknown") => self.word(Msg::ActivityUnknownClient).to_owned(),
            (None, _) => self.word(Msg::ActivityViaMcp).to_owned(),
        };
        match &e.stamp {
            Some(stamp) => format!("{who} · {}", crate::presentation::stamp_words(stamp)),
            None => who,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pages_parse_bounded_and_read_in_words() {
        let page = Page::parse(json!({"daemon_started_ms":1_763_640_000_000u64,"capacity":500,"more":false,"events":[
            {"id":3,"at_ms":1_763_640_061_000u64,"kind":"context","via":"mcp","project":"alpha",
             "client":"agy\u{7} 1.2","outcome":"ok","duration_ms":4,
             "counts":{"preferences":2,"contracts":0,"documents":3,"contract_status":"ready"}},
            {"id":2,"at_ms":1_763_640_060_000u64,"kind":"started","via":"mcp","project":"alpha",
             "client":null,"outcome":"ok","duration_ms":1},
            {"id":1,"at_ms":1_763_640_001_000u64,"kind":"refused","via":"unknown","project":null,
             "client":null,"outcome":"Unauthorized","duration_ms":0}
        ]}))
        .unwrap();
        assert_eq!(page.events[0].client.as_deref(), Some("agy 1.2"));
        assert_eq!(page.last_read().unwrap().id, 3);
        let m = crate::Model::loading();
        assert_eq!(
            m.activity_summary(&page.events[0]),
            "Read context: 2 preferences, 0 contracts, 3 documents"
        );
        assert_eq!(m.activity_who(&page.events[0]), "Other agent · agy 1.2");
        assert_eq!(m.activity_who(&page.events[1]), "MCP client");
        assert!(m.activity_summary(&page.events[2]).contains("refused"));
        assert_eq!(clock(page.events[0].at_ms), "12:01:01 UTC");
        assert_eq!(date_time(1_763_640_000_000), "2025-11-20 12:00 UTC");
        assert!(Page::parse(json!({"events":"x"})).is_err());
    }

    #[test]
    fn outcomes_read_as_codes_and_only_exceptions_are_marked() {
        let page = Page::parse(json!({"daemon_started_ms":0,"events":[
            {"id":2,"at_ms":0,"kind":"session","via":"mcp","project":"alpha","client":null,
             "outcome":"InvalidWorkState { field: \"conversation_id\", reason: \"x\" }","duration_ms":0},
            {"id":1,"at_ms":0,"kind":"context","via":"mcp","project":"alpha","client":null,
             "outcome":"ok","duration_ms":0}
        ]}))
        .unwrap();
        assert_eq!(page.events[0].outcome, "InvalidWorkState");
        let m = crate::Model::fixture();
        assert_eq!(
            m.activity_outcome(&page.events[0]),
            Some(("Invalid request".to_owned(), Tone::Warning))
        );
        assert_eq!(m.activity_outcome(&page.events[1]), None);
    }

    #[test]
    fn a_memory_call_is_named_as_such() {
        let page = Page::parse(json!({"daemon_started_ms":0,"events":[
            {"id":2,"at_ms":0,"kind":"memory","via":"mcp","project":"alpha","client":null,
             "outcome":"ok","duration_ms":0},
            {"id":1,"at_ms":0,"kind":"memory","via":"mcp","project":"alpha","client":null,
             "outcome":"NotFound","duration_ms":0}
        ]}))
        .unwrap();
        let m = crate::Model::fixture();
        assert_eq!(m.activity_summary(&page.events[0]), "Used project memory");
        assert_eq!(
            m.activity_summary(&page.events[1]),
            "Project memory request failed"
        );
    }

    #[test]
    fn binding_counts_group_started_sessions_by_harness_and_source() {
        let event = |id, client, source| {
            json!({"id":id,"at_ms":id,"kind":"started","via":"mcp","project":"alpha",
                "client":client,"outcome":"ok","duration_ms":1,"binding_source":source})
        };
        let page = Page::parse(json!({"daemon_started_ms":0,"events":[
            event(6, "claude-code 2.1", Some("cwd")),
            event(5, "claude-code 2.1", Some("roots")),
            event(4, "claude-code 2.1", Some("roots")),
            event(3, "codex-mcp-client 1.0", Some("config")),
            event(2, "unknown-client 1.0", Some("roots")),
            event(1, "claude-code 2.1", None)
        ]}))
        .unwrap();
        let counts = page.binding_counts();
        assert_eq!(counts.len(), 2);
        assert_eq!(counts[0].agent.unwrap().name, "claude");
        assert_eq!(
            (counts[0].roots, counts[0].cwd, counts[0].config),
            (2, 1, 0)
        );
        assert_eq!(counts[1].agent.unwrap().name, "codex");
        assert_eq!(
            (counts[1].roots, counts[1].cwd, counts[1].config),
            (0, 0, 1)
        );
        assert!(page.events[3].client.is_some());
    }
}
