//! Assemble semantic surfaces, text, chart and interaction roles.
use crate::Color;

use super::oklch::{
    action_states, color_to_oklch, contrast, foreground_on, meet_contrast, oklch, rgb_hex,
};

pub(super) struct PaletteSpec {
    pub background: Color,
    pub sidebar: Color,
    pub card: Color,
    pub popover: Color,
    pub foreground: Color,
    pub muted: Color,
    pub muted_foreground: Color,
    pub border: Color,
    pub input: Color,
    pub primary: Color,
    pub primary_foreground: Option<Color>,
    pub secondary: Color,
    pub secondary_foreground: Color,
    pub accent: Color,
    pub accent_foreground: Color,
    pub switch_thumb: Color,
    pub charts: [Color; 5],
    pub path_line: Color,
}

struct StatusColors {
    destructive: Color,
    warning: Color,
    success: Color,
    success_surface: Color,
    warning_surface: Color,
    danger_surface: Color,
}

fn status_colors(dark: bool) -> StatusColors {
    if dark {
        StatusColors {
            destructive: oklch(0.74, 0.16, 22.0),
            warning: oklch(0.82, 0.12, 78.0),
            success: oklch(0.81, 0.11, 160.0),
            success_surface: oklch(0.32, 0.05, 160.0),
            warning_surface: oklch(0.33, 0.05, 75.0),
            danger_surface: oklch(0.31, 0.06, 20.0),
        }
    } else {
        StatusColors {
            destructive: oklch(0.51, 0.18, 22.0),
            warning: oklch(0.49, 0.13, 68.0),
            success: oklch(0.46, 0.11, 160.0),
            success_surface: oklch(0.95, 0.03, 160.0),
            warning_surface: oklch(0.96, 0.04, 82.0),
            danger_surface: oklch(0.95, 0.03, 20.0),
        }
    }
}

pub(super) fn charts_from(primary: Color, second: Color, third: Color, dark: bool) -> [Color; 5] {
    let p = color_to_oklch(primary);
    let l = if dark { 0.74 } else { 0.56 };
    let c = if dark { 0.13 } else { 0.14 };
    [
        primary,
        second,
        third,
        oklch(l, c, p.h + 125.0),
        oklch(l, c, p.h + 230.0),
    ]
}

pub(super) fn assemble_palette(spec: PaletteSpec, dark: bool) -> Vec<(&'static str, Color)> {
    let surfaces = [spec.background, spec.card, spec.popover, spec.sidebar];
    let fg = meet_contrast(spec.foreground, &surfaces, 4.5, dark);
    let muted_fg = meet_contrast(spec.muted_foreground, &surfaces, 4.5, dark);
    let input = meet_contrast(spec.input, &surfaces, 3.0, dark);
    let ring = meet_contrast(spec.primary, &surfaces, 3.0, dark);

    let primary_fg = spec
        .primary_foreground
        .filter(|&c| contrast(c, spec.primary) >= 4.5)
        .unwrap_or_else(|| foreground_on(spec.primary));
    let secondary_fg = if contrast(spec.secondary_foreground, spec.secondary) >= 4.5
        && contrast(spec.secondary_foreground, spec.background) >= 4.5
    {
        spec.secondary_foreground
    } else {
        meet_contrast(
            foreground_on(spec.secondary),
            &[spec.secondary, spec.background],
            4.5,
            dark,
        )
    };
    let accent_fg = if contrast(spec.accent_foreground, spec.accent) >= 4.5 {
        spec.accent_foreground
    } else {
        foreground_on(spec.accent)
    };

    let status = status_colors(dark);
    let destructive_fg = foreground_on(status.destructive);

    let ((primary_hover, primary_hover_fg), (primary_active, primary_active_fg)) =
        action_states(spec.primary, primary_fg, dark);
    let ((secondary_hover, secondary_hover_fg), (secondary_active, secondary_active_fg)) =
        action_states(spec.secondary, secondary_fg, dark);
    let ((accent_hover, accent_hover_fg), (accent_active, accent_active_fg)) =
        action_states(spec.accent, accent_fg, dark);
    let ((destructive_hover, destructive_hover_fg), (destructive_active, destructive_active_fg)) =
        action_states(status.destructive, destructive_fg, dark);

    vec![
        ("background", spec.background),
        ("foreground", fg),
        ("card", spec.card),
        ("card-foreground", fg),
        ("popover", spec.popover),
        ("popover-foreground", fg),
        ("primary", spec.primary),
        ("primary-foreground", primary_fg),
        ("primary-hover", primary_hover),
        ("primary-hover-foreground", primary_hover_fg),
        ("primary-active", primary_active),
        ("primary-active-foreground", primary_active_fg),
        ("secondary", spec.secondary),
        ("secondary-foreground", secondary_fg),
        ("secondary-hover", secondary_hover),
        ("secondary-hover-foreground", secondary_hover_fg),
        ("secondary-active", secondary_active),
        ("secondary-active-foreground", secondary_active_fg),
        ("muted", spec.muted),
        ("muted-foreground", muted_fg),
        ("accent", spec.accent),
        ("accent-foreground", accent_fg),
        ("accent-hover", accent_hover),
        ("accent-hover-foreground", accent_hover_fg),
        ("accent-active", accent_active),
        ("accent-active-foreground", accent_active_fg),
        ("destructive", status.destructive),
        ("destructive-foreground", destructive_fg),
        ("destructive-hover", destructive_hover),
        ("destructive-hover-foreground", destructive_hover_fg),
        ("destructive-active", destructive_active),
        ("destructive-active-foreground", destructive_active_fg),
        ("border", spec.border),
        ("input", input),
        ("ring", ring),
        ("sidebar", spec.sidebar),
        ("sidebar-foreground", fg),
        ("sidebar-primary", spec.primary),
        ("sidebar-primary-foreground", primary_fg),
        ("sidebar-accent", spec.accent),
        ("sidebar-accent-foreground", accent_fg),
        ("sidebar-border", spec.border),
        ("sidebar-ring", ring),
        ("warning", status.warning),
        ("warning-foreground", foreground_on(status.warning)),
        ("success", status.success),
        ("success-foreground", foreground_on(status.success)),
        ("switch-thumb", spec.switch_thumb),
        ("chart-1", spec.charts[0]),
        ("chart-2", spec.charts[1]),
        ("chart-3", spec.charts[2]),
        ("chart-4", spec.charts[3]),
        ("chart-5", spec.charts[4]),
        ("chart-upload", spec.charts[1]),
        ("chart-download", spec.charts[0]),
        ("modal-scrim", rgb_hex(0x000000).alpha(0.45)),
        ("success-surface", status.success_surface),
        ("warning-surface", status.warning_surface),
        ("danger-surface", status.danger_surface),
        ("path-line", spec.path_line),
    ]
}
