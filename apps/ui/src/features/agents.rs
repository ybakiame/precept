//! Agents (MCP): per-project external agent sharing, per-harness integrations
//! and recent agent activity for the currently selected workspace.
//!
//! `precept-mcp` is a stdio program the client starts itself (no port, no
//! listener); the daemon writes each harness's entry. Agents outside the
//! catalog connect themselves with the `precept-connect` skill. Sharing is switched per project by the daemon (`project.agents`),
//! which withdraws or republishes that project's agent credential.
use crate::*;
use precept_ui_core::agents::{AGENTS, Agent, McpFormat};
use precept_ui_core::{
    ProjectEntry,
    connection::Target,
    i18n::Msg,
    mcp::{Exclude, Hooks, McpEntries, Pointer},
};
use tokens::palette;
use ui::{BadgeVariant, ButtonVariant, badge, button, scale, surface};

mod access;
mod configuration;
mod integrations;
mod preview;
mod recent;
mod state;

use access::project_access;
use integrations::integrations;
pub(crate) use integrations::{exclude_dialog, pointer_dialog};
pub(crate) use recent::{activity, activity_row};
pub(crate) use state::active_entry;
use state::word;
pub(crate) use state::{ensure_activity, fetch, load_activity, watch};

/// The optional agent step in the first-launch guide. It reuses the same
/// per-project switch and daemon guards as Access control.
pub(crate) fn onboarding(model: Signal<Model>) -> impl IntoElement {
    view()
        .gap_4()
        .child(
            text(move || model.with(|m| m.word(Msg::LaunchGuideAgentsBody)))
                .text_size(scale::text::sized(scale::text::BODY))
                .text_color(move || palette(model).muted),
        )
        .child(project_access(model))
        .child(
            view().items_start().child(
                badge(
                    model,
                    model.get_untracked().word(Msg::LaunchGuideAgentsOptional),
                )
                .variant(BadgeVariant::Neutral),
            ),
        )
}

pub(crate) fn page(model: Signal<Model>) -> impl IntoElement {
    scoped_page(model, false)
}
pub(crate) fn access_page(model: Signal<Model>) -> impl IntoElement {
    scoped_page(model, true)
}
fn has_project(m: &Model) -> bool {
    active_entry(m).is_some_and(|entry| m.selected_project.as_ref() == Some(&entry.name))
}

fn scoped_page(model: Signal<Model>, access: bool) -> impl IntoElement {
    let empty_state = dynamic(move || {
        let m = model.get();
        if !m.live {
            return surface(model)
                .child(
                    ui::empty(model, m.word(Msg::AgentsOfflineTitle))
                        .icon(icons::AGENTS)
                        .description(m.word(Msg::AgentsOfflineBody))
                        .action(
                            button(model, "")
                                .label_fn(word(model, Msg::GoToRuntimeChecks))
                                .variant(ButtonVariant::Primary)
                                .on_press(move || {
                                    shell::go_setup(model, precept_ui_core::SetupTab::Connection)
                                }),
                        ),
                )
                .into_element();
        }
        if access && !has_project(&m) {
            return surface(model)
                .child(
                    ui::empty(model, m.word(Msg::AgentsNeedsProject))
                        .icon(icons::AGENTS)
                        .description(m.word(Msg::AgentsNeedsProjectHelp))
                        .action(
                            button(model, "")
                                .label_fn(word(model, Msg::GoToWorkspaces))
                                .variant(ButtonVariant::Primary)
                                .on_press(move || {
                                    shell::go_setup(model, precept_ui_core::SetupTab::Workspaces)
                                }),
                        ),
                )
                .into_element();
        }
        crate::ui::nothing()
    });
    view()
        .gap_4()
        .max_w(px(scale::layout::CONTENT_WIDE))
        .child(empty_state)
        .child(when(
            move || model.with(|m| m.live && (!access || has_project(m))),
            move || {
                if access {
                    view()
                        .gap_4()
                        .child(project_access(model))
                        .child(integrations::repository(model))
                } else {
                    view()
                        .gap_4()
                        .child(
                            ui::callout(model, word(model, Msg::HarnessHelp)).trailing(
                                button(model, "")
                                    .test_id("agents.project-access")
                                    .label_fn(move || {
                                        model
                                            .with(|m| {
                                                m.word(if has_project(m) {
                                                    Msg::ProjectAccess
                                                } else {
                                                    Msg::GoToWorkspaces
                                                })
                                            })
                                            .into()
                                    })
                                    .on_press(move || {
                                        if model.with(has_project) {
                                            shell::go(model, shell::Destination::ProjectAccess)
                                        } else {
                                            shell::go_setup(
                                                model,
                                                precept_ui_core::SetupTab::Workspaces,
                                            )
                                        }
                                    }),
                            ),
                        )
                        .child(integrations(model))
                }
            },
        ))
}
