//! On-demand inline Lucide SVG icons (ISC licensed, 24×24 viewBox) alongside
//! Precept's own `P.` brand mark. Labels always carry the same meaning.
use crate::*;
use precept_ui_core::Section;

/// The outline Lucide SVG body for a section's destination.
pub(crate) fn section_path(section: Section) -> &'static str {
    match section {
        // Lucide `layout-grid`
        Section::Dashboard => {
            "<rect width='7' height='7' x='3' y='3' rx='1' /> <rect width='7' height='7' x='14' y='3' rx='1' /> <rect width='7' height='7' x='14' y='14' rx='1' /> <rect width='7' height='7' x='3' y='14' rx='1' />"
        }
        // Lucide `folder`
        Section::Projects => {
            "<path d='M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z' />"
        }
        // Lucide `sliders-horizontal`
        Section::Rules => {
            "<path d='M10 5H3' /> <path d='M12 19H3' /> <path d='M14 3v4' /> <path d='M16 17v4' /> <path d='M21 12h-9' /> <path d='M21 19h-5' /> <path d='M21 5h-7' /> <path d='M8 10v4' /> <path d='M8 12H3' />"
        }
        // Lucide `arrow-right-from-line`
        Section::Handoff => {
            "<path d='M3 5v14' /> <path d='M21 12H7' /> <path d='m15 18 6-6-6-6' />"
        }
        // Lucide `activity`
        Section::Diagnostics => {
            "<path d='M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2' />"
        }
    }
}

/// Review: an inbox of suggestions awaiting a decision (Lucide `inbox`).
pub(crate) const REVIEW: &str = "<polyline points='22 12 16 12 14 15 10 15 8 12 2 12' /> <path d='M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11' />";

/// Connection: a link between the app and its daemon (Lucide `link`).
pub(crate) const CONNECTION: &str = "<path d='m11 6 1.5-1.5a5 5 0 0 1 8.415 3.51A5 5 0 0 1 19.5 11.5L18 13' /> <path d='m13 18-1.5 1.5a5 5 0 0 1-8.415-3.51A5 5 0 0 1 4.5 12.5L6 11' /> <path d='m9 15 6-6' />";

/// A person's card: the Profile (Lucide `user-round`).
pub(crate) const PROFILE: &str =
    "<circle cx='12' cy='8' r='5' /> <path d='M20 21a8 8 0 0 0-16 0' />";

/// A plug: agents connecting (Lucide `plug`).
pub(crate) const AGENTS: &str = "<path d='M12 22v-5' /> <path d='M15 8V2' /> <path d='M17 8a1 1 0 0 1 1 1v4a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1z' /> <path d='M9 8V2' />";

/// Settings (Lucide `settings`).
pub(crate) const SETTINGS: &str = "<path d='M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915' /> <circle cx='12' cy='12' r='3' />";

/// A tag: a preference's classification label (Lucide `tag`).
pub(crate) const TAG: &str = "<path d='M12.586 2.586A2 2 0 0 0 11.172 2H4a2 2 0 0 0-2 2v7.172a2 2 0 0 0 .586 1.414l8.704 8.704a2.426 2.426 0 0 0 3.42 0l6.58-6.58a2.426 2.426 0 0 0 0-3.42z' /> <circle cx='7.5' cy='7.5' r='.5' fill='currentColor' />";

/// An agent: a small robot head (Lucide `bot`).
pub(crate) const AGENT: &str = "<path d='M12 8V4H8' /> <rect width='16' height='12' x='4' y='8' rx='2' /> <path d='M2 14h2' /> <path d='M20 14h2' /> <path d='M15 13v2' /> <path d='M9 13v2' />";

/// Re-read (Lucide `refresh-cw`).
pub(crate) const REFRESH: &str = "<path d='M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8' /> <path d='M21 3v5h-5' /> <path d='M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16' /> <path d='M8 16H3v5' />";

/// The Precept mark in one color: a P and its full stop, a stated rule that
/// reaches the agent (the stop is a ring the stroke fills).
pub(crate) const BRAND: &str =
    "M8 20V4h4.75a4.75 4.75 0 0 1 0 9.5H8M17.6 17.9a0.9 0.9 0 1 0 0 1.8a0.9 0.9 0 1 0 0-1.8";

/// Personal scope: one person (Lucide `user`).
pub(crate) const PERSON: &str =
    "<path d='M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2' /> <circle cx='12' cy='7' r='4' />";

/// Copy text (Lucide `copy`).
pub(crate) const COPY: &str = "<rect width='14' height='14' x='8' y='8' rx='2' ry='2' /> <path d='M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2' />";

/// Add something (Lucide `plus`).
pub(crate) const PLUS: &str = "<path d='M5 12h14' /> <path d='M12 5v14' />";

/// Done, confirmed (Lucide `check`).
pub(crate) const CHECK: &str = "<path d='M20 6 9 17l-5-5' />";

/// Needs attention (Lucide `triangle-alert`).
pub(crate) const ALERT: &str = "<path d='m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3' /> <path d='M12 9v4' /> <path d='M12 17h.01' />";

/// Failed or refused (Lucide `circle-x`).
pub(crate) const ERROR: &str =
    "<circle cx='12' cy='12' r='10' /> <path d='m15 9-6 6' /> <path d='m9 9 6 6' />";

/// More explanation (Lucide `info`).
pub(crate) const INFO: &str =
    "<circle cx='12' cy='12' r='10' /> <path d='M12 16v-4' /> <path d='M12 8h.01' />";

/// Dismiss (Lucide `x`).
pub(crate) const CLOSE: &str = "<path d='M18 6 6 18' /> <path d='m6 6 12 12' />";

/// Destructive removal (Lucide `trash-2`).
#[allow(dead_code)]
pub(crate) const TRASH: &str = "<path d='M10 11v6' /> <path d='M14 11v6' /> <path d='M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6' /> <path d='M3 6h18' /> <path d='M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2' />";

/// Writes off (Lucide `lock`).
#[allow(dead_code)]
pub(crate) const LOCK: &str = "<rect width='18' height='11' x='3' y='11' rx='2' ry='2' /> <path d='M7 11V7a5 5 0 0 1 10 0v4' />";

/// Writes on (Lucide `lock-open`).
#[allow(dead_code)]
pub(crate) const UNLOCK: &str = "<rect width='18' height='11' x='3' y='11' rx='2' ry='2' /> <path d='M7 11V7a5 5 0 0 1 9.9-1' />";

/// Filter / Search (Lucide `search`).
pub(crate) const SEARCH: &str = "<path d='m21 21-4.34-4.34' /> <circle cx='11' cy='11' r='8' />";

#[allow(dead_code)]
pub(crate) fn section(section: Section) -> impl IntoElement {
    ui::icon::glyph(section_path(section), 16.0)
}

/// Editor toolbar glyphs (Lucide).
pub(crate) const UNDO: &str = "<path d='M9 14 4 9l5-5' /> <path d='M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5 5.5 5.5 0 0 1-5.5 5.5H11' />";
pub(crate) const BOLD: &str =
    "<path d='M6 12h9a4 4 0 0 1 0 8H7a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h7a4 4 0 0 1 0 8' />";
pub(crate) const ITALIC: &str = "<line x1='19' x2='10' y1='4' y2='4' /> <line x1='14' x2='5' y1='20' y2='20' /> <line x1='15' x2='9' y1='4' y2='20' />";
pub(crate) const CODE: &str = "<path d='m16 18 6-6-6-6' /> <path d='m8 6-6 6 6 6' />";
pub(crate) const HEADING: &str = "<path d='M18 20V4' /> <path d='M6 12h12' /> <path d='M6 20V4' />";
pub(crate) const LIST: &str = "<path d='M3 5h.01' /> <path d='M3 12h.01' /> <path d='M3 19h.01' /> <path d='M8 5h13' /> <path d='M8 12h13' /> <path d='M8 19h13' />";
pub(crate) const LIST_ORDERED: &str = "<path d='M11 5h10' /> <path d='M11 12h10' /> <path d='M11 19h10' /> <path d='M4 4h1v5' /> <path d='M4 9h2' /> <path d='M6.5 20H3.4c0-1 2.6-1.925 2.6-3.5a1.5 1.5 0 0 0-2.6-1.02' />";
pub(crate) const QUOTE: &str = "<path d='M16 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z' /> <path d='M5 3a2 2 0 0 0-2 2v6a2 2 0 0 0 2 2 1 1 0 0 1 1 1v1a2 2 0 0 1-2 2 1 1 0 0 0-1 1v2a1 1 0 0 0 1 1 6 6 0 0 0 6-6V5a2 2 0 0 0-2-2z' />";
pub(crate) const CODE_BLOCK: &str = "<path d='m10 9-3 3 3 3' /> <path d='m14 15 3-3-3-3' /> <rect x='3' y='3' width='18' height='18' rx='2' />";

/// A window with its left panel: show or hide the sidebar (Lucide `panel-left`).
pub(crate) const SIDEBAR: &str =
    "<rect width='18' height='18' x='3' y='3' rx='2' /> <path d='M9 3v18' />";

/// The keyboard: shortcuts (Lucide `keyboard`).
pub(crate) const KEYBOARD: &str = "<path d='M10 8h.01' /> <path d='M12 12h.01' /> <path d='M14 8h.01' /> <path d='M16 12h.01' /> <path d='M18 8h.01' /> <path d='M6 8h.01' /> <path d='M7 16h10' /> <path d='M8 12h.01' /> <rect width='20' height='16' x='2' y='4' rx='2' />";

/// A bookmark: notes kept for later (Lucide `bookmark`).
pub(crate) const MEMORY: &str = "<path d='M17 3a2 2 0 0 1 2 2v15a1 1 0 0 1-1.496.868l-4.512-2.578a2 2 0 0 0-1.984 0l-4.512 2.578A1 1 0 0 1 5 20V5a2 2 0 0 1 2-2z' />";

/// A file: a page with a folded corner (Lucide `file-text`).
pub(crate) const FILE: &str = "<path d='M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z' /> <path d='M14 2v5a1 1 0 0 0 1 1h5' /> <path d='M10 9H8' /> <path d='M16 13H8' /> <path d='M16 17H8' />";

/// Undo a change back to its default (Lucide `rotate-ccw`).
pub(crate) const RESET: &str =
    "<path d='M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8' /> <path d='M3 3v5h5' />";

pub(crate) const CHEVRON_DOWN: &str = "<path d='m6 9 6 6 6-6' />";
pub(crate) const CHEVRON_RIGHT: &str = "<path d='m9 18 6-6-6-6' />";
/// Workspace switcher affordance (Lucide `chevrons-up-down`).
pub(crate) const CHEVRONS_UP_DOWN: &str = "<path d='m7 15 5 5 5-5' /> <path d='m7 9 5-5 5 5' />";

/// Personal sync: two devices exchanging a sealed record (Lucide `arrow-left-right`).
pub(crate) const SYNC: &str = "<path d='M8 3 4 7l4 4' /> <path d='M4 7h16' /> <path d='m16 21 4-4-4-4' /> <path d='M20 17H4' />";

/// Block actions (Lucide grip-vertical).
pub(crate) const ELLIPSIS: &str = "<circle cx='5' cy='12' r='1' /> <circle cx='12' cy='12' r='1' /> <circle cx='19' cy='12' r='1' />";
pub(crate) const GRIP: &str = "<circle cx='9' cy='5' r='1' /> <circle cx='9' cy='12' r='1' /> <circle cx='9' cy='19' r='1' /> <circle cx='15' cy='5' r='1' /> <circle cx='15' cy='12' r='1' /> <circle cx='15' cy='19' r='1' />";
/// Horizontal divider (Lucide minus).
pub(crate) const DIVIDER: &str = "<path d='M5 12h14' />";
/// Enforcement / protection (Lucide shield).
pub(crate) const SHIELD: &str = "<path d='M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z' />";
/// Priority ordering (Lucide arrow-up-down).
pub(crate) const ARROW_UP_DOWN: &str = "<path d='m3 16 4 4 4-4' /> <path d='M7 20V4' /> <path d='m21 8-4-4-4 4' /> <path d='M17 4v16' />";
/// Scope folder (Lucide folder).
pub(crate) const FOLDER: &str = "<path d='M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z' />";
/// Rule sliders (Lucide sliders-horizontal).
pub(crate) const SLIDERS: &str = "<path d='M10 5H3' /> <path d='M12 19H3' /> <path d='M14 3v4' /> <path d='M16 17v4' /> <path d='M21 12h-9' /> <path d='M21 19h-5' /> <path d='M21 5h-7' /> <path d='M8 10v4' /> <path d='M8 12H3' />";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_renders_valid_24x24_svg_markup() {
        let icons = [
            REVIEW,
            CONNECTION,
            PROFILE,
            AGENTS,
            SETTINGS,
            TAG,
            AGENT,
            REFRESH,
            BRAND,
            PERSON,
            COPY,
            PLUS,
            CHECK,
            ALERT,
            ERROR,
            INFO,
            CLOSE,
            TRASH,
            LOCK,
            UNLOCK,
            SEARCH,
            UNDO,
            GRIP,
            DIVIDER,
            SHIELD,
            ARROW_UP_DOWN,
            FOLDER,
            SLIDERS,
            BOLD,
            ITALIC,
            CODE,
            HEADING,
            LIST,
            LIST_ORDERED,
            QUOTE,
            CODE_BLOCK,
            SIDEBAR,
            KEYBOARD,
            MEMORY,
            FILE,
            RESET,
            CHEVRON_DOWN,
            CHEVRON_RIGHT,
            CHEVRONS_UP_DOWN,
            SYNC,
        ];
        for body in icons {
            let rendered = crate::ui::icon::markup(body);
            assert!(
                rendered.starts_with("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'")
            );
            assert!(rendered.ends_with("</svg>"));
            assert!(!body.trim().is_empty());
        }
        for section in Section::ALL {
            let rendered = crate::ui::icon::markup(section_path(section));
            assert!(
                rendered.starts_with("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'")
            );
            assert!(rendered.ends_with("</svg>"));
        }
    }
}
