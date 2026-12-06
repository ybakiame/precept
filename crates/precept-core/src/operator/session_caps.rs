//! Operator-configurable per-project and per-session limits for work sessions.
//! All bounds are enforced daemon-side; existing persisted sessions above a
//! lowered cap remain readable while new additions past that cap are refused.
use serde::{Deserialize, Serialize};

/// Configurable work-session limits (with historical defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionCaps {
    /// Most sessions retained per project before older closed/continued sessions trim.
    pub max_sessions: usize,
    /// Most milestone/task items in one work session (and max dependencies per item).
    pub max_items: usize,
    /// Most distinct check claims retained per work session.
    pub max_claims: usize,
    /// Most session constraints kept on one work session.
    pub max_constraints: usize,
    /// Most takeovers recorded on one work session.
    pub max_takeovers: usize,
    /// Most active developer decisions in one work session.
    pub max_decisions: usize,
    /// Most superseded or landed decisions retained in one work session.
    pub max_inactive_decisions: usize,
}

impl SessionCaps {
    pub const DEFAULT_SESSIONS: usize = 20;
    pub const MIN_SESSIONS: usize = 1;
    pub const MAX_SESSIONS: usize = 200;

    pub const DEFAULT_ITEMS: usize = 36;
    pub const MIN_ITEMS: usize = 1;
    pub const MAX_ITEMS: usize = 200;

    pub const DEFAULT_CLAIMS: usize = 24;
    pub const MIN_CLAIMS: usize = 1;
    pub const MAX_CLAIMS: usize = 200;

    pub const DEFAULT_CONSTRAINTS: usize = 8;
    pub const MIN_CONSTRAINTS: usize = 1;
    pub const MAX_CONSTRAINTS: usize = 64;

    pub const DEFAULT_TAKEOVERS: usize = 16;
    pub const MIN_TAKEOVERS: usize = 1;
    pub const MAX_TAKEOVERS: usize = 64;

    pub const DEFAULT_DECISIONS: usize = 24;
    pub const MIN_DECISIONS: usize = 1;
    pub const MAX_DECISIONS: usize = 200;

    pub const DEFAULT_INACTIVE_DECISIONS: usize = 24;
    pub const MIN_INACTIVE_DECISIONS: usize = 0;
    pub const MAX_INACTIVE_DECISIONS: usize = 200;

    /// Returns `true` when every cap falls within its safe operational bounds.
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    /// Validates every cap against its allowed inclusive range.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(Self::MIN_SESSIONS..=Self::MAX_SESSIONS).contains(&self.max_sessions) {
            return Err("max_sessions out of range (1..=200)");
        }
        if !(Self::MIN_ITEMS..=Self::MAX_ITEMS).contains(&self.max_items) {
            return Err("max_items out of range (1..=200)");
        }
        if !(Self::MIN_CLAIMS..=Self::MAX_CLAIMS).contains(&self.max_claims) {
            return Err("max_claims out of range (1..=200)");
        }
        if !(Self::MIN_CONSTRAINTS..=Self::MAX_CONSTRAINTS).contains(&self.max_constraints) {
            return Err("max_constraints out of range (1..=64)");
        }
        if !(Self::MIN_TAKEOVERS..=Self::MAX_TAKEOVERS).contains(&self.max_takeovers) {
            return Err("max_takeovers out of range (1..=64)");
        }
        if !(Self::MIN_DECISIONS..=Self::MAX_DECISIONS).contains(&self.max_decisions) {
            return Err("max_decisions out of range (1..=200)");
        }
        if !(Self::MIN_INACTIVE_DECISIONS..=Self::MAX_INACTIVE_DECISIONS)
            .contains(&self.max_inactive_decisions)
        {
            return Err("max_inactive_decisions out of range (0..=200)");
        }
        Ok(())
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

impl Default for SessionCaps {
    fn default() -> Self {
        Self {
            max_sessions: Self::DEFAULT_SESSIONS,
            max_items: Self::DEFAULT_ITEMS,
            max_claims: Self::DEFAULT_CLAIMS,
            max_constraints: Self::DEFAULT_CONSTRAINTS,
            max_takeovers: Self::DEFAULT_TAKEOVERS,
            max_decisions: Self::DEFAULT_DECISIONS,
            max_inactive_decisions: Self::DEFAULT_INACTIVE_DECISIONS,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SessionCaps;

    #[test]
    fn defaults_and_bounds_validate() {
        let d = SessionCaps::default();
        assert_eq!(d.max_sessions, 20);
        assert_eq!(d.max_items, 36);
        assert_eq!(d.max_claims, 24);
        assert_eq!(d.max_constraints, 8);
        assert_eq!(d.max_takeovers, 16);
        assert_eq!(d.max_decisions, 24);
        assert_eq!(d.max_inactive_decisions, 24);
        assert!(d.is_valid());

        for bad in [
            SessionCaps {
                max_sessions: 0,
                ..d
            },
            SessionCaps {
                max_sessions: 201,
                ..d
            },
            SessionCaps { max_items: 0, ..d },
            SessionCaps {
                max_items: 201,
                ..d
            },
            SessionCaps { max_claims: 0, ..d },
            SessionCaps {
                max_claims: 201,
                ..d
            },
            SessionCaps {
                max_constraints: 0,
                ..d
            },
            SessionCaps {
                max_constraints: 65,
                ..d
            },
            SessionCaps {
                max_takeovers: 0,
                ..d
            },
            SessionCaps {
                max_takeovers: 65,
                ..d
            },
            SessionCaps {
                max_decisions: 0,
                ..d
            },
            SessionCaps {
                max_decisions: 201,
                ..d
            },
            SessionCaps {
                max_inactive_decisions: 201,
                ..d
            },
        ] {
            assert!(!bad.is_valid());
        }

        let min_inactive = SessionCaps {
            max_inactive_decisions: 0,
            ..d
        };
        assert!(min_inactive.is_valid());
    }
}
