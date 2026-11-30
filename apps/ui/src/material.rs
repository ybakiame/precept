//! The main window's system material, following the operator's appearance.
//!
//! The material shows through the translucent floor and sidebar
//! (`tokens::canvas`, `tokens::canvas_sidebar`); everything the operator reads sits
//! on opaque surfaces above it. Where the platform has no window materials,
//! or in high contrast, the window stays opaque and the choice is kept.
//!
//! Whether the window can show a material is fixed when it is made. NSH lets
//! a system backdrop through a frameless window when it is created as a
//! composed window (`backdrop != None` without `WS_EX_NOREDIRECTIONBITMAP` being
//! skipped). Setting `attributes.backdrop` (without setting
//! `attributes.transparent = Some(true)`) creates a composed window with the
//! DWM backdrop active while preserving native Windows 11 rounded corners and
//! shadow (`DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_DEFAULT`); neither
//! composition nor redirection can change once the window exists. So the main
//! window enables a launch backdrop when the saved appearance asks for a
//! material: then switching between materials and the opacity is live, while
//! switching between Solid and a material takes effect at the next start.
use nsh_core::desktop::{Backdrop, MainWindowOptions, WindowAttributes};
use nsh_core::prelude::*;
use precept_ui_core::{Model, appearance::Material};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether this platform draws window materials (Windows 11 DWM).
pub fn supported() -> bool {
    cfg!(target_os = "windows")
}

static SEE_THROUGH: AtomicBool = AtomicBool::new(false);

/// Maps an operator [`Material`] choice to the system [`Backdrop`] attribute.
pub fn backdrop_for_material(material: Material) -> Backdrop {
    match material {
        Material::Solid => Backdrop::None,
        // Windows: DWMSBT_MAINWINDOW, _TABBEDWINDOW, _TRANSIENTWINDOW.
        Material::Mica => Backdrop::Window,
        Material::MicaAlt => Backdrop::Sidebar,
        Material::Acrylic => Backdrop::Popover,
    }
}

/// The main window's launch options: composed for a backdrop when `initial` asks
/// for a material (`!= Backdrop::None`) and the platform draws materials.
/// Keeps `transparent` unset (`false`) so Windows 11 keeps native rounded
/// corners and shadow.
pub fn main_window(mut options: MainWindowOptions, initial: Option<Backdrop>) -> MainWindowOptions {
    let initial = if supported() {
        initial.filter(|b| *b != Backdrop::None)
    } else {
        None
    };
    SEE_THROUGH.store(initial.is_some(), Ordering::Relaxed);
    if let Some(b) = initial {
        options.attributes.backdrop = Some(b);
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
    backdrop_for_material(m.material)
}

/// The live background-opacity drag preview (app-wide, kept out of `Model` so
/// dragging the slider only updates the canvas fills, slider, and percentage).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct OpacityPreview(Option<u8>);

/// Current live opacity drag preview, if any.
pub fn preview_opacity() -> Option<u8> {
    global::<OpacityPreview>().get().0
}

/// Updates the live opacity drag preview only when the clamped percentage changes.
pub fn set_preview_opacity(next: Option<u8>) {
    let clamped = next.map(precept_ui_core::appearance::opacity::clamp);
    let sig = global::<OpacityPreview>();
    if sig.get_untracked().0 != clamped {
        sig.set(OpacityPreview(clamped));
    }
}

/// Effective background-opacity percentage, preferring the live drag preview.
pub fn effective_opacity(model: Signal<Model>) -> u8 {
    preview_opacity().unwrap_or_else(|| {
        model.with(|m| {
            precept_ui_core::appearance::opacity::clamp(m.opacity_preview.unwrap_or(m.opacity))
        })
    })
}

/// Effective canvas opacity (`0.0..=1.0`), or `None` when the window is solid.
pub fn effective_translucency(model: Signal<Model>) -> Option<f32> {
    if !shows_materials() {
        return None;
    }
    let base = model.with(|m| {
        (m.material != Material::Solid && !m.high_contrast)
            .then(|| m.opacity_preview.unwrap_or(m.opacity))
    })?;
    let percent = preview_opacity().unwrap_or(base);
    Some(f32::from(precept_ui_core::appearance::opacity::clamp(percent)) / 100.0)
}

/// The material the main window shows now (app-wide, so the window element
/// above the app's model can read it).
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Shown(Backdrop);

/// Keeps the main window's material in step with `model`.
pub fn follow(model: Signal<Model>) {
    set_preview_opacity(None);
    effect(move || {
        let (next, solid_or_hc) = model.with(|m| {
            (
                Shown(backdrop(m)),
                m.material == Material::Solid || m.high_contrast,
            )
        });
        let shown = global::<Shown>();
        if shown.get_untracked() != next {
            shown.set(next);
        }
        if solid_or_hc {
            set_preview_opacity(None);
        }
    });
}

/// The main window's reactive attributes: its material.
pub fn window_attributes() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.backdrop = Some(global::<Shown>().get().0);
    attributes
}
