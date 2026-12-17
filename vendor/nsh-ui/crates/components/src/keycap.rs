//! Display NSH shortcuts in the host keyboard convention.
use nsh_core::{keymap::Keystroke, platform::Os, prelude::*};

#[derive(Clone, Copy, PartialEq)]
pub struct KeycapColors {
    pub bg: AdaptiveColor,
    pub border: AdaptiveColor,
    pub text: AdaptiveColor,
}

/// Keep unrecognized shortcuts intact. Outside an engine use the build target.
pub fn key_parts(keystroke: &str) -> Vec<String> {
    let keyboard = try_apple_keys();
    let apple = keyboard.unwrap_or(cfg!(target_vendor = "apple"));
    let Ok(key) = Keystroke::parse_with(keystroke, apple) else {
        return vec![keystroke.to_owned()];
    };
    let label = if keyboard.is_some() {
        keystroke_label(key)
    } else {
        let os = if apple {
            Os::MacOs
        } else if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        };
        key.label(os, apple)
    };
    if apple {
        vec![label]
    } else {
        // NSH 0.9 labels the "plus" key as "=", leaving "+" as the separator.
        label.split('+').map(String::from).collect()
    }
}

pub fn keycaps(
    keystroke: &str,
    colors: impl Fn() -> KeycapColors + Copy + 'static,
    radius: impl Fn() -> Length + Copy + 'static,
) -> AnyElement {
    view()
        .flex_row()
        .items_center()
        .gap_1()
        .children(key_parts(keystroke).into_iter().map(move |part| {
            view()
                .min_w(px(22.))
                .px_1p5()
                .py_0p5()
                .items_center()
                .rounded(radius)
                .border_1()
                .border_color(move || colors().border)
                .bg(move || colors().bg)
                .child(
                    text(part)
                        .font_family("monospace")
                        .text_size(px(12.))
                        .text_color(move || colors().text),
                )
        }))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_keep_invalid_input_and_literal_plus() {
        assert_eq!(key_parts("bad+shortcut"), ["bad+shortcut"]);
        assert_eq!(key_parts("Ctrl++"), ["Ctrl++"]);
        assert_eq!(key_parts("plus"), ["="]);
        if cfg!(target_vendor = "apple") {
            assert_eq!(key_parts("mod+shift+p"), ["⇧⌘P"]);
            assert_eq!(key_parts("mod+plus"), ["⌘="]);
        } else {
            assert_eq!(key_parts("mod+shift+p"), ["Ctrl", "Shift", "P"]);
            assert_eq!(key_parts("mod+plus"), ["Ctrl", "="]);
        }
    }
}
