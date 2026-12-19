//! Operator-only decision browsing, separate from the text-free Task index.
use super::{sanitize, valid_id};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Relation {
    Same,
    Different,
    Unknown,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Entry {
    pub session_id: String,
    pub rev: u64,
    pub decision_id: String,
    pub goal: String,
    pub text: String,
    pub reason: Option<String>,
    pub at_ms: u64,
    pub head: Option<String>,
    pub revision_relation: Relation,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Page {
    version: u64,
    level: String,
    project: String,
    pub total: usize,
    pub excluded_revisions: usize,
    pub decisions: Vec<Entry>,
    next_cursor: Option<String>,
}

impl Page {
    fn parse(value: Value, project: &str, offset: usize, all: bool) -> Result<Self, &'static str> {
        let mut page: Self = serde_json::from_value(value).map_err(|_| "Unavailable")?;
        let end = offset + page.decisions.len();
        if page.version != 1
            || page.level != "reported"
            || page.project != project
            || page.decisions.len() > 5
            || end > page.total
            || (offset > 0 && page.decisions.is_empty())
            || page.next_cursor.is_some() != (end < page.total)
            || page
                .next_cursor
                .as_ref()
                .is_some_and(|c| c.is_empty() || c.len() > 96 || page.decisions.len() != 5)
        {
            return Err("Unavailable");
        }
        for entry in &mut page.decisions {
            if !valid_id(&entry.session_id)
                || !valid_id(&entry.decision_id)
                || (!all && entry.revision_relation != Relation::Same)
                || entry.head.as_ref().is_some_and(|h| {
                    !matches!(h.len(), 40 | 64) || !h.bytes().all(|b| b.is_ascii_hexdigit())
                })
            {
                return Err("Unavailable");
            }
            entry.goal = sanitize(&entry.goal, 500);
            entry.text = sanitize(&entry.text, 200);
            entry.reason = entry.reason.as_deref().map(|r| sanitize(r, 200));
        }
        Ok(page)
    }
}

#[derive(Clone, Copy)]
pub enum Move {
    First,
    Next,
    Previous,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub visible: bool,
    pub query: String,
    pub all: bool,
    pub page: Option<Page>,
    pub error: Option<String>,
    pub busy: bool,
    sequence: u64,
    cursors: Vec<String>,
}

impl History {
    pub fn clear(&mut self) {
        *self = Self {
            sequence: self.sequence.wrapping_add(1),
            ..Self::default()
        };
    }
    pub fn edit(&mut self, query: &str) {
        if self.query == query {
            return;
        }
        self.query = query.chars().take(121).collect();
        self.sequence = self.sequence.wrapping_add(1);
        self.busy = false;
        self.page = None;
        self.cursors.clear();
        self.error = None;
    }
    pub fn offset(&self) -> usize {
        self.cursors.len() * 5
    }
    pub fn has_next(&self) -> bool {
        self.page.as_ref().is_some_and(|p| p.next_cursor.is_some())
    }
    pub fn begin(&mut self, project: &str, direction: Move) -> Option<(u64, Value)> {
        if !self.visible {
            return None;
        }
        match direction {
            Move::First => self.cursors.clear(),
            Move::Next => self.cursors.push(self.page.as_ref()?.next_cursor.clone()?),
            Move::Previous => {
                self.cursors.pop()?;
            }
        }
        self.sequence = self.sequence.wrapping_add(1);
        self.page = None;
        self.error = None;
        self.busy = true;
        let mut params = json!({"project":project,"all_revisions":self.all});
        if !self.query.trim().is_empty() {
            params["query"] = self.query.trim().into()
        }
        if let Some(cursor) = self.cursors.last() {
            params["cursor"] = cursor.clone().into()
        }
        Some((self.sequence, params))
    }
    pub fn finish(&mut self, project: &str, sequence: u64, reply: Result<Value, &'static str>) {
        if !self.busy || self.sequence != sequence {
            return;
        }
        self.busy = false;
        match reply.and_then(|v| Page::parse(v, project, self.offset(), self.all)) {
            Ok(page) => self.page = Some(page),
            Err(code) => {
                self.cursors.clear();
                self.error = Some(code.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply() -> Value {
        json!({"version":1,"level":"reported","project":"alpha","total":1,
        "excluded_revisions":2,"next_cursor":null,"decisions":[{
            "session_id":"abc123","rev":2,"decision_id":"d1","goal":"Review",
            "text":"Use\nthis","reason":"Keep\u{202e} ordering","at_ms":1,
            "head":"a".repeat(40),"revision_relation":"same"
        }]})
    }

    #[test]
    fn changing_query_or_project_discounts_late_replies() {
        let mut history = History {
            visible: true,
            ..Default::default()
        };
        let (old, request) = history.begin("alpha", Move::First).unwrap();
        assert!(request.get("query").is_none());
        history.edit("  review ");
        let (new, request) = history.begin("alpha", Move::First).unwrap();
        assert_eq!(request["query"], "review");
        history.finish("alpha", old, Ok(reply()));
        assert!(history.busy && history.page.is_none());
        history.finish("alpha", new, Ok(reply()));
        let row = &history.page.as_ref().unwrap().decisions[0];
        assert_eq!(row.text, "Usethis");
        assert_eq!(row.reason.as_deref(), Some("Keep ordering"));
        let (pending, _) = history.begin("alpha", Move::First).unwrap();
        history.clear();
        history.visible = true;
        let (current, _) = history.begin("beta", Move::First).unwrap();
        history.finish("alpha", pending, Ok(reply()));
        assert!(history.busy && history.query.is_empty() && history.page.is_none());
        history.finish("beta", current, Ok(reply()));
        assert_eq!(history.error.as_deref(), Some("Unavailable"));
    }

    #[test]
    fn only_complete_pages_can_continue_and_conflicts_require_restart() {
        let mut h = History {
            visible: true,
            ..Default::default()
        };
        let mut v = reply();
        v["next_cursor"] = json!("token");
        v["total"] = json!(6);
        assert!(Page::parse(v.clone(), "alpha", 0, false).is_err());
        v["decisions"] = json!(vec![v["decisions"][0].clone(); 5]);
        let (seq, _) = h.begin("alpha", Move::First).unwrap();
        h.finish("alpha", seq, Ok(v));
        let (seq, request) = h.begin("alpha", Move::Next).unwrap();
        assert_eq!(request["cursor"], "token");
        h.finish("alpha", seq, Err("Conflict"));
        assert_eq!(h.error.as_deref(), Some("Conflict"));
        assert_eq!(h.offset(), 0);
        assert!(!h.has_next() && h.page.is_none());
        let mut wrong = reply();
        wrong["decisions"][0]["revision_relation"] = json!("different");
        assert!(Page::parse(wrong.clone(), "alpha", 0, false).is_err());
        assert!(Page::parse(wrong, "alpha", 0, true).is_ok());
    }
}
