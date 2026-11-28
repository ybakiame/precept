use super::configuration::{configure, gate_row, group, hook_tile, levels, pointer_tile};
use super::state::{apply_pointer, apply_refresh, caption, mcp_tile, word};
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
                _ => Msg::TileClaude,
            })
            .to_owned()
        };
        let event = |e: &str| {
            m.word(match e {
                "pre_tool" => Msg::GateGroup,
                "post_read" => Msg::ReadGroup,
                "pre_compact" => Msg::CompactGroup,
                _ => Msg::HookGroup,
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

/// The integrations, by mechanism: MCP tools, the session-start briefing and
/// the AGENTS.md pointer. One switch per agent each.
pub(super) fn integrations(model: Signal<Model>) -> impl IntoElement {
    let row = || view().flex_row().flex_wrap().gap_2();
    surface(model)
        .title_fn(word(model, Msg::IntegrationsTitle))
        .child(caption(model, |_| Some(Msg::IntegrationsHelp)))
        // The commands it names read as code, not as raw backticks.
        .child({
            let shown = computed(move || model.get().locale);
            dynamic(move || {
                let _ = shown.get();
                let words = model.get_untracked().word(Msg::OtherAgents).to_owned();
                ui::markdown_view(model, words).into_element()
            })
        })
        .child(refresh_banner(model))
        .child(levels(model))
        .child(group(
            model,
            Msg::McpGroup,
            Msg::McpSummary,
            Msg::McpScope,
            row()
                .child(mcp_tile(model, "claude", Msg::TileClaude))
                .child(mcp_tile(model, "codex", Msg::TileCodex)),
        ))
        .child(group(
            model,
            Msg::HookGroup,
            Msg::HookSummary,
            Msg::HookScope,
            row()
                .child(hook_tile(model, "claude", "session_start", Msg::TileClaude))
                .child(hook_tile(model, "codex", "session_start", Msg::TileCodex)),
        ))
        .child(group(
            model,
            Msg::GateGroup,
            Msg::GateSummary,
            Msg::GateScope,
            view()
                .gap_2()
                .child(dynamic(move || gate_row(model)))
                .child(
                    row()
                        .child(hook_tile(model, "claude", "pre_tool", Msg::TileClaude))
                        .child(hook_tile(model, "codex", "pre_tool", Msg::TileCodex)),
                ),
        ))
        .child(group(
            model,
            Msg::ReadGroup,
            Msg::ReadSummary,
            Msg::ReadScope,
            row().child(hook_tile(model, "claude", "post_read", Msg::TileClaude)),
        ))
        .child(group(
            model,
            Msg::CompactGroup,
            Msg::CompactSummary,
            Msg::CompactScope,
            row().child(hook_tile(model, "claude", "pre_compact", Msg::TileClaude)),
        ))
        .child(group(
            model,
            Msg::PointerGroup,
            Msg::PointerSummary,
            Msg::PointerScope,
            // One tile wide, like the tiles of the groups above.
            row()
                .child(pointer_tile(model))
                .child(ui::tile_spacer())
                .child(ui::tile_spacer()),
        ))
        .child(
            text(move || {
                let m = model.get();
                m.agents
                    .hooks_error
                    .clone()
                    .or_else(|| m.agents.pointer_error.clone())
                    .unwrap_or_default()
            })
            .text_size(px(scale::text::CAPTION))
            .text_color(move || palette(model).error),
        )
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
                        h.command
                            .replace("--vendor claude", "--vendor <claude|codex>")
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
    ui::disclosure(
        model,
        word(model, Msg::AdvancedSetup),
        word(model, Msg::AdvancedHint),
        view()
            .gap_6()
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
