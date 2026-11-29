//! The main window's system material, following the operator's appearance.
//!
//! The material shows through the translucent floor and sidebar
//! (`palette().canvas`, `canvas_sidebar`); everything the operator reads sits
//! on opaque surfaces above it. Where the platform has no window materials,
//! or in high contrast, the window stays opaque and the choice is kept.
//!
//! Whether the window can show a material is fixed when it is made. NSH lets
//! a system backdrop through a frameless window only while it is see-through
//! (made composed, its frame extended through the client area), and a
//! see-through window goes without the system shadow and rounded corners;
//! neither can change once the window exists. So the main window is made
//! see-through only when the saved appearance asks for a material: then
//! switching between materials and the opacity is live, while switching
//! between Solid and a material takes effect at the next start.
use nsh_core::desktop::{Backdrop, MainWindowOptions, WindowAttributes};
use nsh_core::prelude::*;
use precept_ui_core::{Model, appearance::Material};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether this platform draws window materials (Windows 11 DWM).
pub fn supported() -> bool {
    cfg!(target_os = "windows")
}

static SEE_THROUGH: AtomicBool = AtomicBool::new(false);

/// The main window's launch options: see-through when `material` (the saved
/// appearance asks for one) and the platform draws materials.
pub fn main_window(mut options: MainWindowOptions, material: bool) -> MainWindowOptions {
    let see_through = supported() && material;
    SEE_THROUGH.store(see_through, Ordering::Relaxed);
    if see_through {
        options.attributes.transparent = Some(true);
    }
    options
}

/// The window was made see-through: a material can show in it.
pub fn shows_materials() -> bool {
    SEE_THROUGH.load(Ordering::Relaxed)
}

/// What `m` asks for differs from what this window can show until the
/// next start (Solid in a see-through window, or a material in an opaque one).
pub fn needs_restart(m: &Model) -> bool {
    supported() && m.translucency().is_some() != shows_materials()
}

/// The system material for `m`: none unless this window shows materials.
pub fn backdrop(m: &Model) -> Backdrop {
    if !shows_materials() || m.translucency().is_none() {
        return Backdrop::None;
    }
    match m.material {
        Material::Solid => Backdrop::None,
        // Windows: DWMSBT_MAINWINDOW, _TABBEDWINDOW, _TRANSIENTWINDOW.
        Material::Mica => Backdrop::Window,
        Material::MicaAlt => Backdrop::Sidebar,
        Material::Acrylic => Backdrop::Popover,
    }
}

/// The material the main window shows now (app-wide, so the window element
/// above the app's model can read it).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Shown(Backdrop);

/// Keeps the main window's material in step with `model`.
pub fn follow(model: Signal<Model>) {
    effect(move || {
        let next = Shown(backdrop(&model.get()));
        let shown = global::<Shown>();
        if shown.get_untracked() != next {
            shown.set(next);
        }
    });
}

/// The main window's reactive attributes: its material.
pub fn window_attributes() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.backdrop = Some(global::<Shown>().get().0);
    attributes
}
