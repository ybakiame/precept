use super::*;
use precept_write::Command;

impl Profiles {
    /// A confirmed record of `scope` an agent of `project` may propose an
    /// update to (its own project, or personal).
    pub fn confirmed_record(
        &self,
        project: &str,
        scope: &Scope,
        id: i64,
    ) -> Result<precept_core::operator::PreferenceRecord> {
        let s = self.state.lock().unwrap();
        match scope {
            Scope::Global => {}
            Scope::Project { name } if name == project => {}
            _ => return Err(Error::ScopeMismatch),
        }
        if !s.switches.proposers.contains(project) || !s.roots.contains_key(project) {
            return Err(Error::Unauthorized);
        }
        let reader = s
            .selected
            .as_ref()
            .ok_or(Error::Unavailable)?
            .reader()
            .map_err(storage_error)?;
        let record = reader
            .operator_preference(scope, id)
            .map_err(|e| match e {
                precept_store::Error::PreferenceNotFound => Error::NotFound,
                _ => Error::Unavailable,
            })?
            .record;
        if record.status != "confirmed" {
            return Err(Error::NotFound);
        }
        Ok(record)
    }
    /// An agent of `project` submits a rule via `suggest_rule` (or an internal
    /// memory promotion with `allow_auto_confirm = false`).
    ///
    /// When `allow_auto_confirm` is true and the operator enabled the matching
    /// "Agents maintain ..." switch for `scope`, a new advisory rule (not a
    /// replacement and not overwriting an existing confirmed key) is created
    /// confirmed with full provenance. Otherwise it lands as `suggested`.
    #[allow(clippy::too_many_arguments)]
    pub fn agent_suggest(
        &self,
        project: &str,
        scope: Scope,
        key: String,
        value: String,
        tags: Vec<String>,
        rule: precept_core::operator::RuleOptions,
        allow_auto_confirm: bool,
        agent: String,
        session: Option<String>,
        is_replace: bool,
    ) -> Result<Value> {
        let s = self.state.lock().unwrap();
        if !s.switches.proposers.contains(project) || !s.roots.contains_key(project) {
            return Err(Error::Unauthorized);
        }
        // Agents reach their own project or the personal scope.
        let maintain_switch = match &scope {
            Scope::Global => (allow_auto_confirm && s.switches.agent_maintain_personal)
                .then_some(precept_core::operator::AgentMaintainSwitch::PersonalPreferences),
            Scope::Project { name } if name == project => (allow_auto_confirm
                && s.switches.agent_maintain_projects.contains(project))
            .then_some(precept_core::operator::AgentMaintainSwitch::ProjectConventions),
            _ => return Err(Error::ScopeMismatch),
        };
        if value.trim().is_empty() || value.len() > MAX_AGENT_VALUE {
            return Err(Error::InvalidRequest);
        }
        // No Profile selected: nothing is queued anywhere.
        let owner = s.owner.as_ref().ok_or(Error::Unavailable)?;
        let reader = s
            .selected
            .as_ref()
            .ok_or(Error::Unavailable)?
            .reader()
            .map_err(storage_error)?;
        if let Some(switch) = maintain_switch {
            if is_replace || rule.enforcement != precept_core::operator::Enforcement::Advisory {
                return Err(Error::InvalidTransition);
            }
            let (duplicate, _) = reader
                .agent_suggestion_state(&scope, &key, &value)
                .map_err(|_| Error::Unavailable)?;
            if duplicate {
                return Err(Error::Conflict);
            }
            let request = precept_write::Request {
                version: 2,
                binding: owner.binding(),
                operation_id: precept_ipc::operator::operation_id()?,
                command: Command::AgentConfirmPreference {
                    scope,
                    key,
                    value,
                    tags,
                    rule,
                    agent,
                    session,
                    switch,
                },
            };
            let receipt = owner.execute(&request, &|| Ok(())).map_err(storage_error)?;
            let id = receipt
                .affected
                .first()
                .map(|a| a.record_id.clone())
                .unwrap_or_default();
            return Ok(json!({"status":"confirmed","id":id,"switch":switch.as_str()}));
        }
        let (duplicate, _) = reader
            .agent_suggestion_state(&scope, &key, &value)
            .map_err(|_| Error::Unavailable)?;
        if duplicate {
            return Err(Error::Conflict);
        }
        let request = precept_write::Request {
            version: 2,
            binding: owner.binding(),
            operation_id: precept_ipc::operator::operation_id()?,
            command: Command::SuggestPreference {
                scope,
                key,
                value,
                tags,
                origin: precept_core::operator::Origin::Agent,
                rule,
                expected: precept_write::Expected::Absent,
            },
        };
        let receipt = owner.execute(&request, &|| Ok(())).map_err(storage_error)?;
        let id = receipt
            .affected
            .first()
            .map(|a| a.record_id.clone())
            .unwrap_or_default();
        Ok(json!({"status":"suggested","id":id}))
    }
}
