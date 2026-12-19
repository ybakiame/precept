use super::model::{ConstraintState, Session, Task, present};
use crate::{Error, Value, decode, json};
use precept_core::git_head::LinkedWorktree;
use precept_core::operator::SessionCaps;
use precept_ipc::Access;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Get {
    id: String,
    #[serde(default, deserialize_with = "present")]
    #[allow(dead_code)]
    client: Option<String>,
}

pub fn handle(
    service: &crate::Service,
    authority: &precept_ipc::peer::Peer,
    method: &str,
    params: Value,
    checkout: Option<&LinkedWorktree>,
    diagnostics: &mut crate::diagnostics::Diagnostics,
) -> precept_ipc::Result<Value> {
    let Access::Agent { project } = authority.access() else {
        return Err(Error::Unauthorized);
    };
    if !service.profiles.can_propose(&project) {
        return Err(Error::Unauthorized);
    }
    let state = service.profiles.state_dir();
    let caps = service.profiles.session_caps();
    use crate::stamp::Stamp;
    match method {
        "session.get" => {
            let get: Get = decode(params)?;
            let session = service.sessions.get(state, &project, &get.id)?;
            Ok(view_in(service, &project, &session, checkout))
        }
        "session.start" => {
            let update: super::model::Update = decode(params)?;
            let include_context = update.include_context.unwrap_or(false);
            let selector = update.selector.clone();
            let conversation = update.conversation.clone();
            let stamp = Stamp::now_in(&service.profiles, &project, checkout);
            let attached = update.continues_session.as_deref().and_then(|old_id| {
                let old = service.sessions.get(state, &project, old_id).ok()?;
                (old.status == "open")
                    .then(|| attach(service, &project, old_id, old.started_ms, &stamp, checkout))
            });
            let session = service
                .sessions
                .start_with_caps(state, &project, update, stamp, attached, caps)?;
            let mut out = view_in(service, &project, &session, checkout);
            let task = service.sessions.task(state, &project, &session.task_id)?;
            out["task"] = task_view(&task);
            if include_context {
                out["context"] = service.query(
                    authority,
                    precept_ipc::Request {
                        api_version: precept_ipc::API_VERSION,
                        id: "session-start-context".into(),
                        method: "context.get".into(),
                        params: json!({
                            "compact": true,
                            "selector": selector,
                            "conversation": conversation,
                        }),
                    },
                    Some(&session.id),
                    checkout,
                    diagnostics,
                )?;
            }
            let mut work = session.goal.clone();
            for item in &session.items {
                work.push('\n');
                work.push_str(&item.text);
            }
            out["relevant_notes"] = service.memory.relevant(state, &project, &work);
            // A new session (not an explicit continuation): what it might
            // continue instead, so the agent chooses rather than duplicating work.
            if session.rev == 1
                && session.takeovers.is_empty()
                && session.continues_session.is_none()
            {
                let candidates: Vec<Value> = service
                    .sessions
                    .candidates(state, &project, &session.id)
                    .iter()
                    .map(|s| {
                        json!({"id":s.id,"status":s.status,"goal":s.goal,"agent":s.agent,
                            "updated_ms":s.updated_ms,"rev":s.rev})
                    })
                    .collect();
                if !candidates.is_empty() {
                    out["candidates"] = json!(candidates);
                }
            }
            Ok(out)
        }
        "session.update" | "session.close" => {
            let close = method == "session.close";
            let update: super::model::Update = decode(params)?;
            let claims = update.claims.as_ref().is_some_and(|c| !c.is_empty())
                || update.operations.as_ref().is_some_and(|ops| {
                    ops.iter()
                        .any(|o| matches!(o, super::model::Operation::Claim { .. }))
                });
            // A claimed check records the worktree it ran on.
            let stamp = if claims {
                Stamp::measured(&service.profiles, &project, checkout, diagnostics)
            } else {
                Stamp::now_in(&service.profiles, &project, checkout)
            };
            let started = if close {
                update
                    .id
                    .as_deref()
                    .and_then(|id| service.sessions.get(state, &project, id).ok())
                    .map_or(0, |s| s.started_ms)
            } else {
                0
            };
            let attached_id = update.id.clone().unwrap_or_default();
            let attached_project = project.clone();
            let attached_stamp = stamp.clone();
            let attached = move || {
                close.then(|| {
                    attach(
                        service,
                        &attached_project,
                        &attached_id,
                        started,
                        &attached_stamp,
                        checkout,
                    )
                })
            };
            let (session, changes, mut warnings) = service.sessions.update_detailed_with_caps(
                state,
                &project,
                update,
                close,
                stamp.clone(),
                attached,
                caps,
                diagnostics,
            )?;
            // Reuse the batch observation for the reply. A change-only
            // update still needs a fresh observation for earlier claims.
            let now = if session.claims.is_empty() {
                None
            } else if claims {
                Some(stamp)
            } else {
                Some(Stamp::measured(
                    &service.profiles,
                    &project,
                    checkout,
                    diagnostics,
                ))
            };
            if close {
                let others = service.sessions.list(state, &project).unwrap_or_default();
                Ok(view_at(&session, now.as_ref(), &others))
            } else {
                if let Some(now) = now {
                    warnings.extend(claim_warnings(&session, &now, &changes));
                }
                warnings.extend(cap_warnings_with_caps(&session, caps));
                let one_line = |line: String| line.split_whitespace().collect::<Vec<_>>().join(" ");
                Ok(json!({
                    "id": session.id,
                    "task_id": session.task_id,
                    "status": session.status,
                    "rev": session.rev,
                    "changes": changes.into_iter().map(one_line).collect::<Vec<_>>(),
                    "warnings": warnings.into_iter().map(one_line).collect::<Vec<_>>(),
                }))
            }
        }
        _ => Err(Error::Unsupported),
    }
}

/// What the daemon records itself when a session closes or is handed over:
/// observed requests, enforced gate denials during it, and the committed rule
/// checks evaluated now. Never taken from the agent.
fn attach(
    service: &crate::Service,
    project: &str,
    session: &str,
    started_ms: u64,
    stamp: &crate::stamp::Stamp,
    checkout: Option<&LinkedWorktree>,
) -> super::model::Attached {
    // A read that fails leaves its levels unknown, never empty.
    let mut unread = Vec::new();
    let (observed, enforced) = match service.evidence.session_summary(
        service.profiles.state_dir(),
        project,
        session,
        started_ms,
    ) {
        Ok(summary) => summary,
        Err(_) => {
            unread.push("evidence".to_owned());
            Default::default()
        }
    };
    let verified = match service.rule_checks_in(project, checkout) {
        Some(checks) => checks
            .into_iter()
            .map(|(rule, status, passed, total)| super::model::RuleCheck {
                rule,
                status,
                passed,
                total,
            })
            .collect(),
        None => {
            unread.push("rule_checks".to_owned());
            Vec::new()
        }
    };
    super::model::Attached {
        at_ms: crate::activity::now(),
        on: stamp.clone(),
        observed,
        enforced,
        verified,
        unread,
    }
}

pub(crate) fn task_view(task: &Task) -> Value {
    let mut out = serde_json::to_value(task).unwrap_or(Value::Null);
    if let Some(constraints) = out.get_mut("constraints").and_then(Value::as_array_mut) {
        for (constraint, value) in task.constraints.iter().zip(constraints.iter_mut()) {
            value["level"] = json!(
                if constraint.state == ConstraintState::SupportedByEvidence {
                    "verified"
                } else {
                    "reported"
                }
            );
        }
    }
    out
}

/// A session summary for context and briefings. The full record is read by ID.
pub(crate) fn context_summary(session: &Session, head: Option<&str>) -> Value {
    use super::model::ItemState;

    let mut out = json!({
        "id": session.id, "task_id": session.task_id, "rev": session.rev, "status": session.status,
        "goal": session.goal, "agent": session.agent, "updated_ms": session.updated_ms,
    });
    if let Some(next) = &session.continued_by {
        out["continued_by"] = json!(next);
    }
    if let Some(summary) = &session.summary {
        out["summary"] = json!(summary);
    }
    if session.status == "open" || (session.status == "handover" && session.continued_by.is_none())
    {
        out["constraints"] = json!(session.constraints);
        out["items"] = json!(session.items.iter().filter(|item| item.state != ItemState::Done)
            .map(|item| {
                let mut value = json!({"id": item.id, "text": item.text, "kind": item.kind, "state": item.state});
                if !item.depends_on.is_empty() {
                    value["depends_on"] = json!(item.depends_on);
                }
                if let Some(owner) = &item.owner {
                    value["owner"] = json!(owner);
                }
                if let Some(reason) = &item.blocked_reason {
                    value["blocked_reason"] = json!(reason);
                }
                value
            }).collect::<Vec<_>>());
    }
    if session.claims.is_empty() && session.attached.is_none() {
        return out;
    }
    let mut reported = serde_json::Map::new();
    for claim in &session.claims {
        let status = serde_json::to_value(claim.status)
            .ok()
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        let n = reported.entry(status).or_insert(json!(0));
        *n = json!(n.as_u64().unwrap_or(0) + 1);
    }
    let historical = session.claims.iter().any(|c| !ran_at(c, head));
    let mut levels = json!({"reported": reported, "historical": historical});
    if let Some(a) = &session.attached {
        let passed = a.verified.iter().filter(|r| r.status == "verified").count();
        levels["verified"] = json!({"rules": a.verified.len(), "passing": passed,
            "head": a.on.head});
        levels["enforced"] = json!(a.enforced.values().sum::<u64>());
        levels["enforced_rules"] = json!(a.enforced.keys().collect::<Vec<_>>());
        if !a.unread.is_empty() {
            levels["unread"] = json!(a.unread);
        }
    }
    out["levels"] = levels;
    out
}

/// Whether a claim ran on the commit `head` names: its stated `ran_on` when
/// it gave one, else the commit it was recorded on.
fn ran_at(claim: &super::model::Claim, head: Option<&str>) -> bool {
    let Some(head) = head else {
        return false;
    };
    match &claim.ran_on {
        Some(commit) => head.starts_with(commit.as_str()),
        None => claim.on.head.as_deref() == Some(head),
    }
}

/// A claim's currency against the checkout now. A claim recorded after HEAD
/// moved past the commit it ran on is `moved` once HEAD differs from that
/// commit, and `unknown` while HEAD is that commit again (its worktree then
/// was never read).
fn claim_currency(claim: &super::model::Claim, now: &crate::stamp::Stamp) -> &'static str {
    match &claim.ran_on {
        Some(commit)
            if !claim
                .on
                .head
                .as_deref()
                .is_some_and(|h| h.starts_with(commit.as_str())) =>
        {
            match &now.head {
                Some(head) if head.starts_with(commit.as_str()) => "unknown",
                Some(_) => "moved",
                None => "unknown",
            }
        }
        _ => claim.on.currency(now),
    }
}

/// A session as agents and the operator read it: every claim marked
/// `reported`, with its currency against the checkout now (Git is read only
/// when there are claims), and each item another session carried on.
pub(crate) fn view_in(
    service: &crate::Service,
    project: &str,
    session: &Session,
    checkout: Option<&LinkedWorktree>,
) -> Value {
    let others = service
        .sessions
        .list(service.profiles.state_dir(), project)
        .unwrap_or_default();
    if session.claims.is_empty() {
        return view_at(session, None, &others);
    }
    let now = crate::stamp::Stamp::with_worktree_in(&service.profiles, project, checkout);
    view_at(session, Some(&now), &others)
}

/// [`view`] against an already-read checkout stamp and the project's sessions.
/// Only lists the session has are annotated: indexing a missing key would
/// add it as `null`, which readers refuse.
pub(super) fn view_at(
    session: &Session,
    now: Option<&crate::stamp::Stamp>,
    all: &[Session],
) -> Value {
    let mut out = public_session(session);
    if let Some(items) = out.get_mut("items").and_then(Value::as_array_mut) {
        for (item, value) in session.items.iter().zip(items.iter_mut()) {
            let target = format!("{}/{}", session.id, item.id);
            let continued: Vec<Value> = all
                .iter()
                .filter(|s| s.id != session.id)
                .flat_map(|s| {
                    s.items
                        .iter()
                        .filter(|i| i.continues.as_deref() == Some(target.as_str()))
                        .map(move |i| json!({"session": s.id, "item": i.id, "state": i.state}))
                })
                .collect();
            if !continued.is_empty() {
                value["continued_in"] = json!(continued);
            }
        }
    }
    if let Some(decisions) = out.get_mut("decisions").and_then(Value::as_array_mut) {
        for (decision, value) in session.decisions.iter().zip(decisions.iter_mut()) {
            value["level"] = json!("reported");
            value["status"] = json!(if decision.superseded_by.is_some() {
                "superseded"
            } else if decision.landed.is_some() {
                "landed"
            } else {
                "active"
            });
        }
    }
    let Some(now) = now else {
        return out;
    };
    if let Some(claims) = out.get_mut("claims").and_then(Value::as_array_mut) {
        for (claim, value) in session.claims.iter().zip(claims.iter_mut()) {
            value["level"] = json!("reported");
            value["currency"] = json!(claim_currency(claim, now));
        }
    }
    out
}

/// Warnings for session caps that are close; decisions carried from a
/// continued session do not count.
#[cfg(test)]
pub(super) fn cap_warnings(session: &Session) -> Vec<String> {
    cap_warnings_with_caps(session, SessionCaps::default())
}

pub(super) fn cap_warnings_with_caps(session: &Session, caps: SessionCaps) -> Vec<String> {
    let mut warnings = Vec::new();
    let max_items = caps.max_items;
    if session.items.len() >= max_items.saturating_sub(4).max(1) {
        warnings.push(format!(
            "items at {}/{max_items} (near cap; continue into a new session with start_session continues_session)",
            session.items.len()
        ));
    }
    let active_decisions = session
        .decisions
        .iter()
        .filter(|d| d.counts_toward_cap())
        .count();
    let max_decisions = caps.max_decisions;
    if active_decisions >= max_decisions.saturating_sub(2).max(1) {
        warnings.push(format!(
            "active decisions at {active_decisions}/{max_decisions} (near cap; land decisions that now live in their files, supersede one, or continue with start_session continues_session)"
        ));
    }
    let max_claims = caps.max_claims;
    if session.claims.len() >= max_claims.saturating_sub(4).max(1) {
        warnings.push(format!(
            "claims at {}/{max_claims} (near cap; re-recording the same check replaces it, or continue with start_session continues_session)",
            session.claims.len()
        ));
    }
    let max_constraints = caps.max_constraints;
    if session.constraints.len() >= max_constraints.saturating_sub(1).max(1) {
        warnings.push(format!(
            "constraints at {}/{max_constraints} (near cap; remove with unconstrain or continue with start_session continues_session)",
            session.constraints.len()
        ));
    }
    warnings
}

pub(super) fn claim_warnings(
    session: &Session,
    now: &crate::stamp::Stamp,
    changes: &[String],
) -> Vec<String> {
    let touched = |id: &str| {
        changes.iter().any(|change| {
            let claimed = change
                .strip_prefix("claimed `")
                .or_else(|| change.strip_prefix("updated claim `"));
            claimed.and_then(|rest| rest.split('`').next()) == Some(id)
        })
    };
    let mut earlier = 0_usize;
    let mut detailed = Vec::new();
    for claim in &session.claims {
        let currency = claim_currency(claim, now);
        if !matches!(currency, "moved" | "worktree_changed") {
            continue;
        }
        if touched(&claim.id) {
            detailed.push(format!(
                "claim `{}` ({}) is {currency} for the current checkout",
                claim.id, claim.check
            ));
        } else {
            earlier += 1;
        }
    }
    let mut warnings = Vec::new();
    if earlier > 0 {
        warnings.push(format!(
            "{earlier} earlier claims are for an older checkout; re-run the ones this change affects"
        ));
    }
    warnings.extend(detailed);
    warnings
}

/// Keep archived evidence explicitly unknown. Never export free text or stamps.
pub(super) fn history_view(file: &super::model::FileV3) -> Value {
    fn session_counts(session: &Session) -> Value {
        let attachment = session.attached.as_ref();
        let readable =
            |source: &str| attachment.filter(|a| !a.unread.iter().any(|key| key == source));
        let checks = readable("rule_checks").map(|a| &a.verified);
        let observed = readable("evidence")
            .map(|a| a.observed.values().copied().fold(0u64, u64::saturating_add));
        json!({
            "id": session.id, "status": session.status, "rev": session.rev,
            "reported_claims": session.claims.len(),
            "observed_calls": observed,
            "rule_checks": checks.map(|rules| rules.iter().map(|r| r.total).fold(0u64, u64::saturating_add)),
            "passed_checks": checks.map(|rules| rules.iter().map(|r| r.passed).fold(0u64, u64::saturating_add)),
            "unavailable_rules": checks.map(|rules| rules.iter().filter(|r| r.status == "unavailable").count()),
        })
    }
    let retained = file.tasks.iter().map(|task| {
        let sessions = file.sessions.iter().filter(|s| s.task_id == task.id)
            .map(session_counts).collect::<Vec<_>>();
        json!({
            "id":task.id,"status":task.status,"created_ms":task.created_ms,"closed_ms":task.closed_ms,
            "constraint_count":task.constraints.len(),"detail":"retained",
            "constraint_states":task.constraints.iter().map(|c| c.state).collect::<Vec<_>>(),
            "sessions":sessions
        })
    });
    let archived = file.archived_tasks.iter().map(|task| json!({
        "id":task.id,"status":task.status,"created_ms":task.created_ms,"closed_ms":task.closed_ms,
        "constraint_count":task.constraint_count,"detail":"summary_only",
        "constraint_states":null,"sessions":null
    }));
    json!({"version":1,"tasks":retained.chain(archived).collect::<Vec<_>>()})
}

pub fn handle_operator(
    service: &crate::Service,
    method: &str,
    params: Value,
) -> precept_ipc::Result<Value> {
    if method == "sessions.decisions" {
        return super::decisions::lookup(service, params);
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct P {
        project: String,
        #[serde(default, deserialize_with = "present")]
        id: Option<String>,
        #[serde(default, deserialize_with = "present")]
        expected_rev: Option<u64>,
        #[serde(default, deserialize_with = "present")]
        reason: Option<String>,
    }
    let p: P = decode(params)?;
    if !precept_ipc::valid_project(&p.project) || !service.profiles.listed(&p.project) {
        return Err(Error::NotFound);
    }
    let state = service.profiles.state_dir();
    match (method, p.id) {
        ("sessions.history", None) if p.reason.is_none() && p.expected_rev.is_none() => {
            Ok(history_view(&service.sessions.history(state, &p.project)?))
        }
        ("sessions.list", None) => {
            let sessions = service.sessions.list(state, &p.project)?;
            // One read of the checkout for every claim's currency.
            let now = sessions
                .iter()
                .any(|s| !s.claims.is_empty())
                .then(|| crate::stamp::Stamp::with_worktree(&service.profiles, &p.project));
            Ok(json!({
                "sessions": sessions.iter().map(|s| view_at(s, now.as_ref(), &sessions)).collect::<Vec<_>>(),
            }))
        }
        ("sessions.abandon", Some(id)) => {
            let expected_rev = p.expected_rev.ok_or(Error::InvalidRequest)?;
            let reason = p.reason.as_deref().ok_or(Error::InvalidRequest)?;
            let started = service
                .sessions
                .get(state, &p.project, &id)
                .map(|session| session.started_ms)?;
            let stamp = crate::stamp::Stamp::with_worktree(&service.profiles, &p.project);
            let attached = attach(service, &p.project, &id, started, &stamp, None);
            let session = service.sessions.abandon(
                state,
                &p.project,
                super::model::Abandon {
                    id,
                    expected_rev,
                    reason: reason.to_owned(),
                },
                stamp,
                Some(attached),
            )?;
            Ok(view_in(service, &p.project, &session, None))
        }
        ("sessions.delete", Some(id)) => {
            service.sessions.delete(state, &p.project, &id)?;
            Ok(json!({"deleted": id}))
        }
        _ => Err(Error::InvalidRequest),
    }
}

fn public_session(session: &Session) -> Value {
    let mut out = serde_json::to_value(session).unwrap_or(Value::Null);
    if let Some(items) = out.get_mut("items").and_then(Value::as_array_mut) {
        for item in items.iter_mut().filter_map(Value::as_object_mut) {
            item.remove("reconciled");
        }
    }
    out
}
