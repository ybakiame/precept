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
            m.word(match v {
                "codex" => Msg::TileCodex,
                "kimi" => Msg::TileKimi,
                "antigravity" => Msg::TileAntigravity,
                "qoder" => Msg::TileQoder,
                "qoder_cn" => Msg::TileQoderCn,
                "workbuddy" => Msg::TileWorkBuddy,
                "workbuddy_ai" => Msg::TileWorkBuddyAi,
                "codebuddy" => Msg::TileCodeBuddy,
                _ => Msg::TileClaude,
            })
            .to_owned()
        };
        let event = |e: &str| {
            m.word(match e {
                "pre_tool" => Msg::FeaturePreToolGate,
                "post_read" => Msg::FeaturePostRead,
                "pre_compact" => Msg::FeaturePreCompact,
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

fn agent_card_header(model: Signal<Model>, agent: &'static str, title: Msg) -> impl IntoElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            text(word(model, title))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(scale::text::SUBTITLE)),
        )
        .child(level_badge(model, agent))
}

/// A Claude-shaped harness: MCP plus the session-start, gate, post-read and
/// pre-compact hooks (Claude Code, Qoder, Qoder CN, WorkBuddy, WorkBuddy AI and
/// CodeBuddy read the same shape).
fn full_agent_card(model: Signal<Model>, vendor: &'static str, title: Msg) -> impl IntoElement {
    surface(model)
        .child(agent_card_header(model, vendor, title))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(mcp_tile(model, vendor, title))
                .child(hook_tile(
                    model,
                    vendor,
                    "session_start",
                    Msg::FeatureSessionStart,
                    title,
                ))
                .child(hook_tile(
                    model,
                    vendor,
                    "pre_tool",
                    Msg::FeaturePreToolGate,
                    title,
                ))
                .child(hook_tile(
                    model,
                    vendor,
                    "post_read",
                    Msg::FeaturePostRead,
                    title,
                ))
                .child(hook_tile(
                    model,
                    vendor,
                    "pre_compact",
                    Msg::FeaturePreCompact,
                    title,
                )),
        )
}

fn standard_agent_card(model: Signal<Model>, vendor: &'static str, title: Msg) -> impl IntoElement {
    surface(model)
        .child(agent_card_header(model, vendor, title))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
                .child(mcp_tile(model, vendor, title))
                .child(hook_tile(
                    model,
                    vendor,
                    "session_start",
                    Msg::FeatureSessionStart,
                    title,
                ))
                .child(hook_tile(
                    model,
                    vendor,
                    "pre_tool",
                    Msg::FeaturePreToolGate,
                    title,
                )),
        )
}

/// Per-agent integrations grouped by agent card, followed by shared repository
/// integration and concise instructions for other agents.
pub(super) fn integrations(model: Signal<Model>) -> impl IntoElement {
    let qoder_pair = view()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(view().flex_1().min_w(px(340.0)).child(full_agent_card(
            model,
            "qoder",
            Msg::TileQoder,
        )))
        .child(view().flex_1().min_w(px(340.0)).child(full_agent_card(
            model,
            "qoder_cn",
            Msg::TileQoderCn,
        )));
    let pair = view()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(view().flex_1().min_w(px(340.0)).child(standard_agent_card(
            model,
            "codex",
            Msg::TileCodex,
        )))
        .child(view().flex_1().min_w(px(340.0)).child(standard_agent_card(
            model,
            "antigravity",
            Msg::TileAntigravity,
        )))
        .child(view().flex_1().min_w(px(340.0)).child(standard_agent_card(
            model,
            "kimi",
            Msg::TileKimi,
        )));
    let workbuddy_row = view()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap_4()
        .child(view().flex_1().min_w(px(340.0)).child(full_agent_card(
            model,
            "workbuddy",
            Msg::TileWorkBuddy,
        )))
        .child(view().flex_1().min_w(px(340.0)).child(full_agent_card(
            model,
            "workbuddy_ai",
            Msg::TileWorkBuddyAi,
        )))
        .child(view().flex_1().min_w(px(340.0)).child(full_agent_card(
            model,
            "codebuddy",
            Msg::TileCodeBuddy,
        )));
    let shared = surface(model)
        .title_fn(word(model, Msg::SharedIntegrationsTitle))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_2()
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
        .child(full_agent_card(model, "claude", Msg::TileClaude))
        .child(qoder_pair)
        .child(qoder_git_warning(model))
        .child(pair)
        .child(workbuddy_row)
        .child(shared)
}

/// Under the Qoder cards: a warning while Qoder's project file, which names
/// this machine's paths, is installed and a commit could include it.
fn qoder_git_warning(model: Signal<Model>) -> impl IntoElement {
    let message = move || {
        let m = model.get();
        let installed = m.agents.mcp.as_ref().is_some_and(|entries| {
            entries
                .clients
                .iter()
                .any(|e| matches!(e.client.as_str(), "qoder" | "qoder_cn") && e.installed)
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
            .font_family("monospace")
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
                    .font_family("monospace")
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
                    .font_family("monospace")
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
