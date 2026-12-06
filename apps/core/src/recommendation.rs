//! Dashboard attention items built from observed setup, review, agent and
//! project-memory state, in operator priority order.
use crate::{Model, OnboardingStep, SetupTab};

/// Completion status of each runtime-setup step, from fresh daemon reads.
pub fn step_done(m: &Model, tab: SetupTab) -> bool {
    let data = m.data.as_ref();
    match tab {
        SetupTab::Connection => m.live && data.is_some(),
        SetupTab::Profile => {
            m.profile_info.as_ref().is_some_and(|i| i.selected)
                || data.is_some_and(|d| d.health.schema != "Unselected")
        }
        SetupTab::Workspaces => data.is_some_and(|d| !d.projects.is_empty()),
    }
}

/// Whether all three required setup steps (Connection, Profile, Workspace) are
/// observed complete.
pub fn setup_complete(m: &Model) -> bool {
    step_done(m, SetupTab::Connection)
        && step_done(m, SetupTab::Profile)
        && step_done(m, SetupTab::Workspaces)
}

/// One actionable decision waiting for the operator on Dashboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attention {
    /// The next required setup step that is not yet observed complete.
    Setup(OnboardingStep),
    /// One or more suggestions waiting in Review.
    Review(i64),
    /// One or more Precept entries in agent configs are outdated or broken.
    RefreshAgents {
        count: usize,
        broken: bool,
        agents: Vec<String>,
    },
    /// One or more memory notes in the active workspace are disputed.
    DisputedMemory(usize),
    /// One or more unresolved attempt notes failed at least twice.
    RepeatedAttempts(usize),
    /// The active workspace is not shared with external agents.
    ShareWorkspace(String),
}

fn affected_agents(refresh: &crate::mcp::Refresh) -> Vec<String> {
    let mut names = Vec::new();
    for raw in refresh
        .hooks
        .iter()
        .map(|h| h.vendor.as_str())
        .chain(refresh.mcp.iter().map(|m| m.client.as_str()))
    {
        if raw.is_empty() {
            continue;
        }
        let label = precept_core::agents::agent(raw)
            .map(|agent| agent.label.to_owned())
            .unwrap_or_else(|| raw.to_owned());
        if !names.contains(&label) {
            names.push(label);
        }
    }
    names
}

/// Every observed attention item in strict priority order:
/// 1. setup steps not done
/// 2. suggestions waiting in Review
/// 3. outdated or broken agent entries
/// 4. disputed memory notes
/// 5. unresolved attempts that failed twice
/// 6. a workspace not shared with agents
///
/// Unobserved state never produces an item.
pub fn attention(m: &Model) -> Vec<Attention> {
    let mut items = Vec::new();
    if !step_done(m, SetupTab::Connection) {
        items.push(Attention::Setup(OnboardingStep::Connection));
    } else if !step_done(m, SetupTab::Profile) {
        items.push(Attention::Setup(OnboardingStep::Profile));
    } else if !step_done(m, SetupTab::Workspaces) {
        items.push(Attention::Setup(OnboardingStep::Workspace));
    }

    if let Some(n) = m.review_count.filter(|n| *n > 0) {
        items.push(Attention::Review(n));
    }

    if let Some(refresh) = m
        .agents
        .refresh
        .as_ref()
        .filter(|refresh| refresh.count() > 0)
    {
        items.push(Attention::RefreshAgents {
            count: refresh.count(),
            broken: refresh.broken(),
            agents: affected_agents(refresh),
        });
    }

    let active_project = m
        .selected_project
        .as_deref()
        .or_else(|| m.project().map(|p| p.name.as_str()));
    if let Some(project) = active_project
        && m.memory.project.as_deref() == Some(project)
    {
        let disputed = m.memory.disputed_count();
        if disputed > 0 {
            items.push(Attention::DisputedMemory(disputed));
        }
        let repeated = m.memory.repeated_attempts_count();
        if repeated > 0 {
            items.push(Attention::RepeatedAttempts(repeated));
        }
    }

    if let Some(entry) = crate::projects::active_entry(m)
        && !entry.agents
    {
        items.push(Attention::ShareWorkspace(m.display_name(&entry.name)));
    }

    items
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{Refresh, RefreshHook, RefreshMcp};
    use serde_json::json;

    fn ready() -> Model {
        let mut model = Model::fixture();
        model.live = true;
        *model.profile_info = Some(crate::operator::ProfileInfo {
            selected: true,
            ..Default::default()
        });
        std::sync::Arc::make_mut(model.data.as_mut().unwrap()).directory =
            vec![crate::ProjectEntry {
                name: "alpha".into(),
                label: None,
                root: String::new(),
                state: "ready".into(),
                agents: true,
                propose: false,
                agent_maintain: false,
                gate: false,
                builtins: Vec::new(),
                overrides: Default::default(),
                defaults: Vec::new(),
            }];
        model
    }

    #[test]
    fn empty_state_when_everything_observed_is_clear() {
        let model = ready();
        assert!(setup_complete(&model));
        assert!(attention(&model).is_empty());
    }

    #[test]
    fn attention_orders_all_six_priorities_and_returns_every_waiting_item() {
        let mut model = ready();
        model.live = false;
        model.review_count = Some(3);
        model.agents.refresh = Some(Refresh {
            hooks: vec![RefreshHook {
                vendor: "codex".into(),
                event: "session_start".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        model.memory.project = Some("alpha".into());
        model.memory.list = Some(
            crate::memory::parse(json!({
                "entries": [
                    {
                        "id": "aaaaaaaaaaaaaaaa",
                        "kind": "lesson",
                        "title": "Contradicted note",
                        "body": "Old fact",
                        "updated_ms": 1,
                        "weight": 40.0,
                        "disputed": { "by": "codex", "at_ms": 2, "reason": "No longer true" }
                    },
                    {
                        "id": "bbbbbbbbbbbbbbbb",
                        "kind": "attempt",
                        "title": "Failed build twice",
                        "body": "Linker error",
                        "updated_ms": 2,
                        "weight": 24.0,
                        "confirmations": 1
                    },
                    {
                        "id": "cccccccccccccccc",
                        "kind": "attempt",
                        "title": "Single attempt",
                        "body": "Tried once",
                        "updated_ms": 3,
                        "weight": 20.0,
                        "confirmations": 0
                    },
                    {
                        "id": "dddddddddddddddd",
                        "kind": "attempt",
                        "title": "Resolved repeated attempt",
                        "body": "Fixed now",
                        "updated_ms": 4,
                        "weight": 20.0,
                        "confirmations": 2,
                        "resolved_by": "aaaaaaaaaaaaaaaa"
                    }
                ]
            }))
            .unwrap(),
        );
        std::sync::Arc::make_mut(model.data.as_mut().unwrap()).directory[0].agents = false;

        assert_eq!(
            attention(&model),
            vec![
                Attention::Setup(OnboardingStep::Connection),
                Attention::Review(3),
                Attention::RefreshAgents {
                    count: 1,
                    broken: false,
                    agents: vec!["Codex".into()],
                },
                Attention::DisputedMemory(1),
                Attention::RepeatedAttempts(1),
                Attention::ShareWorkspace("alpha".into()),
            ]
        );
    }

    #[test]
    fn incomplete_setup_is_always_the_first_attention_item() {
        let mut model = ready();
        model.review_count = Some(9);
        model.live = false;
        assert_eq!(
            attention(&model).first(),
            Some(&Attention::Setup(OnboardingStep::Connection))
        );
        model.live = true;
        model.profile_info.as_mut().unwrap().selected = false;
        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .health
            .schema = "Unselected".into();
        assert_eq!(
            attention(&model).first(),
            Some(&Attention::Setup(OnboardingStep::Profile))
        );
        model.profile_info.as_mut().unwrap().selected = true;
        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .projects
            .clear();
        assert_eq!(
            attention(&model).first(),
            Some(&Attention::Setup(OnboardingStep::Workspace))
        );
    }

    #[test]
    fn outdated_or_broken_integrations_rank_after_review_and_before_memory_and_sharing() {
        let mut model = ready();
        std::sync::Arc::make_mut(model.data.as_mut().unwrap()).directory[0].agents = false;
        model.agents.refresh = Some(Refresh {
            hooks: vec![RefreshHook {
                vendor: "claude".into(),
                event: "prompt".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        assert_eq!(
            attention(&model),
            vec![
                Attention::RefreshAgents {
                    count: 1,
                    broken: false,
                    agents: vec!["Claude Code".into()],
                },
                Attention::ShareWorkspace("alpha".into()),
            ]
        );

        let refresh = model.agents.refresh.as_mut().unwrap();
        refresh.hooks.clear();
        refresh.mcp.push(RefreshMcp {
            client: "codex".into(),
            broken: true,
            ..Default::default()
        });
        assert_eq!(
            attention(&model)[0],
            Attention::RefreshAgents {
                count: 1,
                broken: true,
                agents: vec!["Codex".into()],
            }
        );

        model.review_count = Some(3);
        assert_eq!(attention(&model)[0], Attention::Review(3));

        model.review_count = Some(0);
        model.agents.refresh = Some(Refresh::default());
        assert_eq!(
            attention(&model),
            vec![Attention::ShareWorkspace("alpha".into())]
        );
    }

    #[test]
    fn memory_from_another_workspace_never_triggers_attention() {
        let mut model = ready();
        model.memory.project = Some("beta".into());
        model.memory.list = Some(
            crate::memory::parse(json!({
                "entries": [
                    {
                        "id": "aaaaaaaaaaaaaaaa",
                        "kind": "attempt",
                        "title": "Repeated in beta",
                        "body": "Failed twice",
                        "updated_ms": 1,
                        "weight": 24.0,
                        "confirmations": 2,
                        "disputed": { "by": "codex", "at_ms": 2, "reason": "Stale" }
                    }
                ]
            }))
            .unwrap(),
        );
        assert!(attention(&model).is_empty());
    }

    #[test]
    fn attempt_with_history_counts_as_failed_twice_unless_disputed_or_replaced() {
        let mut model = ready();
        model.memory.project = Some("alpha".into());
        model.memory.list = Some(
            crate::memory::parse(json!({
                "entries": [
                    {
                        "id": "aaaaaaaaaaaaaaaa",
                        "kind": "attempt",
                        "title": "Retried with variation",
                        "body": "Second attempt failed too",
                        "updated_ms": 2,
                        "weight": 20.0,
                        "confirmations": 0,
                        "history": [{ "body": "First attempt failed", "until_ms": 1, "by": null }]
                    },
                    {
                        "id": "bbbbbbbbbbbbbbbb",
                        "kind": "attempt",
                        "title": "Replaced attempt",
                        "body": "Old",
                        "updated_ms": 1,
                        "weight": 20.0,
                        "confirmations": 3,
                        "replaced_by": "aaaaaaaaaaaaaaaa"
                    }
                ]
            }))
            .unwrap(),
        );
        assert_eq!(attention(&model), vec![Attention::RepeatedAttempts(1)]);
    }
}
