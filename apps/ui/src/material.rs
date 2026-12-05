//! The main window's system backdrop and the live opacity drag preview.
use nsh_core::desktop::{Backdrop, MainWindowOptions, WindowAttributes};
use nsh_core::prelude::*;
use precept_ui_core::{
    Model,
    appearance::{Material, opacity},
};

/// Whether this platform draws window materials (Windows 11 DWM).
pub fn supported() -> bool {
    #[cfg(test)]
    if let Some(supported) = global::<MaterialSupport>().get().0 {
        return supported;
    }
    cfg!(target_os = "windows")
}

#[cfg(test)]
#[derive(Clone, Copy, Default)]
struct MaterialSupport(Option<bool>);

#[cfg(test)]
pub(crate) fn set_test_support(supported: bool) {
    global::<MaterialSupport>().set(MaterialSupport(Some(supported)));
}

fn backdrop_for_material(material: Material) -> Backdrop {
    match material {
        Material::Solid => Backdrop::None,
        // Windows: DWMSBT_MAINWINDOW, _TABBEDWINDOW, _TRANSIENTWINDOW.
        Material::Mica => Backdrop::Window,
        Material::MicaAlt => Backdrop::Sidebar,
        Material::Acrylic => Backdrop::Popover,
    }
}

/// A launch backdrop enables composition before NSH creates the Windows host.
/// The reactive window attributes then apply the operator's saved choice.
/// Leaving `transparent` unset keeps the native rounded corners and shadow.
pub fn main_window(mut options: MainWindowOptions) -> MainWindowOptions {
    if cfg!(target_os = "windows") {
        options.attributes.backdrop = Some(Backdrop::Popover);
    }
    options
}

/// The live drag preview lives outside `Model` so only opacity bindings
/// update during the drag.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct OpacityPreview(Option<u8>);

pub(crate) fn preview_opacity() -> Option<u8> {
    global::<OpacityPreview>().get().0
}

pub fn set_preview_opacity(next: Option<u8>) {
    let clamped = next.map(opacity::clamp);
    let sig = global::<OpacityPreview>();
    if sig.get_untracked().0 != clamped {
        sig.set(OpacityPreview(clamped));
    }
}

/// The current opacity percentage, preferring an in-progress drag.
pub fn effective_opacity(model: Signal<Model>) -> u8 {
    preview_opacity().unwrap_or_else(|| model.with(|m| opacity::clamp(m.opacity)))
}

pub(crate) fn effective_material(model: Signal<Model>) -> Material {
    model.with(|m| m.effective_material(supported()))
}

/// The backdrop exposed to the window element above the app's model.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shown(Backdrop);

/// The window element reads this before the saved appearance is known. Its
/// first attributes decide whether NSH makes the window without a redirection
/// bitmap, the only kind a backdrop shows through, and that cannot change
/// later. So it starts with a material wherever materials draw; [`follow`]
/// then sets the operator's choice, and Solid paints an opaque floor.
impl Default for Shown {
    fn default() -> Self {
        Shown(if supported() {
            Backdrop::Popover
        } else {
            Backdrop::None
        })
    }
}

pub fn follow(model: Signal<Model>) {
    set_preview_opacity(None);
    effect(move || {
        let material = effective_material(model);
        let next = Shown(backdrop_for_material(material));
        let shown = global::<Shown>();
        if shown.get_untracked() != next {
            shown.set(next);
        }
        if material == Material::Solid {
            set_preview_opacity(None);
        }
    });
}

pub fn window_attributes() -> WindowAttributes {
    let mut attributes = WindowAttributes::default();
    attributes.backdrop = Some(global::<Shown>().get().0);
    crate::shell::chrome::system_controls(&mut attributes);
    attributes
}
