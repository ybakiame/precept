use crate::i18n::Msg;
use precept_core::agents::Agent;

/// How a check came out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// Working as intended.
    Ok,
    /// Works, but something the operator likely wants to look at.
    Attention,
    /// Broken: agents miss context because of it.
    Problem,
    /// Deliberately not set up (a switch that is off).
    Off,
    /// Not observed (yet): never shown as a pass.
    Unknown,
}

/// Where a check's fix lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fix {
    Connection,
    Profile,
    Workspaces,
    Agents,
    ProjectAccess,
    Review,
    Memory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    /// The row's name; `{agent}` in it is the agent's label.
    pub title: Msg,
    pub agent: Option<&'static Agent>,
    pub level: Level,
    /// Localized, sanitized detail.
    pub detail: String,
    pub fix: Option<Fix>,
}

pub(super) fn check(
    title: Msg,
    level: Level,
    detail: impl Into<String>,
    fix: Option<Fix>,
) -> Check {
    Check {
        title,
        agent: None,
        level,
        detail: detail.into(),
        fix,
    }
}

impl Check {
    /// The row as one agent's: its label fills the title's `{agent}`.
    pub(super) fn for_agent(mut self, agent: &'static Agent) -> Self {
        self.agent = Some(agent);
        self
    }
    /// The row's name in `m`'s language.
    pub fn heading(&self, m: &crate::Model) -> String {
        let title = m.word(self.title);
        match self.agent {
            Some(agent) => title.replace("{agent}", agent.label),
            None => title.to_owned(),
        }
    }
}
