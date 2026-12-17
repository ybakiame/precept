//! Minimal native operator panel; all business transitions live in shared::Model.
//! The Queue / Detail / History review workspace, the destructive delete tier and
//! their motion are rendered here from the one shared Model.
use crate::*;
use precept_ui_core::{
    connection::Target,
    i18n::{Locale, Msg, tr},
    operator::{
        Channel, Command, DecisionAction, DeleteArm, Origin, Pane, Review, ReviewMode, ReviewTab,
        Scope,
    },
    presentation::sanitize,
};
use shell::{card, word_action};
use tokens::palette;

mod actions;
mod delete;
mod detail;
mod dialogs;
mod formatting;
mod history;
mod import;
mod panel;
mod queue;
mod records;
#[cfg(test)]
mod tests;

use actions::{available, refresh, review, writable};
pub(crate) use detail::export_dialog;
pub(crate) use panel::panel;
pub(crate) use records::{global_tabs, rules_tabs};

fn inbox_personal(m: &Model) -> bool {
    if m.selected_project.is_none() {
        return true;
    }
    if m.operator.open && m.operator.mode == ReviewMode::Inbox {
        return m.operator.global;
    }
    match (m.review_count_personal, m.review_count_project) {
        (Some(0), Some(1..)) => false,
        (Some(1..), Some(0)) => true,
        _ => m.operator.global,
    }
}

pub(crate) fn open(model: Signal<Model>) {
    open_mode(model, ReviewMode::Inbox);
}
/// Opens Context on the pending queue or one of the reviewed scopes:
/// Personal (global records) or Project (the selected workspace).
pub(crate) fn open_mode(model: Signal<Model>, mode: ReviewMode) {
    let mut initial_method: Option<&'static str> = None;
    model.update(|m| {
        let global = match mode {
            ReviewMode::Inbox => inbox_personal(m),
            ReviewMode::Personal => true,
            ReviewMode::Project => false,
        };
        if global != m.operator.global
            || mode != m.operator.mode
            || (mode != ReviewMode::Inbox && m.operator.pane != Pane::Preferences)
        {
            m.operator.invalidate();
            m.operator.global = global;
            m.operator.after_id = 0;
        }
        if mode != ReviewMode::Inbox {
            m.operator.pane = Pane::Preferences;
        }
        // Reuse already-observed profile_info when idle so opening Review goes
        // straight to profile.review.queue (or profile.preferences.list) in one
        // roundtrip without invalidating an in-flight operator guard.
        if !m.operator.busy {
            if let Some(info) = m.profile_info.as_ref().cloned() {
                m.operator.info = Some(info);
            } else if !m.operator.open {
                m.operator.info = None;
            }
        }
        if m.operator.mode != mode {
            m.operator.batch.clear();
        }
        m.operator.mode = mode;
        m.operator.open = true;
        m.rules_builtin_open = false;
        m.settings = false;
        m.setup_open = false;
        m.sync_open = false;
        m.assess_page = false;
        m.agents_page = false;
        m.project_access_page = false;
        m.global_rules_tab = Default::default();
        m.sessions_page = false;
        m.memory_page = false;
        m.operator.review = None;
        m.operator.delete_arm = None;
        if m.operator.info.is_none() {
            if mode == ReviewMode::Inbox && m.operator.queue.is_none() {
                m.operator.follow_up = Some("profile.review.queue");
            }
            initial_method = Some("profile.info");
        } else if mode == ReviewMode::Inbox && m.operator.queue.is_none() {
            initial_method = Some("profile.review.queue");
        } else if mode != ReviewMode::Inbox && m.operator.page.is_none() {
            initial_method = Some("profile.preferences.list");
        }
    });
    // A snapshot completion changes the read guard. Starting an Operator read
    // before it settles would fence that reply and leave the workspace busy.
    if model.get().phase != precept_ui_core::Phase::Loading
        && let Some(method) = initial_method
    {
        refresh(model, method);
    }
}

/// Prepares the established Profile mutation review from the shared document.
pub(crate) fn prepare_document(model: Signal<Model>) -> bool {
    use precept_ui_core::rule_document::Destination;
    let m = model.get();
    let document = &m.rule_document;
    let global = document.draft.destination == Destination::Personal;
    if document.revision.is_none() {
        let info = m
            .profile_info
            .as_ref()
            .cloned()
            .or_else(|| m.operator.info.clone());
        model.update(|m| {
            if !m.operator.open || m.operator.global != global {
                m.operator.invalidate();
                m.operator.global = global;
                m.operator.after_id = 0;
                if m.operator.mode != ReviewMode::Inbox || !m.operator.open {
                    m.operator.mode = if global {
                        ReviewMode::Personal
                    } else {
                        ReviewMode::Project
                    };
                }
            }
            m.operator.info = info;
            m.operator.pane = Pane::Preferences;
            m.operator.open = true;
        });
    }
    review(
        model,
        if document.revision.is_some() {
            "revise"
        } else {
            "suggest"
        },
    );
    model.get().operator.review.is_some()
}
