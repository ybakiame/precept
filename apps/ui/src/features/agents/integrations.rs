use super::configuration::{configure, exclude_tile, hook_tile, level_badge, pointer_tile};
use super::state::{apply_exclude, apply_pointer, apply_refresh, caption, mcp_tile, word};
use super::*;

/// Entries in the agents' configuration that still name an older Precept
/// installation: what changes, and one action that updates them all.
fn refresh_banner(model: Signal<Model>) -> impl IntoElement {
    dynamic(move || {
        let m = model.get();
        let Some(r) = m.agents.refresh.clone().filter(|r| r.count() > 0) else {
            return view().into_element();
        };
        let agent = |v: &str| {
            precept_ui_core::agents::agent(v)
                .map_or(v, |a| a.label)
                .to_owned()
        };
        let event = |e: &str| {
            m.word(match e {
                "pre_tool" => Msg::FeaturePreToolGate,
                "post_read" => Msg::FeaturePostRead,
                "pre_compact" => Msg::FeaturePreCompact,
                "prompt" => Msg::FeaturePrompt,
                _ => Msg::FeatureSessionStart,
            })
            .to_owned()
        };
        let title = m
            .word(if r.broken() {
                Msg::RefreshBrokenTitle
            } else {
                Msg::RefreshTitle
            })
            .replace("{n}", &r.count().to_string());
        let mut lines = view().gap_1();
        for h in &r.hooks {
            let from = h
                .from
                .as_deref()
                .map(precept_ui_core::mcp::Refresh::program)
                .unwrap_or("?");
            let line = m
                .word(Msg::RefreshLine)
                .replace("{agent}", &agent(&h.vendor))
                .replace("{project}", &h.project)
                .replace("{event}", &event(&h.event))
                .replace("{from}", from)
                .replace("{to}", precept_ui_core::mcp::Refresh::program(&h.to));
            lines = lines.child(
                text(line)
                    .text_size(px(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).text),
            );
        }
        for e in &r.mcp {
            let line = m
                .word(Msg::RefreshMcpLine)
                .replace("{agent}", &agent(&e.client))
                .replace("{project}", e.project.as_deref().unwrap_or("user"))
                .replace("{file}", &e.file);
            lines = lines.child(
                text(line)
                    .text_size(px(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).text),
            );
        }
        let broken = r.broken();
        view()
            .gap_2()
            .p_3()
            .rounded(px(ui::scale::radius::CONTROL))
            .border_1()
            .border_color(move || {
                if broken {
                    palette(model).error
                } else {
                    palette(model).warning
                }
            })
            .child(text(title).font_weight(FontWeight::SEMIBOLD))
            .child(
                text(m.word(Msg::RefreshBody))
                    .text_size(px(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            )
            .child(lines)
            .child(
                text(move || model.get().agents.refresh_error.clone().unwrap_or_default())
                    .text_size(px(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).error),
            )
            .child(
                view().flex_row().child(
                    button(model, "")
                        .label_fn(word(model, Msg::RefreshApply))
                        .variant(ButtonVariant::Primary)
                        .size(ui::ButtonSize::Small)
                        .test_id("agents-refresh-apply")
                        .loading(move || model.get().agents.refresh_busy)
                        .on_press(move || apply_refresh(model)),
                ),
            )
            .into_element()
    })
}

fn agent_card_header(model: Signal<Model>, agent: &'static Agent) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            text(agent.label)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(scale::text::SUBTITLE)),
        )
        .child(level_badge(model, agent.name))
}

/// One agent's card: MCP, the session-start and gate hooks and, for a harness
/// that reads Claude Code's full hook shape, the post-read, pre-compaction
/// and correction reminders.
fn agent_card(model: Signal<Model>, agent: &'static Agent) -> impl IntoElement {
    let mut tiles = view()
        .gap_0()
        .child(mcp_tile(model, agent))
        .child(hook_tile(
            model,
            agent,
            "session_start",
            Msg::FeatureSessionStart,
        ))
        .child(hook_tile(model, agent, "pre_tool", Msg::FeaturePreToolGate));
    if agent.full_events {
        tiles = tiles
            .child(hook_tile(model, agent, "post_read", Msg::FeaturePostRead))
            .child(hook_tile(
                model,
                agent,
                "pre_compact",
                Msg::FeaturePreCompact,
            ))
            .child(hook_tile(model, agent, "prompt", Msg::FeaturePrompt));
    }
    surface(model)
        .child(agent_card_header(model, agent))
        .child(tiles)
}

fn is_connected(m: &Model, agent: &Agent) -> bool {
    let mcp_installed = m.agents.mcp.as_ref().is_some_and(|entries| {
        entries
            .clients
            .iter()
            .any(|e| e.installed && e.client == agent.name)
    });
    let hook_installed = m.agents.hooks.as_ref().is_some_and(|hooks| {
        ["session_start", "prompt"]
            .into_iter()
            .any(|event| hooks.of(agent.name, event).is_some_and(|h| h.installed))
    });
    mcp_installed || hook_installed
}

/// Per-agent integrations grouped active-first (connected/expanded harnesses
/// in an active grid above a collapsed quiet directory for unused harnesses),
/// followed by shared repository integration and manual setup.
pub(super) fn integrations(model: Signal<Model>) -> impl IntoElement {
    let expanded = signal(std::collections::BTreeSet::<&'static str>::new());
    let active_names = computed(move || {
        let m = model.get();
        let open_set = expanded.get();
        let any_connected = AGENTS.iter().any(|agent| is_connected(&m, agent));
        let names: Vec<&'static str> = AGENTS
            .iter()
            .enumerate()
            .filter(|(idx, agent)| {
                is_connected(&m, agent)
                    || open_set.contains(agent.name)
                    || (!any_connected && *idx == 0)
            })
            .map(|(_, agent)| agent.name)
            .collect();
        (names, m.locale)
    });
    let active_section = dynamic(move || {
        let (names, _) = active_names.get();
        let m = model.get_untracked();
        let mut active_agents = Vec::new();
        let mut available_agents = Vec::new();
        for agent in AGENTS {
            if names.contains(&agent.name) {
                active_agents.push(agent);
            } else {
                available_agents.push(agent);
            }
        }
        let cards = view()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap_4()
            .children(active_agents.into_iter().map(|agent| {
                view()
                    .flex_1()
                    .min_w(px(380.0))
                    .child(agent_card(model, agent))
            }));
        let mut out = view().gap_4().child(
            view()
                .gap_2()
                .child(
                    text(m.word(Msg::AgentsConnectedHeading))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(scale::text::SUBTITLE)),
                )
                .child(cards),
        );
        if !available_agents.is_empty() {
            let heading = m
                .word(Msg::AgentsAvailableHeading)
                .replace("{n}", &available_agents.len().to_string());
            let mut grid = view().flex_row().flex_wrap().gap_2();
            for agent in available_agents {
                let name = agent.name;
                let spoken = format!("{} {}", m.word(Msg::AgentsConfigure), agent.label);
                grid = grid.child(
                    view()
                        .flex_1()
                        .min_w(px(230.0))
                        .p_3()
                        .rounded(px(scale::radius::CONTROL))
                        .border_1()
                        .border_color(move || palette(model).hairline)
                        .bg(move || ui::tokens::canvas_panel(model))
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            view()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(text(agent.label).font_weight(FontWeight::MEDIUM))
                                .child(view().items_start().child(level_badge(model, agent.name))),
                        )
                        .child(
                            button(model, "")
                                .label_fn(word(model, Msg::AgentsConfigure))
                                .spoken(move || spoken.clone().into())
                                .variant(ButtonVariant::Ghost)
                                .size(ui::ButtonSize::Small)
                                .on_press(move || {
                                    expanded.update(|set| {
                                        set.insert(name);
                                    });
                                }),
                        ),
                );
            }
            out = out.child(
                view()
                    .gap_2()
                    .child(
                        text(heading)
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(scale::text::SUBTITLE)),
                    )
                    .child(grid),
            );
        }
        out.into_element()
    });
    let shared = surface(model)
        .title_fn(word(model, Msg::SharedIntegrationsTitle))
        .child(
            view()
                .gap_0()
                .child(pointer_tile(model))
                .child(exclude_tile(model)),
        )
        .child({
            let shown = computed(move || model.get().locale);
            dynamic(move || {
                let _ = shown.get();
                let words = model.get_untracked().word(Msg::OtherAgentsShort).to_owned();
                ui::markdown_view(model, words).into_element()
            })
        });
    view()
        .gap_4()
        .child(refresh_banner(model))
        .child(
            text(move || {
                let m = model.get();
                m.agents
                    .hooks_error
                    .clone()
                    .or_else(|| m.agents.pointer_error.clone())
                    .or_else(|| m.agents.exclude_error.clone())
                    .unwrap_or_default()
            })
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).error),
        )
        .child(active_section)
        .child(qoder_git_warning(model))
        .child(shared)
}

/// Under the Qoder cards: a warning while Qoder's project file, which names
/// this machine's paths, is installed and a commit could include it.
fn qoder_git_warning(model: Signal<Model>) -> impl IntoElement {
    let message = move || {
        let m = model.get();
        let installed = m.agents.mcp.as_ref().is_some_and(|entries| {
            entries.clients.iter().any(|e| {
                e.installed
                    && precept_ui_core::agents::agent(&e.client)
                        .is_some_and(|a| a.mcp == McpFormat::QoderProject)
            })
        });
        let key = match m.agents.exclude.as_ref().and_then(|e| e.git()) {
            _ if !installed => None,
            Some("tracked") => Some(Msg::QoderGitTracked),
            Some("not_ignored") => Some(Msg::QoderGitExposed),
            _ => None,
        };
        key.map(|key| m.word(key).to_owned())
    };
    text(move || message().unwrap_or_default())
        .style_when(move || message().is_none(), |s| s.hidden())
        .text_size(px(scale::text::CAPTION))
        .text_color(move || palette(model).warning)
}

/// The exact hook command, for setting a hook up by hand.
pub(super) fn hook_command(model: Signal<Model>) -> impl IntoElement {
    view()
        .gap_1()
        .style_when(
            move || {
                model
                    .get()
                    .agents
                    .hooks
                    .as_ref()
                    .and_then(|h| h.hooks.first())
                    .is_none()
            },
            |s| s.hidden(),
        )
        .child(caption(model, |_| Some(Msg::IntegrationsCommand)))
        .child(
            text(move || {
                model
                    .get()
                    .agents
                    .hooks
                    .as_ref()
                    .and_then(|h| h.get("claude"))
                    .map(|h| {
                        h.command.replace(
                            "--vendor claude",
                            "--vendor <claude|codex|kimi|antigravity|qoder|qoder_cn|workbuddy|workbuddy_ai|codebuddy>",
                        )
                    })
                    .unwrap_or_default()
            })
            .font_family(crate::ui::fonts::UI_MONO)
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).muted),
        )
}

/// Manual setup, folded away: the MCP configuration to paste (for agents on
/// Windows or other clients) and the hook command.
pub(super) fn advanced(model: Signal<Model>) -> impl IntoElement {
    ui::disclosure_state(
        model,
        word(model, Msg::AdvancedSetup),
        word(model, Msg::AdvancedHint),
        model.get_untracked().agents.advanced_open,
        move |open| model.update(|m| m.agents.advanced_open = open),
        view()
            .gap_4()
            .child(configure(model))
            .child(surface(model).child(hook_command(model))),
    )
}

/// The pointer confirmation, previewing the exact block; a sibling of the
/// page's scroll region.
pub(crate) fn pointer_dialog(model: Signal<Model>) -> impl IntoElement {
    ui::dialog(model, "")
        .title_fn(move || {
            let m = model.get();
            m.word(if m.agents.pointer_dialog == Some(false) {
                Msg::PointerRemoveTitle
            } else {
                Msg::PointerAddTitle
            })
            .into()
        })
        .description_fn(move || {
            let m = model.get();
            m.word(if m.agents.pointer_dialog == Some(false) {
                Msg::PointerRemoveBody
            } else {
                Msg::PointerAddBody
            })
            .into()
        })
        .content_fn(move || {
            view()
                .style_when(
                    move || model.get().agents.pointer_dialog != Some(true),
                    |s| s.hidden(),
                )
                .p_3()
                .rounded(px(scale::radius::CONTROL))
                .border_1()
                .border_color(move || palette(model).hairline)
                .bg(move || palette(model).background)
                .child(
                    text(move || {
                        model
                            .get()
                            .agents
                            .pointer
                            .as_ref()
                            .map(|p| p.block.clone())
                            .unwrap_or_default()
                    })
                    .font_family(crate::ui::fonts::UI_MONO)
                    .text_size(px(scale::text::CAPTION)),
                )
                .into_element()
        })
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(move || {
            let m = model.get();
            m.word(if m.agents.pointer_dialog == Some(false) {
                Msg::RemoveConfirm
            } else {
                Msg::PointerApply
            })
            .into()
        })
        .confirm_disabled(move || model.get().agents.pointer_busy)
        .open(move || model.get().agents.pointer_dialog.is_some())
        .on_cancel(move || model.update(|m| m.agents.pointer_dialog = None))
        .on_confirm(move || {
            let add = model.get().agents.pointer_dialog == Some(true);
            apply_pointer(model, add)
        })
}

/// The exclude confirmation, previewing Precept's exact lines; a sibling of
/// the page's scroll region.
pub(crate) fn exclude_dialog(model: Signal<Model>) -> impl IntoElement {
    let removing = move || model.get().agents.exclude_dialog == Some(false);
    ui::dialog(model, "")
        .title_fn(move || {
            let m = model.get();
            m.word(if removing() {
                Msg::ExcludeRemoveTitle
            } else {
                Msg::ExcludeAddTitle
            })
            .into()
        })
        .description_fn(move || {
            let m = model.get();
            m.word(if removing() {
                Msg::ExcludeRemoveBody
            } else {
                Msg::ExcludeAddBody
            })
            .into()
        })
        .content_fn(move || {
            view()
                .style_when(removing, |s| s.hidden())
                .p_3()
                .rounded(px(scale::radius::CONTROL))
                .border_1()
                .border_color(move || palette(model).hairline)
                .bg(move || palette(model).background)
                .child(
                    text(move || {
                        model
                            .get()
                            .agents
                            .exclude
                            .as_ref()
                            .map(|e| e.block.clone())
                            .unwrap_or_default()
                    })
                    .font_family(crate::ui::fonts::UI_MONO)
                    .text_size(px(scale::text::CAPTION)),
                )
                .into_element()
        })
        .cancel_fn(word(model, Msg::Cancel))
        .confirm_fn(move || {
            let m = model.get();
            m.word(if removing() {
                Msg::RemoveConfirm
            } else {
                Msg::ExcludeApply
            })
            .into()
        })
        .confirm_disabled(move || model.get().agents.exclude_busy)
        .open(move || model.get().agents.exclude_dialog.is_some())
        .on_cancel(move || model.update(|m| m.agents.exclude_dialog = None))
        .on_confirm(move || {
            let add = model.get().agents.exclude_dialog == Some(true);
            apply_exclude(model, add)
        })
}
