use super::configuration::{configure, exclude_tile, hook_cell, pointer_tile};
use super::state::{apply_exclude, apply_pointer, apply_refresh, caption, mcp_cell, word};
use super::*;
use precept_ui_core::mcp::Level;
use ui::{ButtonSize, ChipVariant, Status, chip, list, list_row, list_surface, status_dot};

const MATRIX_COL: f32 = 86.0;

fn refresh_state(m: &Model, agent_name: &str) -> Option<bool> {
    let refresh = m.agents.refresh.as_ref()?;
    let mut found = false;
    let mut broken = false;
    for h in &refresh.hooks {
        if h.vendor == agent_name {
            found = true;
            broken |= h.broken;
        }
    }
    for e in &refresh.mcp {
        if e.client == agent_name {
            found = true;
            broken |= e.broken;
        }
    }
    found.then_some(broken)
}

/// Compact inline disclosure of outdated or broken entries when present,
/// paired with the header's Update entries action.
fn refresh_details(model: Signal<Model>) -> impl IntoElement {
    dynamic(move || {
        let m = model.get();
        let Some(r) = m.agents.refresh.clone().filter(|r| r.count() > 0) else {
            return crate::ui::nothing();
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
                    .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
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
                    .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                    .text_color(move || palette(model).text),
            );
        }
        let broken = r.broken();
        list(model)
            .row(
                list_row(model).warning_tint().align_start().child(
                    view()
                        .flex_1()
                        .min_w_0()
                        .gap_1p5()
                        .child(text(title).font_weight(FontWeight::SEMIBOLD).text_color(
                            move || {
                                if broken {
                                    palette(model).error
                                } else {
                                    palette(model).warning
                                }
                            },
                        ))
                        .child(
                            text(m.word(Msg::RefreshBody))
                                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                                .text_color(move || palette(model).muted),
                        )
                        .child(lines)
                        .child(
                            text(move || {
                                model.get().agents.refresh_error.clone().unwrap_or_default()
                            })
                            .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                            .text_color(move || palette(model).error),
                        ),
                ),
            )
            .into_element()
    })
}

fn is_connected(m: &Model, agent: &Agent) -> bool {
    let mcp_installed = m.agents.mcp.as_ref().is_some_and(|entries| {
        entries
            .clients
            .iter()
            .any(|e| e.installed && e.client == agent.name)
    });
    let hook_installed = m.agents.hooks.as_ref().is_some_and(|hooks| {
        [
            "session_start",
            "pre_tool",
            "post_read",
            "pre_compact",
            "prompt",
        ]
        .into_iter()
        .any(|event| hooks.of(agent.name, event).is_some_and(|h| h.installed))
    });
    mcp_installed || hook_installed
}

fn not_supported_cell(model: Signal<Model>) -> AnyElement {
    view()
        .w(px(MATRIX_COL))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .accessible(true)
        .label(move || model.get().word(Msg::AgentsMatrixNotSupported))
        .child(
            text("—")
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
        .into_element()
}

fn matrix_header(model: Signal<Model>, m: &Model) -> AnyElement {
    let col = |msg: Msg| {
        view()
            .w(px(MATRIX_COL))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .px_1()
            .child(
                text(m.word(msg))
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || palette(model).muted),
            )
    };
    view()
        .w_full()
        .flex_row()
        .items_center()
        .px_4()
        .py_2p5()
        .child(
            view().flex_1().min_w(px(148.0)).child(
                text(m.word(Msg::AgentsMatrixColHarness))
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || palette(model).muted),
            ),
        )
        .child(col(Msg::AgentsMatrixColMcp))
        .child(col(Msg::AgentsMatrixColBriefing))
        .child(col(Msg::AgentsMatrixColGate))
        .child(col(Msg::AgentsMatrixColRead))
        .child(col(Msg::AgentsMatrixColCompact))
        .child(col(Msg::AgentsMatrixColCorrection))
        .into_element()
}

fn matrix_row(model: Signal<Model>, agent: &'static Agent) -> AnyElement {
    let name = agent.name;
    let status = computed(move || {
        let m = model.get();
        let refresh = refresh_state(&m, name);
        let level = m.agents.level(name);
        let dot = if let Some(broken) = refresh {
            if broken {
                Status::Down
            } else {
                Status::Warning
            }
        } else {
            match level {
                Some(Level::Full | Level::Hooks | Level::Mcp) => Status::Ok,
                _ => Status::Idle,
            }
        };
        let caption_msg = if let Some(broken) = refresh {
            if broken {
                Msg::DashboardAgentBroken
            } else {
                Msg::DashboardAgentOutdated
            }
        } else {
            match level {
                Some(Level::Full) => Msg::LevelFull,
                Some(Level::Hooks) => Msg::LevelHooks,
                Some(Level::Mcp) => Msg::LevelMcp,
                Some(Level::None) => Msg::LevelNone,
                None => Msg::LevelUnknown,
            }
        };
        (dot, caption_msg, refresh.is_some())
    });

    let harness_cell = view()
        .flex_1()
        .min_w(px(148.0))
        .flex_row()
        .items_center()
        .gap_2p5()
        .child(status_dot(model, move || status.get().0))
        .child(
            view()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(text(agent.label).font_weight(FontWeight::MEDIUM))
                .child(
                    text(move || model.get().word(status.get().1))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || {
                            let (dot, _, warn) = status.get();
                            let p = palette(model);
                            if dot == Status::Down {
                                p.error
                            } else if warn {
                                p.warning
                            } else {
                                p.muted
                            }
                        }),
                ),
        );

    let full_cells: [AnyElement; 3] = if agent.full_events {
        [
            hook_cell(model, agent, "post_read", MATRIX_COL),
            hook_cell(model, agent, "pre_compact", MATRIX_COL),
            hook_cell(model, agent, "prompt", MATRIX_COL),
        ]
    } else {
        [
            not_supported_cell(model),
            not_supported_cell(model),
            not_supported_cell(model),
        ]
    };

    view()
        .w_full()
        .flex_row()
        .items_center()
        .px_4()
        .py_2p5()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .child(harness_cell)
        .child(mcp_cell(model, agent, MATRIX_COL))
        .child(hook_cell(model, agent, "session_start", MATRIX_COL))
        .child(hook_cell(model, agent, "pre_tool", MATRIX_COL))
        .children(full_cells)
        .into_element()
}

/// Per-agent integrations rendered as a single harness matrix with an inline
/// "Not set up" chip footer, followed by Repository integrations and folded
/// manual setup.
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

    let update_button = dynamic(move || {
        let m = model.get();
        let count = m.agents.refresh.as_ref().map_or(0, |r| r.count());
        if count == 0 {
            return crate::ui::nothing();
        }
        let broken = m.agents.refresh.as_ref().is_some_and(|r| r.broken());
        button(model, "")
            .test_id("agents-refresh-apply")
            .label_fn(word(model, Msg::RefreshApply))
            .variant(if broken {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Default
            })
            .size(ButtonSize::Small)
            .loading(move || model.get().agents.refresh_busy)
            .on_press(move || apply_refresh(model))
            .into_element()
    });

    let matrix_card = dynamic(move || {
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
        let mut table = list_surface(model)
            .test_id("agents.matrix")
            .child(matrix_header(model, &m));
        for agent in active_agents {
            table = table.child(matrix_row(model, agent));
        }
        if !available_agents.is_empty() {
            let mut footer = view()
                .w_full()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .px_4()
                .py_2p5()
                .border_t_1()
                .border_color(move || palette(model).hairline)
                .bg(move || palette(model).inset.opacity(0.40))
                .child(
                    text(m.word(Msg::AgentsMatrixNotSetUp))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                );
            for agent in available_agents {
                let name = agent.name;
                let id = format!("agents.add.{}", agent.name.replace('_', "-"));
                let spoken = m
                    .word(Msg::AgentsMatrixAddSpoken)
                    .replace("{name}", agent.label);
                footer = footer.child(
                    chip(model, agent.label)
                        .variant(ChipVariant::Add)
                        .test_id(id)
                        .trailing_icon(icons::PLUS)
                        .spoken(move || spoken.clone().into())
                        .on_press(move || {
                            expanded.update(|set| {
                                set.insert(name);
                            });
                        }),
                );
            }
            table = table.child(footer);
        }
        table.into_element()
    });

    let harnesses_section = ui::section_fn(model, word(model, Msg::AgentsHarnessesHeading))
        .trailing(update_button)
        .child(refresh_details(model))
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
            .style_when(
                move || {
                    let m = model.get();
                    m.agents.hooks_error.is_none()
                        && m.agents.pointer_error.is_none()
                        && m.agents.exclude_error.is_none()
                },
                |s| s.hidden(),
            )
            .text_size(scale::text::sized(scale::text::CAPTION))
            .text_color(move || palette(model).error),
        )
        .child(matrix_card)
        .child(qoder_git_warning(model))
        .child(
            text(word(model, Msg::AgentsMatrixFootnote))
                .text_size(scale::text::sized(scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        );

    let repo_section = ui::section_fn(model, word(model, Msg::AgentsRepoHeading))
        .child(
            list(model)
                .row(pointer_tile(model))
                .row(exclude_tile(model)),
        )
        // A footnote like the matrix's: muted caption, the command in mono.
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_1p5()
                .child(
                    text(move || model.get().word(Msg::OtherAgentsShort))
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .child(
                    text("precept skill --out <skills>/precept-connect")
                        .font_family(crate::ui::fonts::UI_MONO)
                        .text_size(scale::text::sized(scale::text::CAPTION))
                        .text_color(move || palette(model).text),
                ),
        );

    view().gap_6().child(harnesses_section).child(repo_section)
}

/// Under the matrix: a warning while Qoder's project file, which names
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
        .text_size(scale::text::sized(scale::text::CAPTION))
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
            .text_size(scale::text::sized(scale::text::CAPTION))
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
                    .text_size(scale::text::sized(scale::text::CAPTION)),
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
                    .text_size(scale::text::sized(scale::text::CAPTION)),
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
