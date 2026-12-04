use super::access::entry_shared;
use super::state::{apply_hook, apply_pointer, caption, current_snippet, set_gate, word};
use super::*;

pub(super) fn configure(model: Signal<Model>) -> impl IntoElement {
    let mut client_tabs = tabs(model);
    for client in Client::all() {
        let label = move || -> SharedString {
            match client {
                Client::Agent(agent) => agent.label.into(),
                Client::Json => model.get().word(Msg::ClientJson).into(),
            }
        };
        client_tabs = client_tabs.add_fn(
            label,
            move || model.get().agents.client == client,
            move || {
                model.update(|m| {
                    m.agents.client = client;
                    m.agents.copied = false;
                })
            },
        );
    }
    let host_tabs = tabs(model)
        .add_fn(
            word(model, Msg::ClientOnWindows),
            move || !model.get().agents.inside_wsl,
            move || {
                model.update(|m| {
                    m.agents.inside_wsl = false;
                    m.agents.copied = false;
                })
            },
        )
        .add_fn(
            word(model, Msg::ClientInWsl),
            move || model.get().agents.inside_wsl,
            move || {
                model.update(|m| {
                    m.agents.inside_wsl = true;
                    m.agents.copied = false;
                })
            },
        );
    surface(model)
        .title_fn(move || {
            let m = model.get();
            format!("{} · {}", m.word(Msg::ConfigureFor), SERVER).into()
        })
        .child(
            view()
                .gap_3()
                .child(client_tabs)
                .child(
                    view()
                        .style_when(
                            move || model.get().connection.target != Target::Wsl,
                            |s| s.hidden(),
                        )
                        .child(host_tabs),
                )
                .child(
                    text(move || how_to(&model.get()))
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .child(
                    view()
                        .p_3()
                        .rounded(px(scale::radius::CONTROL))
                        .border_1()
                        .border_color(move || palette(model).hairline)
                        .bg(move || palette(model).background)
                        .child(
                            text(move || current_snippet(&model.get()).unwrap_or_default())
                                .font_family(crate::ui::fonts::UI_MONO)
                                .text_size(px(scale::text::CAPTION)),
                        ),
                )
                .child(
                    view().flex_row().items_center().gap_2().child(
                        ui::copy_button(
                            model,
                            move || model.get().word(Msg::CopyConfig).into(),
                            move || model.get().word(Msg::CopiedConfig).into(),
                            move || {
                                let Some(text) = current_snippet(&model.get()) else {
                                    return false;
                                };
                                drop(set_clipboard(text));
                                model.update(|m| m.agents.copied = true);
                                true
                            },
                        )
                        .variant(ButtonVariant::Primary)
                        .disabled(move || current_snippet(&model.get()).is_none())
                        .loading(move || model.get().agents.busy),
                    ),
                )
                .child(caption(model, |m| {
                    let launch = m.agents.launch.as_ref()?;
                    if launch.executable.is_none() {
                        Some(Msg::McpNoExecutable)
                    } else if !launch.shared {
                        Some(Msg::McpNotShared)
                    } else {
                        None
                    }
                }))
                .child(caption(model, |_| Some(Msg::McpRestartNote)))
                .child(
                    text(move || {
                        let m = model.get();
                        m.agents
                            .error
                            .as_deref()
                            .map(|e| m.failure_words(e))
                            .unwrap_or_default()
                    })
                    .text_size(px(scale::text::CAPTION))
                    .text_color(move || palette(model).error),
                ),
        )
}

/// The detail line of a hook tile.
pub(super) fn hook_detail(m: &Model, vendor: &str, event: &str) -> String {
    let Some(hooks) = m.agents.hooks.as_ref() else {
        return m.word(Msg::TileOff).into();
    };
    if !hooks.available {
        return m.word(Msg::HookUnavailable).into();
    }
    let Some(h) = hooks.of(vendor, event) else {
        return m.word(Msg::TileOff).into();
    };
    if h.malformed {
        return m.word(Msg::HookMalformed).replace("{file}", &h.file);
    }
    if !h.installed {
        return m.word(Msg::TileOff).into();
    }
    if event == "prompt" && h.broken {
        return m.word(Msg::HookBroken).into();
    }
    if !h.current {
        return m.word(Msg::HookOutdated).into();
    }
    if event == "pre_tool" && !active_entry(m).is_some_and(|e| e.gate) {
        return m.word(Msg::GateHookNeedsGate).into();
    }
    m.word(if vendor == "codex" {
        Msg::HookOnCodex
    } else if event == "post_read" {
        Msg::ReadHookOn
    } else if event == "pre_compact" {
        Msg::CompactHookOn
    } else if event == "prompt" {
        Msg::PromptHookOn
    } else if event == "pre_tool" {
        Msg::GateHookOn
    } else {
        Msg::HookOn
    })
    .replace("{file}", &h.file)
}

pub(super) fn agent_switch_row(
    model: Signal<Model>,
    title: impl Fn() -> SharedString + 'static,
    detail: impl Fn() -> SharedString + 'static,
    control: impl IntoElement,
    divided: bool,
) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_3()
        .py_2()
        .style_when(move || divided, |s| s.border_t_1())
        .border_color(move || palette(model).hairline)
        .child(
            view()
                .flex_1()
                .min_w(px(160.0))
                .gap_0p5()
                .child(text(title).font_weight(FontWeight::MEDIUM))
                .child(
                    text(detail)
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        )
        .child(control)
}

pub(super) fn hook_tile(
    model: Signal<Model>,
    agent: &'static Agent,
    event: &'static str,
    feature_title: Msg,
) -> impl IntoElement {
    let vendor = agent.name;
    let installed = move || {
        model
            .get()
            .agents
            .hooks
            .as_ref()
            .and_then(|h| h.of(vendor, event))
            .is_some_and(|h| h.installed)
    };
    let spoken = match event {
        "pre_tool" => Msg::GateHookSpoken,
        "post_read" => Msg::ReadHookSpoken,
        "pre_compact" => Msg::CompactHookSpoken,
        "prompt" => Msg::PromptHookSpoken,
        _ => Msg::HookSpoken,
    };
    let label = move || {
        let m = model.get();
        m.word(spoken).replace("{name}", agent.label).into()
    };
    let disabled = move || {
        let m = model.get();
        m.agents.hook_busy.is_some()
            || m.agents
                .hooks
                .as_ref()
                .is_none_or(|h| !h.available || h.of(vendor, event).is_none_or(|s| s.malformed))
    };
    let change = move |on| apply_hook(model, vendor, event, on);
    let control = match (event, vendor) {
        ("prompt", "claude") => Some("agents.prompt.claude"),
        ("prompt", "qoder") => Some("agents.prompt.qoder"),
        ("prompt", "qoder_cn") => Some("agents.prompt.qoder-cn"),
        ("prompt", "workbuddy") => Some("agents.prompt.workbuddy"),
        ("prompt", "workbuddy_ai") => Some("agents.prompt.workbuddy-ai"),
        ("prompt", "codebuddy") => Some("agents.prompt.codebuddy"),
        _ => None,
    };
    agent_switch_row(
        model,
        word(model, feature_title),
        move || {
            let m = model.get();
            let status = hook_detail(&m, vendor, event);
            if event == "prompt" {
                format!("{status} · {}", m.word(Msg::PromptHookHelp)).into()
            } else {
                status.into()
            }
        },
        if let Some(id) = control {
            ui::switch_id(model, id, label, installed, disabled, change).into_element()
        } else {
            ui::switch(model, label, installed, disabled, change).into_element()
        },
        true,
    )
}

/// Whether the pre-tool gate answers for the project (`project.gate`).
pub(super) fn gate_row(model: Signal<Model>) -> impl IntoElement {
    let m = model.get_untracked();
    let Some(entry) = active_entry(&m) else {
        return view().into_element();
    };
    let on = entry.gate;
    let name = entry.name.clone();
    let spoken = entry.label.clone().unwrap_or_else(|| entry.name.clone());
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .pt_2()
        .border_t_1()
        .border_color(move || palette(model).hairline)
        .child(
            view()
                .flex_1()
                .min_w(px(160.0))
                .gap_0p5()
                .child(text(word(model, Msg::GateRowTitle)).font_weight(FontWeight::MEDIUM))
                .child(
                    text(m.word(if on { Msg::GateOn } else { Msg::GateOff }))
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        )
        .child(ui::switch(
            model,
            move || {
                model
                    .get()
                    .word(Msg::GateSwitch)
                    .replace("{name}", &spoken)
                    .into()
            },
            move || on,
            move || model.get().agents.busy || !entry_shared(&model.get()),
            move |enabled| set_gate(model, name.clone(), enabled),
        ))
        .into_element()
}

pub(super) fn pointer_tile(model: Signal<Model>) -> impl IntoElement {
    let state = move || {
        model
            .get()
            .agents
            .pointer
            .as_ref()
            .and_then(|p| p.state.clone())
            .unwrap_or_default()
    };
    agent_switch_row(
        model,
        word(model, Msg::FeatureAgentsMd),
        move || {
            let m = model.get();
            let key = match m.agents.pointer.as_ref() {
                Some(p) if p.malformed => Msg::PointerMalformed,
                Some(p) if p.state.as_deref() == Some("current") => Msg::PointerTileOn,
                Some(p) if p.state.as_deref() == Some("outdated") => Msg::PointerTileOutdated,
                _ => Msg::TileOff,
            };
            m.word(key).into()
        },
        ui::switch(
            model,
            word(model, Msg::PointerSpoken),
            move || state() != "absent" && !state().is_empty(),
            move || {
                let m = model.get();
                m.agents.pointer_busy || m.agents.pointer.as_ref().is_none_or(|p| p.malformed)
            },
            move |on| {
                if on {
                    model.update(|m| m.agents.pointer_dialog = Some(true));
                } else {
                    apply_pointer(model, false);
                }
            },
        ),
        false,
    )
}

/// Precept's lines in `.git/info/exclude` that keep Qoder's project file
/// (it names this machine's paths) out of commits.
pub(super) fn exclude_tile(model: Signal<Model>) -> impl IntoElement {
    let on = move || {
        model
            .get()
            .agents
            .exclude
            .as_ref()
            .and_then(|e| e.state.clone())
            .is_some_and(|state| state != "absent")
    };
    agent_switch_row(
        model,
        word(model, Msg::FeatureGitExclude),
        move || {
            let m = model.get();
            let key = match m.agents.exclude.as_ref() {
                Some(e) if !e.supported => Msg::ExcludeUnsupported,
                Some(e) if e.malformed => Msg::ExcludeMalformed,
                Some(e) if e.git() == Some("tracked") => Msg::ExcludeTileTracked,
                Some(e) if e.state.as_deref() == Some("current") => Msg::ExcludeTileOn,
                Some(e) if e.state.as_deref() == Some("outdated") => Msg::PointerTileOutdated,
                Some(e) if e.git() == Some("ignored") => Msg::ExcludeTileIgnored,
                Some(e) if e.git() == Some("not_ignored") => Msg::ExcludeTileExposed,
                _ => Msg::TileOff,
            };
            m.word(key).into()
        },
        ui::switch(
            model,
            word(model, Msg::ExcludeSpoken),
            on,
            move || {
                let m = model.get();
                m.agents.exclude_busy
                    || m.agents
                        .exclude
                        .as_ref()
                        .is_none_or(|e| e.malformed || !e.supported)
            },
            move |on| {
                if on {
                    model.update(|m| m.agents.exclude_dialog = Some(true));
                } else {
                    model.update(|m| m.agents.exclude_dialog = Some(false));
                }
            },
        ),
        true,
    )
}

/// How to use the copied configuration: an agent's own note, or where its
/// file is when it has none.
fn how_to(m: &Model) -> String {
    let Client::Agent(agent) = m.agents.client else {
        return m.word(Msg::HowJson).into();
    };
    let own = match agent.name {
        "claude" => Some(Msg::HowClaude),
        "codex" => Some(Msg::HowCodex),
        "kimi" => Some(Msg::HowKimi),
        "antigravity" => Some(Msg::HowAntigravity),
        "qoder" => Some(Msg::HowQoder),
        "qoder_cn" => Some(Msg::HowQoderCn),
        "workbuddy" => Some(Msg::HowWorkBuddy),
        "workbuddy_ai" => Some(Msg::HowWorkBuddyAi),
        "codebuddy" => Some(Msg::HowCodeBuddy),
        _ => None,
    };
    match own {
        Some(key) => m.word(key).into(),
        None => m
            .word(Msg::HowMcpFile)
            .replace("{file}", &format!("~/{}", agent.mcp_file))
            .replace("{agent}", agent.label),
    }
}

/// Live connection level badge for one agent harness.
pub(super) fn level_badge(model: Signal<Model>, agent: &'static str) -> impl IntoElement {
    use precept_ui_core::mcp::Level;
    dynamic(move || {
        let m = model.get();
        let (msg, variant) = match m.agents.level(agent) {
            Some(Level::Full) => (Msg::LevelFull, BadgeVariant::Success),
            Some(Level::Hooks) => (Msg::LevelHooks, BadgeVariant::Info),
            Some(Level::Mcp) => (Msg::LevelMcp, BadgeVariant::Info),
            Some(Level::None) => (Msg::LevelNone, BadgeVariant::Neutral),
            None => (Msg::LevelUnknown, BadgeVariant::Neutral),
        };
        badge(model, m.word(msg)).variant(variant).into_element()
    })
}

/// Concise Overview summary of connected harnesses, with hairline rows and a
/// single muted note counting remaining available harnesses.
pub(crate) fn level_rows_summary(model: Signal<Model>) -> impl IntoElement {
    use precept_ui_core::mcp::Level;
    dynamic(move || {
        let m = model.get();
        let connected: Vec<&'static Agent> = AGENTS
            .iter()
            .filter(|a| {
                m.agents
                    .level(a.name)
                    .is_some_and(|level| level != Level::None)
            })
            .collect();
        let others = AGENTS.len().saturating_sub(connected.len());
        let mut shown = connected;
        if shown.is_empty() {
            shown = AGENTS.iter().take(3).collect();
        }
        let mut list = view()
            .gap_0()
            .children(shown.into_iter().enumerate().map(|(i, agent)| {
                view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .py_2()
                    .style_when(move || i > 0, |s| s.border_t_1())
                    .border_color(move || palette(model).hairline)
                    .child(text(agent.label).font_weight(FontWeight::MEDIUM))
                    .child(level_badge(model, agent.name))
            }));
        if others > 0 {
            let note = if m.locale == precept_ui_core::i18n::Locale::ZhCn {
                format!("其余 {others} 个工具可在“配置 → Agent 接入”中按需开启")
            } else {
                format!("{others} more harnesses available in Set up → Agents")
            };
            list = list.child(
                view()
                    .pt_2()
                    .border_t_1()
                    .border_color(move || palette(model).hairline)
                    .child(
                        text(note)
                            .text_size(px(scale::text::CAPTION))
                            .text_color(move || palette(model).muted),
                    ),
            );
        }
        list.into_element()
    })
}
