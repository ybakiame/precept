use super::model::{
    Item, ItemState, MAX_CLAIMS, MAX_CONSTRAINTS, MAX_DECISIONS, MAX_ITEMS, Session, present,
};
use crate::{Error, Value, decode, json, worktree};
use precept_core::{WorktreeInspector, git_head::LinkedWorktree};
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
) -> precept_ipc::Result<Value> {
    let Access::Agent { project } = authority.access() else {
        return Err(Error::Unauthorized);
    };
    if !service.profiles.can_propose(&project) {
        return Err(Error::Unauthorized);
    }
    let state = service.profiles.state_dir();
    use crate::stamp::Stamp;
    match method {
        "session.get" => {
            let get: Get = decode(params)?;
            let session = service.sessions.get(state, &project, &get.id)?;
            Ok(view_in(service, &project, &session, checkout))
        }
        "session.start" => {
            let update: super::model::Update = decode(params)?;
            let stamp = Stamp::now_in(&service.profiles, &project, checkout);
            let attached = update.continues_session.as_deref().and_then(|old_id| {
                let old = service.sessions.get(state, &project, old_id).ok()?;
                (old.status == "open")
                    .then(|| attach(service, &project, old_id, old.started_ms, &stamp, checkout))
            });
            let session = service
                .sessions
                .start_with_attached(state, &project, update, stamp, attached)?;
            let mut out = view_in(service, &project, &session, checkout);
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
                Stamp::with_worktree_in(&service.profiles, &project, checkout)
            } else {
                Stamp::now_in(&service.profiles, &project, checkout)
            };
            let attached = if close {
                let started = update
                    .id
                    .as_deref()
                    .and_then(|id| service.sessions.get(state, &project, id).ok())
                    .map_or(0, |s| s.started_ms);
                Some(attach(
                    service,
                    &project,
                    update.id.as_deref().unwrap_or(""),
                    started,
                    &stamp,
                    checkout,
                ))
            } else {
                None
            };
            let (session, changes) = service
                .sessions
                .update_detailed(state, &project, update, close, stamp, attached)?;
            if close {
                Ok(view_in(service, &project, &session, checkout))
            } else {
                let warnings = update_warnings(service, &project, &session, checkout, &changes);
                let one_line = |line: String| line.split_whitespace().collect::<Vec<_>>().join(" ");
                Ok(json!({
                    "id": session.id,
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

/// A session's achieved levels as Handoff validation entries (`{check,
/// status}` plus `level` and the stamp): agents' claims as `reported`, the
/// daemon's session requests as `observed`, gate denials as `enforced` (PASS:
/// the rule held for the calls the hook mediated) and the committed rule
/// checks at close as `verified`. Bounded to the Handoff's validation size.
pub(crate) fn validation_entries(session: &Session) -> String {
    let stamp = |on: &crate::stamp::Stamp, entry: &mut Value| {
        entry["release"] = json!(on.release);
        if let Some(head) = &on.head {
            entry["head"] = json!(head);
        }
        if let Some(worktree) = &on.worktree {
            entry["worktree"] = json!(worktree);
        }
    };
    let mut entries: Vec<Value> = Vec::new();
    for c in &session.claims {
        let mut e = json!({"check": c.check, "status": c.status, "level": "reported",
            "claim": c.id, "at_ms": c.at_ms});
        for (key, value) in [
            ("reason", &c.reason),
            ("scope", &c.scope),
            ("item", &c.item),
            ("by", &c.by),
            ("reverifies", &c.reverifies),
            ("ran_on", &c.ran_on),
        ] {
            if let Some(v) = value {
                e[key] = json!(v);
            }
        }
        stamp(&c.on, &mut e);
        entries.push(e);
    }
    if let Some(a) = &session.attached {
        for r in &a.verified {
            let status = match r.status.as_str() {
                "verified" => "PASS",
                "failing" => "FAIL",
                _ => "NOT_RUN",
            };
            let mut e = json!({"check": format!("rule {}", r.rule), "status": status,
                "level": "verified", "passed": r.passed, "total": r.total, "at_ms": a.at_ms});
            stamp(&a.on, &mut e);
            entries.push(e);
        }
        for (rule, count) in &a.enforced {
            let mut e = json!({"check": format!("gate {rule}"), "status": "PASS",
                "level": "enforced", "denied": count, "at_ms": a.at_ms});
            stamp(&a.on, &mut e);
            entries.push(e);
        }
        for read in &a.unread {
            let level = if read == "evidence" {
                "observed"
            } else {
                "verified"
            };
            let mut e = json!({"check": format!("{read} at close"), "status": "NOT_RUN",
                "level": level, "reason": "Precept could not read it; this level is unknown",
                "at_ms": a.at_ms});
            stamp(&a.on, &mut e);
            entries.push(e);
        }
        if !a.observed.is_empty() {
            let mut e = json!({"check": "requests the daemon saw", "status": "PASS",
                "level": "observed", "counts": a.observed, "at_ms": a.at_ms});
            stamp(&a.on, &mut e);
            entries.push(e);
        }
    }
    let mut text = serde_json::to_string(&entries).unwrap_or_else(|_| "[]".into());
    let mut dropped = 0;
    while text.chars().count() > 15_500 && !entries.is_empty() {
        entries.pop();
        dropped += 1;
        let mut kept = entries.clone();
        kept.push(json!({"check": format!("{dropped} more entries omitted"),
            "status": "SKIPPED", "level": "note"}));
        text = serde_json::to_string(&kept).unwrap_or_else(|_| "[]".into());
    }
    text
}

/// A session for the context and briefing: as stored, plus `levels`, a
/// summary by achieved level whose claims are `historical` when they were
/// made on another commit than `head` (cheap: no worktree read).
pub(crate) fn with_levels(session: &Session, head: Option<&str>) -> Value {
    let mut out = serde_json::to_value(session).unwrap_or(Value::Null);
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
    let mut out = serde_json::to_value(session).unwrap_or(Value::Null);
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

/// Warnings attached to a compact `session.update` answer: one summary for
/// earlier claims, details only for claims this update touched, and caps that
/// are close to full.
fn update_warnings(
    service: &crate::Service,
    project: &str,
    session: &Session,
    checkout: Option<&LinkedWorktree>,
    changes: &[String],
) -> Vec<String> {
    let mut warnings = Vec::new();
    if !session.claims.is_empty() {
        let now = crate::stamp::Stamp::with_worktree_in(&service.profiles, project, checkout);
        warnings.extend(claim_warnings(session, &now, changes));
    }
    warnings.extend(cap_warnings(session));
    warnings
}

/// Warnings for session caps that are close; decisions carried from a
/// continued session do not count.
pub(super) fn cap_warnings(session: &Session) -> Vec<String> {
    let mut warnings = Vec::new();
    if session.items.len() >= MAX_ITEMS.saturating_sub(4) {
        warnings.push(format!(
            "items at {}/{MAX_ITEMS} (near cap; continue into a new session with start_session continues_session)",
            session.items.len()
        ));
    }
    let active_decisions = session
        .decisions
        .iter()
        .filter(|d| d.counts_toward_cap())
        .count();
    if active_decisions >= MAX_DECISIONS.saturating_sub(2) {
        warnings.push(format!(
            "active decisions at {active_decisions}/{MAX_DECISIONS} (near cap; land decisions that now live in their files, supersede one, or continue with start_session continues_session)"
        ));
    }
    if session.claims.len() >= MAX_CLAIMS.saturating_sub(4) {
        warnings.push(format!(
            "claims at {}/{MAX_CLAIMS} (near cap; re-recording the same check replaces it, or continue with start_session continues_session)",
            session.claims.len()
        ));
    }
    if session.constraints.len() >= MAX_CONSTRAINTS.saturating_sub(1) {
        warnings.push(format!(
            "constraints at {}/{MAX_CONSTRAINTS} (near cap; remove with unconstrain or continue with start_session continues_session)",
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

pub fn handle_operator(
    service: &crate::Service,
    method: &str,
    params: Value,
) -> precept_ipc::Result<Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct P {
        project: String,
        #[serde(default, deserialize_with = "present")]
        id: Option<String>,
    }
    let p: P = decode(params)?;
    if !precept_ipc::valid_project(&p.project) || !service.profiles.listed(&p.project) {
        return Err(Error::NotFound);
    }
    let state = service.profiles.state_dir();
    match (method, p.id) {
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
        ("sessions.delete", Some(id)) => {
            service.sessions.delete(state, &p.project, &id)?;
            Ok(json!({"deleted": id}))
        }
        _ => Err(Error::InvalidRequest),
    }
}

pub fn handoff(
    service: &crate::Service,
    authority: &precept_ipc::peer::Peer,
    params: Value,
) -> precept_ipc::Result<Value> {
    let Access::OperatorWrite {
        profile_id,
        generation,
        owner_epoch,
    } = authority.access()
    else {
        return Err(Error::Unauthorized);
    };
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct P {
        project: String,
        id: String,
        task_id: String,
    }
    let p: P = decode(params)?;
    if !service.profiles.allowed(&p.project) {
        return Err(Error::NotFound);
    }
    let session = service
        .sessions
        .list(service.profiles.state_dir(), &p.project)?
        .into_iter()
        .find(|session| session.id == p.id)
        .ok_or(Error::NotFound)?;
    let (_, roots) = service.profiles.read()?;
    let root = roots.get(&p.project).ok_or(Error::NotFound)?.clone();
    let tree = worktree::GitInspector::default()
        .inspect(
            &precept_core::Project {
                name: p.project.clone(),
                root,
            },
            true,
        )
        .map_err(|_| Error::Unavailable)?;
    let completed = render_items(&session, ItemState::Done);
    let mut next_action = render_items(&session, ItemState::Doing);
    for state in [ItemState::Blocked, ItemState::Todo, ItemState::Deferred] {
        let lines = render_items(&session, state);
        if lines.is_empty() {
            continue;
        }
        if !next_action.is_empty() {
            next_action.push_str("\n\n");
        }
        next_action.push_str(&lines);
    }
    if next_action.is_empty() {
        next_action = "Review the completed work and decide the next step.".to_owned();
    }
    if !session.constraints.is_empty() {
        next_action.push_str("\n\nConstraints:\n");
        for c in &session.constraints {
            next_action.push_str(&format!("- {c}\n"));
        }
    }
    let validation = validation_entries(&session);
    let mut completed = completed;
    if let Some(summary) = &session.summary {
        if !completed.is_empty() {
            completed.push_str("\n\n");
        }
        completed.push_str(summary);
    }
    let active_decisions: Vec<_> = session
        .decisions
        .iter()
        .filter(|d| d.superseded_by.is_none())
        .collect();
    if !active_decisions.is_empty() {
        if !completed.is_empty() {
            completed.push_str("\n\n");
        }
        completed.push_str("Decisions the developer made (as the agent reported them):\n");
        for d in active_decisions {
            completed.push_str(&format!("- {}", d.text));
            if let Some(reason) = &d.reason {
                completed.push_str(&format!(" (why: {reason})"));
            }
            if !d.files.is_empty() {
                completed.push_str(&format!("; files: {}", d.files.join(", ")));
            }
            completed.push('\n');
        }
    }
    let request = json!({
        "version": 2,
        "binding": {"profile_id":profile_id,"generation":generation,"owner_epoch":owner_epoch},
        "operation_id": precept_ipc::operator::operation_id()?,
        "command": {
            "command": "put_handoff",
            "project": p.project,
            "task_id": p.task_id,
            "objective": session.goal,
            "completed": completed,
            "next_action": next_action,
            "validation_json": validation,
            "snapshot": {
                "base_sha": tree.head.unwrap_or_default(),
                "branch": tree.branch.unwrap_or_default(),
                "state": match tree.dirty {
                    Some(true) => "dirty",
                    Some(false) => "clean",
                    None => "unknown",
                },
                "fingerprint": tree.worktree_fingerprint,
            },
            "expected": {"kind":"absent"},
        },
    });
    service.profiles.handle(
        authority,
        "profile.mutate",
        request,
        service,
        &service.evidence,
    )
}

fn render_items(session: &Session, state: ItemState) -> String {
    session
        .items
        .iter()
        .filter(|item| item.state == state)
        .map(render_item)
        .collect::<Vec<_>>()
        .join("\n")
}

fn render_item(item: &Item) -> String {
    let mut line = format!(
        "- [{}] {} {} (state: {})",
        item.kind.as_str(),
        item.id,
        item.text,
        item.state.as_str()
    );
    if !item.depends_on.is_empty() {
        line.push_str(&format!("; depends on: {}", item.depends_on.join(", ")));
    }
    if let Some(owner) = &item.owner {
        line.push_str(&format!("; owner: {owner}"));
    }
    if let Some(reason) = &item.blocked_reason {
        line.push_str(&format!("; blocked: {reason}"));
    }
    if let Some(target) = &item.continues {
        line.push_str(&format!("; continues: {target}"));
    }
    line
}
