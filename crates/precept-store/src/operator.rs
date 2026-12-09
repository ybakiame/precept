//! Exact operator reads, with metadata/content/revision in one verified snapshot.
use crate::{Error, Result, SqliteStore};
use precept_core::operator::*;
use rusqlite::OptionalExtension;

/// One column list for every exact preference read, including review provenance.
const PREFERENCE_COLUMNS: &str = "id,project,pref_key,value,tags,status,revision,origin,proposal_digest,created_at,updated_at,scope,applies_to,priority,enforcement,enabled,agent_confirmed_by,agent_confirmed_session,agent_confirmed_at,agent_confirmed_switch";

fn malformed(index: usize, column: &str) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(index, column.to_owned(), rusqlite::types::Type::Text)
}
fn hex_digest(row: &rusqlite::Row<'_>, index: usize, column: &str) -> rusqlite::Result<String> {
    let blob: Vec<u8> = row.get(index)?;
    let bytes: [u8; 32] = blob.try_into().map_err(|_| malformed(index, column))?;
    Ok(digest_hex(&bytes))
}
fn preference(row: &rusqlite::Row<'_>) -> rusqlite::Result<PreferenceRecord> {
    let project: Option<String> = row.get(1)?;
    let origin: String = row.get(7)?;
    let tags: String = row.get(4)?;
    let kind: String = row.get(11)?;
    let scope = match (kind.as_str(), project) {
        ("global", None) => Scope::Global,
        ("project", Some(name)) => Scope::Project { name },
        _ => return Err(malformed(11, "scope")),
    };
    let applies: String = row.get(12)?;
    let enforcement: String = row.get(14)?;
    let rule = crate::profile::stored_rule(&applies, row.get(13)?, &enforcement)
        .ok_or_else(|| malformed(12, "applies_to"))?;
    let enabled: i64 = row.get(15)?;
    let ac_by: Option<String> = row.get(16)?;
    let ac_session: Option<String> = row.get(17)?;
    let ac_at: Option<String> = row.get(18)?;
    let ac_switch: Option<String> = row.get(19)?;
    let agent_confirmation = match (ac_by, ac_at, ac_switch) {
        (None, None, None) if ac_session.is_none() => None,
        (Some(agent), Some(confirmed_at), Some(raw_switch)) => {
            let switch = AgentMaintainSwitch::parse(&raw_switch)
                .ok_or_else(|| malformed(19, "agent_confirmed_switch"))?;
            Some(AgentConfirmation {
                agent,
                session: ac_session,
                confirmed_at,
                switch,
            })
        }
        _ => return Err(malformed(19, "agent_confirmed_switch")),
    };
    Ok(PreferenceRecord {
        id: row.get(0)?,
        scope,
        rule,
        enabled: enabled == 1,
        key: row.get(2)?,
        value: row.get(3)?,
        tags: crate::profile::stored_tags(&tags).ok_or_else(|| malformed(4, "tags"))?,
        status: row.get(5)?,
        revision: row.get(6)?,
        origin: Origin::parse(&origin).ok_or_else(|| malformed(7, "origin"))?,
        proposal_digest: hex_digest(row, 8, "proposal_digest")?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
        agent_confirmation,
    })
}
fn decision(row: &rusqlite::Row<'_>) -> rusqlite::Result<ReviewDecisionRecord> {
    let action: String = row.get(1)?;
    let channel: String = row.get(6)?;
    Ok(ReviewDecisionRecord {
        preference_id: row.get(0)?,
        action: serde_json::from_value(serde_json::Value::String(action))
            .map_err(|_| malformed(1, "action"))?,
        from_revision: row.get(2)?,
        to_revision: row.get(3)?,
        proposal_digest: hex_digest(row, 4, "proposal_digest")?,
        receipt_commit_sequence: row.get(5)?,
        channel: serde_json::from_value(serde_json::Value::String(channel))
            .map_err(|_| malformed(6, "channel"))?,
        decided_at: row.get(7)?,
        note: row.get(8)?,
        replaced_by: row.get(9)?,
    })
}
/// Exact scope admission shared by every operator read; never a union of scopes.
fn scoped<'a>(store: &SqliteStore, scope: &'a Scope) -> Result<(&'static str, Option<&'a str>)> {
    match scope {
        Scope::Global => Ok(("global", None)),
        Scope::Project { name } if crate::profile::name_valid(name) => {
            super::project_record(&store.db, name)?;
            Ok((scope.kind(), Some(name.as_str())))
        }
        _ => Err(Error::InvalidRecord),
    }
}
impl SqliteStore {
    /// Total number of stored preference rows across all scopes and statuses.
    pub fn preference_count(&self) -> Result<u64> {
        self.snapshot(|_| {
            let count: i64 = self
                .db
                .query_row("SELECT COUNT(*) FROM preferences", [], |row| row.get(0))
                .map_err(|_| Error::ReadFailed)?;
            u64::try_from(count).map_err(|_| Error::InvalidRecord)
        })
    }
    pub fn operator_preferences(&self, scope: &Scope, after_id: i64) -> Result<PreferencePage> {
        if after_id < 0 {
            return Err(Error::InvalidRecord);
        }
        self.snapshot(|metadata| {
            let (kind, project) = scoped(self, scope)?;
            let mut stmt = self.db.prepare(&format!("SELECT {PREFERENCE_COLUMNS} FROM preferences WHERE scope=?1 AND project IS ?2 AND id>?3 ORDER BY id LIMIT 13")).map_err(|_|Error::ReadFailed)?;
            let mut records = stmt.query_map((kind, project, after_id), preference)
                .map_err(|_|Error::ReadFailed)?.collect::<std::result::Result<Vec<_>,_>>()
                .map_err(|_|Error::InvalidRecord)?;
            let next_after_id = (records.len() > 12).then(|| records[11].id);
            records.truncate(12);
            Ok(PreferencePage { binding: metadata.binding, records, next_after_id })
        })
    }
    pub fn operator_preference(&self, scope: &Scope, id: i64) -> Result<PreferencePreview> {
        if id <= 0 {
            return Err(Error::InvalidRecord);
        }
        self.snapshot(|metadata| {
            let (kind, project) = scoped(self, scope)?;
            let record = self.db.query_row(&format!("SELECT {PREFERENCE_COLUMNS} FROM preferences WHERE scope=?1 AND project IS ?2 AND id=?3"), (kind,project,id), preference)
                .optional().map_err(|_|Error::ReadFailed)?.ok_or(Error::PreferenceNotFound)?;
            Ok(PreferencePreview { binding:metadata.binding,record })
        })
    }
    /// Pending review only. Paging is not a snapshot; the watermark discloses drift.
    pub fn operator_review_queue(&self, scope: &Scope, after_id: i64) -> Result<ReviewQueue> {
        if after_id < 0 {
            return Err(Error::InvalidRecord);
        }
        self.snapshot(|metadata| {
            let (kind, project) = scoped(self, scope)?;
            let mut stmt = self.db.prepare(&format!("SELECT {PREFERENCE_COLUMNS} FROM preferences WHERE scope=?1 AND project IS ?2 AND status='suggested' AND id>?3 ORDER BY id LIMIT 13")).map_err(|_|Error::ReadFailed)?;
            let mut records = stmt.query_map((kind, project, after_id), preference)
                .map_err(|_|Error::ReadFailed)?.collect::<std::result::Result<Vec<_>,_>>()
                .map_err(|_|Error::InvalidRecord)?;
            let next_after_id = (records.len() > 12).then(|| records[11].id);
            records.truncate(12);
            Ok(ReviewQueue { binding: metadata.binding, commit_sequence: metadata.commit_sequence, records, next_after_id })
        })
    }
    /// How many records of the scope are suggested, and how many active
    /// confirmed records were added by agents under an enabled maintain switch.
    pub fn operator_review_count(&self, scope: &Scope) -> Result<ReviewCount> {
        self.snapshot(|metadata| {
            let (kind, project) = scoped(self, scope)?;
            let suggested: i64 = self
                .db
                .query_row(
                    "SELECT COUNT(*) FROM preferences WHERE scope=?1 AND project IS ?2 AND status='suggested'",
                    (kind, project),
                    |row| row.get(0),
                )
                .map_err(|_| Error::ReadFailed)?;
            let agent_confirmed: i64 = self
                .db
                .query_row(
                    "SELECT COUNT(*) FROM preferences WHERE scope=?1 AND project IS ?2 AND status='confirmed' AND agent_confirmed_switch IS NOT NULL",
                    (kind, project),
                    |row| row.get(0),
                )
                .map_err(|_| Error::ReadFailed)?;
            Ok(ReviewCount {
                binding: metadata.binding,
                commit_sequence: metadata.commit_sequence,
                suggested,
                agent_confirmed,
            })
        })
    }
    /// Active confirmed rules in `scope` that were directly confirmed under an
    /// "Agents maintain ..." switch, newest first for Review visibility and
    /// one-action revoke.
    pub fn operator_agent_confirmed(&self, scope: &Scope, after_id: i64) -> Result<PreferencePage> {
        if after_id < 0 {
            return Err(Error::InvalidRecord);
        }
        self.snapshot(|metadata| {
            let (kind, project) = scoped(self, scope)?;
            let mut stmt = self
                .db
                .prepare(&format!(
                    "SELECT {PREFERENCE_COLUMNS} FROM preferences WHERE scope=?1 AND project IS ?2 AND status='confirmed' AND agent_confirmed_switch IS NOT NULL AND (?3=0 OR id<?3) ORDER BY id DESC LIMIT 13"
                ))
                .map_err(|_| Error::ReadFailed)?;
            let mut records = stmt
                .query_map((kind, project, after_id), preference)
                .map_err(|_| Error::ReadFailed)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| Error::InvalidRecord)?;
            let next_after_id = (records.len() > 12).then(|| records[11].id);
            records.truncate(12);
            Ok(PreferencePage {
                binding: metadata.binding,
                records,
                next_after_id,
            })
        })
    }
    /// Active confirmed agent-maintained rule counts across personal scope and
    /// each project.
    pub fn agent_maintained_counts(
        &self,
    ) -> Result<(u64, std::collections::BTreeMap<String, u64>)> {
        self.snapshot(|_| {
            let mut stmt = self
                .db
                .prepare(
                    "SELECT scope, project, COUNT(*) FROM preferences WHERE status='confirmed' AND agent_confirmed_switch IS NOT NULL GROUP BY scope, project",
                )
                .map_err(|_| Error::ReadFailed)?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, Option<String>>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                })
                .map_err(|_| Error::ReadFailed)?;
            let mut personal = 0u64;
            let mut projects = std::collections::BTreeMap::new();
            for row in rows {
                let (scope, project, count) = row.map_err(|_| Error::InvalidRecord)?;
                let count = u64::try_from(count).map_err(|_| Error::InvalidRecord)?;
                match (scope.as_str(), project) {
                    ("global", None) => personal = count,
                    ("project", Some(name)) => {
                        projects.insert(name, count);
                    }
                    _ => return Err(Error::InvalidRecord),
                }
            }
            Ok((personal, projects))
        })
    }
    /// Before an agent's suggestion: whether the scope already holds this exact
    /// key and value (suggested or confirmed), and how many agent suggestions
    /// of the scope still wait for review.
    pub fn agent_suggestion_state(
        &self,
        scope: &Scope,
        key: &str,
        value: &str,
    ) -> Result<(bool, i64)> {
        self.snapshot(|_| {
            let (kind, project) = scoped(self, scope)?;
            let duplicate: i64 = self
                .db
                .query_row(
                    "SELECT COUNT(*) FROM preferences WHERE scope=?1 AND project IS ?2 AND pref_key=?3 AND value=?4 AND status IN ('suggested','confirmed')",
                    (kind, project, key, value),
                    |row| row.get(0),
                )
                .map_err(|_| Error::ReadFailed)?;
            let pending: i64 = self
                .db
                .query_row(
                    "SELECT COUNT(*) FROM preferences WHERE scope=?1 AND project IS ?2 AND status='suggested' AND origin='agent'",
                    (kind, project),
                    |row| row.get(0),
                )
                .map_err(|_| Error::ReadFailed)?;
            Ok((duplicate > 0, pending))
        })
    }
    /// Exact record, bounded recent history and the projected peer-demotion set.
    /// The authoritative demotion set is still computed inside the write transaction.
    pub fn operator_review_inspect(&self, scope: &Scope, id: i64) -> Result<ReviewInspect> {
        if id <= 0 {
            return Err(Error::InvalidRecord);
        }
        self.snapshot(|metadata| {
            let (kind, project) = scoped(self, scope)?;
            let record = self.db.query_row(&format!("SELECT {PREFERENCE_COLUMNS} FROM preferences WHERE scope=?1 AND project IS ?2 AND id=?3"), (kind,project,id), preference)
                .optional().map_err(|_|Error::ReadFailed)?.ok_or(Error::PreferenceNotFound)?;
            let mut stmt = self.db.prepare("SELECT preference_id,action,from_revision,to_revision,proposal_digest,receipt_commit_sequence,channel,decided_at,note,replaced_by FROM acp_review_decisions WHERE scope=?1 AND project IS ?2 AND preference_id=?3 ORDER BY id DESC LIMIT 8").map_err(|_|Error::ReadFailed)?;
            let decisions = stmt.query_map((kind, project, id), decision)
                .map_err(|_|Error::ReadFailed)?.collect::<std::result::Result<Vec<_>,_>>()
                .map_err(|_|Error::InvalidRecord)?;
            let mut stmt = self.db.prepare("SELECT id,revision FROM preferences WHERE scope=?1 AND project IS ?2 AND status='confirmed' AND pref_key=?3 AND id<>?4 ORDER BY id LIMIT 12").map_err(|_|Error::ReadFailed)?;
            let peer_demotions = stmt.query_map((kind, project, record.key.as_str(), id), |row| {
                Ok(PeerDemotion { id: row.get(0)?, revision: row.get(1)? })
            }).map_err(|_|Error::ReadFailed)?.collect::<std::result::Result<Vec<_>,_>>()
                .map_err(|_|Error::InvalidRecord)?;
            let peer_demotion_total: i64 = self.db.query_row("SELECT COUNT(*) FROM preferences WHERE scope=?1 AND project IS ?2 AND status='confirmed' AND pref_key=?3 AND id<>?4", (kind, project, record.key.as_str(), id), |row| row.get(0))
                .map_err(|_|Error::ReadFailed)?;
            let related_total: i64 = self.db.query_row(
                "SELECT COUNT(*) FROM preferences WHERE scope=?1 AND project IS ?2 AND status IN ('suggested','confirmed') AND id<>?3 AND (pref_key=?4 OR value=?5)",
                (kind, project, id, record.key.as_str(), record.value.as_str()),
                |row| row.get(0),
            ).map_err(|_|Error::ReadFailed)?;
            let mut stmt = self.db.prepare(&format!(
                "SELECT {PREFERENCE_COLUMNS} FROM preferences WHERE scope=?1 AND project IS ?2 AND status IN ('suggested','confirmed') AND id<>?3 AND (pref_key=?4 OR value=?5) ORDER BY CASE WHEN pref_key=?4 AND value=?5 AND tags=?6 AND applies_to=?7 AND priority=?8 AND enforcement=?9 THEN 0 WHEN pref_key=?4 THEN 1 ELSE 2 END, id LIMIT 12"
            )).map_err(|_|Error::ReadFailed)?;
            let related: Vec<ReviewRelated> = stmt.query_map((
                kind,
                project,
                id,
                record.key.as_str(),
                record.value.as_str(),
                precept_core::operator::tags_json(&record.tags),
                record.rule.applies_to.json(),
                record.rule.priority,
                record.rule.enforcement.as_str(),
            ), preference)
                .map_err(|_|Error::ReadFailed)?
                .collect::<std::result::Result<Vec<_>,_>>()
                .map_err(|_|Error::InvalidRecord)?
                .into_iter()
                .map(|other| {
                    let relation = if other.key == record.key
                        && other.value == record.value
                        && other.tags == record.tags
                        && other.rule == record.rule
                    {
                        ReviewRelation::Duplicate
                    } else if other.key == record.key {
                        ReviewRelation::SameKey
                    } else {
                        ReviewRelation::SameValue
                    };
                    ReviewRelated { id: other.id, revision: other.revision, key: other.key, relation }
                })
                .collect();
            Ok(ReviewInspect { binding: metadata.binding, commit_sequence: metadata.commit_sequence, record, decisions, peer_demotions, peer_demotion_total, related, related_total, evidence: None })
        })
    }
}
