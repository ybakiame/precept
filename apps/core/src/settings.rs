//! The operator's settings kept between launches, as `settings.toml` in the
//! private state directory beside the saved connection: appearance, language,
//! shortcut overrides and tag colors. Presentation only: never data, a path, a
//! credential or authority. Unknown fields refuse the whole file (the app
//! then starts from defaults); unknown values within a known field are
//! dropped one by one.
use crate::{
    Model,
    appearance::{ColorMode, CustomTheme, Material, ThemeId, VisualStyle},
    i18n::Locale,
    keys::Keymap,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub format: u32,
    #[serde(default)]
    pub appearance: Appearance,
    /// Action id → keystroke, only where the operator changed it.
    #[serde(default)]
    pub shortcuts: BTreeMap<String, String>,
    /// Tag name → color, only for tags whose color was chosen or pinned.
    #[serde(default)]
    pub tag_colors: BTreeMap<String, String>,
    /// The operator finished or permanently dismissed the launch guide.
    #[serde(default)]
    pub launch_guide_dismissed: bool,
    /// `completed_at` of a 0.6 upgrade summary that the operator dismissed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgrade_summary_dismissed: Option<String>,
    /// Pre-update export filename imported or dismissed with "Not now".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_export_dismissed: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appearance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_contrast: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_collapsed: Option<bool>,
    /// The custom theme's seeds, kept whether or not it is the chosen theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom: Option<CustomSeeds>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opacity: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_size: Option<u8>,
}

/// The custom theme's seed colors as `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomSeeds {
    pub accent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support: Option<String>,
    pub background: String,
    pub text: String,
}

/// What launch arguments set explicitly; those win over saved settings.
#[derive(Clone, Copy, Debug, Default)]
pub struct Explicit {
    pub theme: bool,
    pub mode: bool,
    pub language: bool,
}

impl Settings {
    pub const FORMAT: u32 = 1;

    /// The settings a model holds now.
    pub fn of(m: &Model) -> Self {
        Self {
            format: Self::FORMAT,
            appearance: Appearance {
                theme: Some(if m.follow_style { "auto" } else { m.theme.id() }.into()),
                style: Some(m.visual_style.id().into()),
                mode: Some(m.color_mode.id().into()),
                high_contrast: Some(m.high_contrast),
                language: Some(
                    if m.system_language {
                        "system"
                    } else {
                        match m.locale {
                            Locale::En => "en",
                            Locale::ZhCn => "zh-CN",
                        }
                    }
                    .into(),
                ),
                sidebar_collapsed: Some(m.sidebar_collapsed),
                custom: {
                    let [accent, background, text] = m.custom_theme.to_hex();
                    Some(CustomSeeds {
                        support: m.custom_theme.support.map(crate::appearance::oklch::hex),
                        accent,
                        background,
                        text,
                    })
                },
                material: Some(m.material.id().into()),
                opacity: Some(m.opacity),
                text_size: Some(m.text_size),
            },
            shortcuts: m.keymap.overrides().clone(),
            tag_colors: m.tag_colors.clone(),
            launch_guide_dismissed: m.launch_guide_dismissed,
            upgrade_summary_dismissed: m.upgrade_summary_dismissed.clone(),
            update_export_dismissed: m.update_export_dismissed.clone(),
        }
    }

    /// Applies what is known and valid; launch arguments in `explicit` win.
    /// A different format applies nothing.
    pub fn apply(&self, m: &mut Model, explicit: Explicit) {
        if self.format != Self::FORMAT {
            return;
        }
        let a = &self.appearance;
        if let Some(style) = a.style.as_deref().and_then(VisualStyle::from_id) {
            m.visual_style = style;
        }
        if !explicit.theme
            && let Some(id) = a.theme.as_deref()
        {
            if id == "auto" {
                m.follow_style_palette()
            } else if let Some(theme) = ThemeId::from_id(id) {
                m.select_theme(theme)
            }
        }
        if !explicit.mode
            && let Some(mode) = a.mode.as_deref().and_then(ColorMode::from_id)
        {
            m.color_mode = mode;
        }
        if let Some(contrast) = a.high_contrast {
            m.high_contrast = contrast;
        }
        if let Some(c) = &a.custom {
            m.custom_theme = CustomTheme::from_hex(&c.accent, &c.background, &c.text);
            m.custom_theme.support = c
                .support
                .as_deref()
                .and_then(crate::appearance::oklch::parse_hex);
        }
        if let Some(material) = a.material.as_deref().and_then(Material::from_id) {
            m.material = material;
        }
        if let Some(opacity) = a.opacity {
            m.opacity = crate::appearance::opacity::clamp(opacity);
        }
        if let Some(points) = a.text_size {
            m.text_size = crate::appearance::text_size::clamp(points);
        }
        if let Some(collapsed) = a.sidebar_collapsed {
            m.sidebar_collapsed = collapsed;
        }
        if !explicit.language
            && let Some(locale) = a.language.as_deref().and_then(Locale::parse)
        {
            m.system_language = false;
            m.locale = locale;
        }
        m.keymap = Keymap::from_overrides(self.shortcuts.clone());
        m.tag_colors = crate::tag_colors::sanitize(self.tag_colors.clone());
        m.launch_guide_dismissed = self.launch_guide_dismissed;
        m.upgrade_summary_dismissed = self.upgrade_summary_dismissed.clone();
        m.update_export_dismissed = self
            .update_export_dismissed
            .as_deref()
            .filter(|name| precept_core::operator::export::parse_export_filename(name).is_some())
            .map(str::to_owned);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_round_trips_and_explicit_arguments_win() {
        let mut m = Model::loading();
        m.select_theme(ThemeId::Ledger);
        m.visual_style = VisualStyle::from_id("minimal").unwrap();
        m.color_mode = ColorMode::Light;
        m.high_contrast = true;
        m.system_language = false;
        m.locale = Locale::ZhCn;
        m.keymap.set("reconnect", "mod+e");
        m.set_tag_color("git", "oklch(60% 0.2 30)");
        m.launch_guide_dismissed = true;
        m.upgrade_summary_dismissed = Some("1700000000000".into());
        m.update_export_dismissed = Some("profile-export-0.7.0-20261209T120000Z.json".into());
        m.custom_theme = CustomTheme {
            support: Some(0x00ccaa),
            accent: 0xd0457a,
            background: 0x10141c,
            text: 0xe6e9f0,
        };
        m.material = Material::MicaAlt;
        m.opacity = 64;
        m.text_size = 16;
        let saved = Settings::of(&m);

        let mut fresh = Model::loading();
        saved.apply(&mut fresh, Explicit::default());
        assert_eq!(fresh.theme, ThemeId::Ledger);
        assert_eq!(fresh.visual_style.id(), "minimal");
        assert_eq!(fresh.color_mode, ColorMode::Light);
        assert!(fresh.high_contrast);
        assert_eq!(fresh.locale, Locale::ZhCn);
        assert_eq!(fresh.keymap.primary("reconnect").as_deref(), Some("mod+e"));
        assert_eq!(fresh.tag_color("git"), "oklch(60% 0.2 30)");
        assert!(fresh.launch_guide_dismissed);
        assert_eq!(
            fresh.upgrade_summary_dismissed.as_deref(),
            Some("1700000000000")
        );
        assert_eq!(
            fresh.update_export_dismissed.as_deref(),
            Some("profile-export-0.7.0-20261209T120000Z.json")
        );
        assert_eq!(fresh.custom_theme, m.custom_theme);
        assert_eq!(fresh.material, Material::MicaAlt);
        assert_eq!(fresh.opacity, 64);
        assert_eq!(fresh.text_size, 16);

        let mut flagged = Model::loading();
        let theme = flagged.theme;
        saved.apply(
            &mut flagged,
            Explicit {
                theme: true,
                mode: false,
                language: true,
            },
        );
        assert_eq!(flagged.theme, theme);
        assert_eq!(flagged.locale, Locale::En);
        assert_eq!(flagged.color_mode, ColorMode::Light);
    }

    #[test]
    fn unknown_values_are_dropped_and_other_formats_apply_nothing() {
        let mut s = Settings::of(&Model::loading());
        s.appearance.theme = Some("neon".into());
        s.shortcuts.insert("nope".into(), "mod+x".into());
        s.appearance.material = Some("glass".into());
        s.appearance.opacity = Some(3);
        s.update_export_dismissed = Some("../bad.json".into());
        let mut m = Model::loading();
        let theme = m.theme;
        s.apply(&mut m, Explicit::default());
        assert_eq!(m.theme, theme);
        assert_eq!(m.update_export_dismissed, None);
        assert!(m.keymap.overrides().is_empty());
        assert_eq!(m.material, Material::Solid);
        assert_eq!(m.opacity, crate::appearance::opacity::MIN);
        s.format = 2;
        s.appearance.mode = Some("light".into());
        let mut other = Model::loading();
        s.apply(&mut other, Explicit::default());
        assert_eq!(other.color_mode, ColorMode::default());
    }

    #[test]
    fn system_language_falls_back_to_english_and_manual_choices_round_trip() {
        for tag in ["zh_CN.UTF-8", "zh-Hans-CN", "zh-SG", "zh"] {
            assert_eq!(Locale::system(tag), Locale::ZhCn);
        }
        for tag in ["", "fr-FR", "en-US", "zh-Hant-TW", "C"] {
            assert_eq!(Locale::system(tag), Locale::En);
        }
        let mut m = Model::loading();
        let settings = Settings::of(&m);
        assert_eq!(settings.appearance.language.as_deref(), Some("system"));
        assert_eq!(settings.appearance.theme.as_deref(), Some("auto"));
        let base = m.colors(false);
        m.visual_style = VisualStyle::from_id("midnight").unwrap();
        assert_ne!(m.colors(false), base);
        let mut next = Model::loading();
        Settings::of(&m).apply(&mut next, Explicit::default());
        assert!(next.follow_style && next.system_language);
        assert_eq!(next.colors(false), m.colors(false));
        m.select_theme(ThemeId::Graphite);
        assert_eq!(m.colors(false), base);
        m.visual_style = VisualStyle::from_id("minimal").unwrap();
        assert_eq!(m.colors(false), base);
    }
}
