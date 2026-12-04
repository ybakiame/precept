//! Dashboard guidance from observed setup and project state.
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recommendation {
    Setup(OnboardingStep),
    Review(i64),
    RefreshAgents { broken: bool },
    Agents(String),
    Preference,
    Ready,
}

pub fn recommend(m: &Model) -> Recommendation {
    if !step_done(m, SetupTab::Connection) {
        return Recommendation::Setup(OnboardingStep::Connection);
    }
    if !step_done(m, SetupTab::Profile) {
        return Recommendation::Setup(OnboardingStep::Profile);
    }
    if !step_done(m, SetupTab::Workspaces) {
        return Recommendation::Setup(OnboardingStep::Workspace);
    }
    if let Some(n) = m.review_count.filter(|n| *n > 0) {
        return Recommendation::Review(n);
    }
    if let Some(refresh) = m
        .agents
        .refresh
        .as_ref()
        .filter(|refresh| refresh.count() > 0)
    {
        return Recommendation::RefreshAgents {
            broken: refresh.broken(),
        };
    }
    if let Some(entry) = crate::projects::active_entry(m)
        && !entry.agents
    {
        return Recommendation::Agents(entry.name);
    }
    if m.project().is_some_and(|project| {
        project.context.preferences.is_empty()
            && project.context.repository_rules.is_empty()
            && project.context.builtin_rules.is_empty()
    }) {
        return Recommendation::Preference;
    }
    Recommendation::Ready
}

#[cfg(test)]
mod tests {
    use super::*;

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
                gate: false,
                builtins: Vec::new(),
                overrides: Default::default(),
                defaults: Vec::new(),
            }];
        model
    }

    #[test]
    fn recommendations_prioritize_setup_then_review_then_agent_access() {
        let mut model = ready();
        model.review_count = Some(3);
        assert_eq!(recommend(&model), Recommendation::Review(3));

        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .directory
            .iter_mut()
            .for_each(|entry| {
                entry.agents = false;
            });
        assert!(matches!(recommend(&model), Recommendation::Review(3)));
        model.review_count = None;
        assert!(matches!(
            recommend(&model),
            Recommendation::Agents(name) if name == "alpha"
        ));

        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .directory
            .iter_mut()
            .for_each(|entry| {
                entry.agents = true;
            });
        let ctx = &mut std::sync::Arc::make_mut(model.data.as_mut().unwrap()).projects[0].context;
        ctx.preferences.clear();
        ctx.repository_rules.clear();
        ctx.builtin_rules.clear();
        assert_eq!(recommend(&model), Recommendation::Preference);
    }

    #[test]
    fn incomplete_setup_is_always_the_first_recommendation() {
        let mut model = ready();
        model.review_count = Some(9);
        model.live = false;
        assert_eq!(
            recommend(&model),
            Recommendation::Setup(OnboardingStep::Connection)
        );
        model.live = true;
        model.profile_info.as_mut().unwrap().selected = false;
        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .health
            .schema = "Unselected".into();
        assert_eq!(
            recommend(&model),
            Recommendation::Setup(OnboardingStep::Profile)
        );
        model.profile_info.as_mut().unwrap().selected = true;
        std::sync::Arc::make_mut(model.data.as_mut().unwrap())
            .projects
            .clear();
        assert_eq!(
            recommend(&model),
            Recommendation::Setup(OnboardingStep::Workspace)
        );
    }

    #[test]
    fn outdated_or_broken_integrations_rank_after_review_and_before_agent_access() {
        use crate::mcp::{Refresh, RefreshHook, RefreshMcp};
        let mut model = ready();
        std::sync::Arc::make_mut(model.data.as_mut().unwrap()).directory[0].agents = false;
        model.agents.refresh = Some(Refresh {
            hooks: vec![RefreshHook {
                event: "prompt".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        assert_eq!(
            recommend(&model),
            Recommendation::RefreshAgents { broken: false }
        );

        let refresh = model.agents.refresh.as_mut().unwrap();
        refresh.hooks.clear();
        refresh.mcp.push(RefreshMcp {
            broken: true,
            ..Default::default()
        });
        assert_eq!(
            recommend(&model),
            Recommendation::RefreshAgents { broken: true }
        );
        model.review_count = Some(3);
        assert_eq!(recommend(&model), Recommendation::Review(3));
        model.live = false;
        assert_eq!(
            recommend(&model),
            Recommendation::Setup(OnboardingStep::Connection)
        );

        model.live = true;
        model.review_count = Some(0);
        model.agents.refresh = Some(Refresh::default());
        assert_eq!(recommend(&model), Recommendation::Agents("alpha".into()));
    }
}
