use super::access::entry_shared;
use super::state::{apply_hook, apply_pointer, caption, current_snippet, set_gate, word};
use super::*;
use ui::tabs;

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

pub(super) fn hook_cell(
    model: Signal<Model>,
    agent: &'static Agent,
    event: &'static str,
    width: f32,
) -> AnyElement {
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
    let slug = vendor.replace('_', "-");
    let event_slug = match event {
        "session_start" => "session",
        "pre_tool" => "gate",
        "post_read" => "read",
        "pre_compact" => "compact",
        "prompt" => "prompt",
        other => other,
    };
    let control_id = format!("agents.{event_slug}.{slug}");
    let status = computed(move || {
        let m = model.get();
        let Some(h) = m.agents.hooks.as_ref().and_then(|h| h.of(vendor, event)) else {
            return (ui::Status::Idle, Msg::AgentsMatrixStatusOff);
        };
        if h.malformed {
            (ui::Status::Down, Msg::AgentsMatrixStatusMalformed)
        } else if !h.installed {
            (ui::Status::Idle, Msg::AgentsMatrixStatusOff)
        } else if event == "prompt" && h.broken {
            (ui::Status::Down, Msg::AgentsMatrixStatusBroken)
        } else if !h.current {
            (ui::Status::Warning, Msg::AgentsMatrixStatusOutdated)
        } else {
            (ui::Status::Ok, Msg::AgentsMatrixStatusOn)
        }
    });
    let cell = view()
        .w(px(width))
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap_1()
        .child(ui::switch_id(
            model, control_id, label, installed, disabled, change,
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(ui::status_dot(model, move || status.get().0))
                .child(
                    text(move || model.get().word(status.get().1))
                        .text_size(px(scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                ),
        );
    ui::with_tooltip(model, cell, move || {
        let m = model.get();
        let detail = hook_detail(&m, vendor, event);
        if event == "prompt" {
            format!("{detail} · {}", m.word(Msg::PromptHookHelp)).into()
        } else {
            detail.into()
        }
    })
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
    ui::list_row(model)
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
        .child(ui::switch_id(
            model,
            "agents.access.gate",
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
    ui::list_row(model)
        .child(
            view()
                .flex_1()
                .min_w(px(160.0))
                .gap_0p5()
                .child(text(word(model, Msg::FeatureAgentsMd)).font_weight(FontWeight::MEDIUM))
                .child(
                    text(move || {
                        let m = model.get();
                        let key = match m.agents.pointer.as_ref() {
                            Some(p) if p.malformed => Msg::PointerMalformed,
                            Some(p) if p.state.as_deref() == Some("current") => Msg::PointerTileOn,
                            Some(p) if p.state.as_deref() == Some("outdated") => {
                                Msg::PointerTileOutdated
                            }
                            _ => Msg::TileOff,
                        };
                        m.word(key)
                    })
                    .text_size(px(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
                ),
        )
        .child(ui::switch_id(
            model,
            "agents.repo.pointer",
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
        ))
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
    ui::list_row(model)
        .child(
            view()
                .flex_1()
                .min_w(px(160.0))
                .gap_0p5()
                .child(text(word(model, Msg::FeatureGitExclude)).font_weight(FontWeight::MEDIUM))
                .child(
                    text(move || {
                        let m = model.get();
                        let key = match m.agents.exclude.as_ref() {
                            Some(e) if !e.supported => Msg::ExcludeUnsupported,
                            Some(e) if e.malformed => Msg::ExcludeMalformed,
                            Some(e) if e.git() == Some("tracked") => Msg::ExcludeTileTracked,
                            Some(e) if e.state.as_deref() == Some("current") => Msg::ExcludeTileOn,
                            Some(e) if e.state.as_deref() == Some("outdated") => {
                                Msg::PointerTileOutdated
                            }
                            Some(e) if e.git() == Some("ignored") => Msg::ExcludeTileIgnored,
                            Some(e) if e.git() == Some("not_ignored") => Msg::ExcludeTileExposed,
                            _ => Msg::TileOff,
                        };
                        m.word(key)
                    })
                    .text_size(px(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
                ),
        )
        .child(ui::switch_id(
            model,
            "agents.repo.exclude",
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
        ))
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
