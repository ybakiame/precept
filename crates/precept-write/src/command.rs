//! Typed synthetic requests; these DTOs convey no operator authorization.
use crate::{Error, Result};
use serde::{Deserialize, Serialize};

pub use precept_core::operator::{Command, Expected, Scope};
pub use precept_store::profile::{Binding, Receipt, RecordVersion};
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u32,
    pub binding: Binding,
    pub operation_id: String,
    pub command: Command,
}
// Never derive Debug for content-bearing requests or their command/scope fields.
impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Request(redacted)")
    }
}
impl Request {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        Self::from_json_bounded(bytes, 128 * 1024)
    }

    pub fn from_sync_json(bytes: &[u8]) -> Result<Self> {
        const MAX_SYNC_COMMAND: usize = 768 * 1024;
        if bytes.len() > MAX_SYNC_COMMAND {
            return Err(Error::InvalidCommand);
        }
        #[derive(Deserialize)]
        struct CommandOnly {
            command: Command,
        }
        let outer: CommandOnly =
            serde_json::from_slice(bytes).map_err(|_| Error::InvalidCommand)?;
        if !matches!(outer.command, Command::ApplyPersonalSync { .. }) {
            return Err(Error::InvalidCommand);
        }
        Self::from_json_bounded(bytes, MAX_SYNC_COMMAND)
    }

    fn from_json_bounded(bytes: &[u8], max: usize) -> Result<Self> {
        if bytes.len() > max {
            return Err(Error::InvalidCommand);
        }
        let request: Self = serde_json::from_slice(bytes).map_err(|_| Error::InvalidCommand)?;
        request.validate()?;
        Ok(request)
    }
    pub(crate) fn validate(&self) -> Result<()> {
        fn hex(s: &str) -> bool {
            s.len() == 32
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        // Canonical lowercase SHA-256 hex; the writer byte-compares it later.
        fn digest(s: &str) -> bool {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        }
        if self.version != 2
            || !hex(&self.binding.profile_id)
            || !hex(&self.binding.generation)
            || self.binding.owner_epoch < 0
            || self.operation_id.is_empty()
            || self.operation_id.len() > 64
            || !self
                .operation_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        {
            return Err(Error::InvalidCommand);
        }
        let (expected, scope) = match &self.command {
            Command::RegisterProject {
                name,
                root,
                expected,
            } => {
                if !name_valid(name)
                    || !std::path::Path::new(root).is_absolute()
                    || root.contains('\0')
                    || *expected != Expected::Absent
                {
                    return Err(Error::InvalidCommand);
                }
                (expected, None)
            }
            Command::RelocateProject {
                name,
                root,
                expected,
            } => {
                if !name_valid(name)
                    || !std::path::Path::new(root).is_absolute()
                    || root.contains('\0')
                    || !matches!(expected, Expected::Revision(_))
                {
                    return Err(Error::InvalidCommand);
                }
                (expected, None)
            }
            Command::SuggestPreference {
                scope,
                key,
                value,
                tags,
                rule,
                expected,
                // origin is a closed serde enum; no additional domain check.
                ..
            } => {
                // Tags arrive canonical; the writer never rewrites a proposal.
                if !text(key, 120, true)
                    || !text(value, 4096, true)
                    || !precept_core::operator::tags_canonical(tags)
                    || !rule.valid()
                    || *expected != Expected::Absent
                {
                    return Err(Error::InvalidCommand);
                }
                (expected, Some(scope))
            }
            Command::AgentConfirmPreference {
                scope,
                key,
                value,
                tags,
                rule,
                agent,
                session,
                switch,
            } => {
                use precept_core::operator::{AgentMaintainSwitch, Enforcement};
                let scope_ok = matches!(
                    (scope, switch),
                    (
                        Scope::Project { .. },
                        AgentMaintainSwitch::ProjectConventions
                    ) | (Scope::Global, AgentMaintainSwitch::PersonalPreferences)
                );
                let agent_ok = !agent.is_empty()
                    && agent.trim() == agent
                    && agent.chars().count() <= 64
                    && !agent.chars().any(char::is_control);
                let session_ok = session.as_deref().is_none_or(|s| {
                    !s.is_empty()
                        && s.len() <= 32
                        && s.bytes()
                            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                });
                if !scope_ok
                    || !text(key, 120, true)
                    || !text(value, 4096, true)
                    || !precept_core::operator::tags_canonical(tags)
                    || !rule.valid()
                    || rule.enforcement != Enforcement::Advisory
                    || !agent_ok
                    || !session_ok
                {
                    return Err(Error::InvalidCommand);
                }
                (&Expected::Absent, Some(scope))
            }
            Command::AuthorPreference {
                scope,
                key,
                value,
                tags,
                rule,
                channel,
                ..
            } => {
                if *channel == precept_core::operator::Channel::Agent
                    || !text(key, 120, true)
                    || !text(value, 4096, true)
                    || !precept_core::operator::tags_canonical(tags)
                    || !rule.valid()
                {
                    return Err(Error::InvalidCommand);
                }
                (&Expected::Absent, Some(scope))
            }
            Command::SetPreferenceEnabled {
                id,
                scope,
                channel,
                expected,
                ..
            } => {
                if *channel == precept_core::operator::Channel::Agent
                    || *id <= 0
                    || !matches!(expected, Expected::Revision(n) if *n>0)
                {
                    return Err(Error::InvalidCommand);
                }
                (expected, Some(scope))
            }
            Command::ConfirmPreference {
                id,
                scope,
                proposal_digest,
                channel,
                expected,
                ..
            }
            | Command::RejectPreference {
                id,
                scope,
                proposal_digest,
                channel,
                expected,
                ..
            }
            | Command::DeprecatePreference {
                id,
                scope,
                proposal_digest,
                channel,
                expected,
                ..
            }
            | Command::DeletePreference {
                id,
                scope,
                proposal_digest,
                channel,
                expected,
            } => {
                if *channel == precept_core::operator::Channel::Agent
                    || *id <= 0
                    || !digest(proposal_digest)
                    || !matches!(expected, Expected::Revision(n) if *n>0)
                {
                    return Err(Error::InvalidCommand);
                }
                (expected, Some(scope))
            }
            Command::RevisePreference {
                id,
                scope,
                proposal_digest,
                key,
                value,
                tags,
                rule,
                channel,
                expected,
                ..
            } => {
                if *channel == precept_core::operator::Channel::Agent
                    || *id <= 0
                    || !digest(proposal_digest)
                    || !matches!(expected, Expected::Revision(n) if *n>0)
                    || !text(key, 120, true)
                    || !text(value, 4096, true)
                    || !precept_core::operator::tags_canonical(tags)
                    || !rule.valid()
                {
                    return Err(Error::InvalidCommand);
                }
                (expected, Some(scope))
            }
            Command::ImportBatch { items, channel, .. } => {
                let mut keys = std::collections::BTreeSet::new();
                if *channel == precept_core::operator::Channel::Agent
                    || items.is_empty()
                    || items.len() > precept_core::operator::MAX_BATCH
                    || items.iter().any(|i| {
                        !text(&i.key, 120, true)
                            || !text(&i.value, 4096, true)
                            || !precept_core::operator::tags_canonical(&i.tags)
                            || !i.rule.valid()
                            || matches!(&i.scope, Scope::Project { name } if !name_valid(name))
                            || !keys.insert((i.scope.kind(), i.scope.project(), i.key.as_str()))
                    })
                {
                    return Err(Error::InvalidCommand);
                }
                (&Expected::Absent, Some(&items[0].scope))
            }
            Command::DecideBatch { items, channel, .. } => {
                let mut ids = std::collections::BTreeSet::new();
                if *channel == precept_core::operator::Channel::Agent
                    || items.is_empty()
                    || items.len() > precept_core::operator::MAX_BATCH
                    || items.iter().any(|i| {
                        i.id <= 0
                            || !ids.insert(i.id)
                            || !digest(&i.proposal_digest)
                            || !matches!(i.expected, Expected::Revision(n) if n > 0)
                            || matches!(&i.scope, Scope::Project { name } if !name_valid(name))
                    })
                {
                    return Err(Error::InvalidCommand);
                }
                (&items[0].expected, Some(&items[0].scope))
            }
            Command::ApplyPersonalSync {
                bundle_id,
                bundle_digest,
                device_id,
                expected_commit,
                channel,
                changes,
            } => {
                let mut keys = std::collections::BTreeSet::new();
                if *channel == precept_core::operator::Channel::Agent
                    || !hex(bundle_id)
                    || !digest(bundle_digest)
                    || !hex(device_id)
                    || *expected_commit < 0
                    || changes.is_empty()
                    || changes.len() > precept_core::operator::MAX_SYNC_ITEMS
                    || changes
                        .iter()
                        .any(|change| !change.valid() || !keys.insert(change.key.as_str()))
                {
                    return Err(Error::InvalidCommand);
                }
                (&Expected::Absent, None)
            }
        };
        if let Some(note) = self.command.note()
            && precept_core::operator::canonical_note(Some(note)) != Some(Some(note.to_owned()))
        {
            return Err(Error::InvalidCommand);
        }
        if matches!(expected, Expected::Revision(n) if *n<=0)
            || matches!(scope, Some(Scope::Project{name}) if !name_valid(name))
        {
            return Err(Error::InvalidCommand);
        }
        let max = if matches!(self.command, Command::ApplyPersonalSync { .. }) {
            768 * 1024
        } else {
            128 * 1024
        };
        if serde_json::to_vec(self)
            .map_err(|_| Error::InvalidCommand)?
            .len()
            > max
        {
            return Err(Error::InvalidCommand);
        }
        Ok(())
    }
}
use precept_store::profile::{name_valid, text};
