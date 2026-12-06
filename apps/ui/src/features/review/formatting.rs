use super::*;

pub(super) fn scope_label(locale: Locale, scope: &Scope) -> String {
    match scope {
        Scope::Global => tr(locale, Msg::ReviewScopeGlobal).into(),
        Scope::Project { name } => tr(locale, Msg::ReviewScopeProject).replace("{name}", name),
    }
}
/// Who a record comes from, in the operator's words.
pub(super) fn origin_label(locale: Locale, origin: Origin) -> &'static str {
    tr(
        locale,
        match origin {
            Origin::Operator => Msg::OriginOperatorShort,
            Origin::Agent => Msg::OriginAgentShort,
        },
    )
}
/// A record's origin as a small badge: who, with its glyph.
pub(super) fn decision_word(locale: Locale, action: DecisionAction) -> &'static str {
    match action {
        DecisionAction::Confirm => tr(locale, Msg::DecisionConfirm),
        DecisionAction::Reject => tr(locale, Msg::DecisionReject),
        DecisionAction::Deprecate => tr(locale, Msg::DecisionDeprecate),
        DecisionAction::Demote => tr(locale, Msg::DecisionDemote),
        DecisionAction::Delete => tr(locale, Msg::DecisionDelete),
        DecisionAction::Enable => tr(locale, Msg::DecisionEnable),
        DecisionAction::Disable => tr(locale, Msg::DecisionDisable),
        DecisionAction::Replace => tr(locale, Msg::DecisionReplace),
    }
}
pub(super) fn channel_word(locale: Locale, channel: Channel) -> &'static str {
    match channel {
        Channel::Cli => tr(locale, Msg::ChannelCli),
        Channel::Desktop => tr(locale, Msg::ChannelDesktop),
        Channel::Agent => tr(locale, Msg::ChannelAgent),
    }
}
pub(super) fn switch_label(
    locale: Locale,
    switch: precept_ui_core::operator::AgentMaintainSwitch,
) -> &'static str {
    match switch {
        precept_ui_core::operator::AgentMaintainSwitch::ProjectConventions => {
            tr(locale, Msg::AgentSwitchProjectConventions)
        }
        precept_ui_core::operator::AgentMaintainSwitch::PersonalPreferences => {
            tr(locale, Msg::AgentSwitchPersonalPreferences)
        }
    }
}
/// The displayed preview never reveals the full digest without deliberate
/// expansion. The immutable mutation/request bytes remain untouched.
pub(super) fn review_literal(review: &Review, expanded: bool, value: &str) -> Vec<String> {
    if !expanded && let Some(record) = &review.record {
        let prefix = record.proposal_digest.chars().take(16).collect::<String>();
        return literal(&value.replace(&record.proposal_digest, &format!("{prefix}…")));
    }
    literal(value)
}
/// Preserve all record characters for review; make control/bidi content visible.
/// Whether `s` holds characters that could disguise what it says (control
/// characters other than line breaks and tabs, bidirectional overrides): it
/// is then shown escaped, never rendered.
pub(super) fn disguising(s: &str) -> bool {
    s.chars().any(|c| {
        (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })
}
pub(super) fn literal(s: &str) -> Vec<String> {
    let escaped: String = s
        .chars()
        .flat_map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect();
    escaped
        .chars()
        .collect::<Vec<_>>()
        .chunks(120)
        .map(|c| c.iter().collect())
        .collect()
}
