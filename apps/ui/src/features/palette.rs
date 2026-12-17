//! Global Command Palette (`Ctrl+K`) overlay built on `ui::dialog`.
use crate::*;
use precept_ui_core::{
    i18n::Msg,
    operator::ReviewMode,
    palette::{PaletteAction, PaletteCategory, PaletteDestination, PaletteItem, search},
};
use tokens::palette;
use ui::{ButtonSize, ButtonVariant, button, scale};

fn word(model: Signal<Model>, key: Msg) -> impl Fn() -> SharedString + 'static {
    move || model.with(|m| m.word(key)).into()
}

pub(crate) fn open(model: Signal<Model>) {
    model.update(|m| {
        m.palette_open = true;
        m.palette_query.clear();
        m.palette_index = 0;
    });
}

pub(crate) fn toggle(model: Signal<Model>) {
    model.update(|m| {
        m.palette_open = !m.palette_open;
        if m.palette_open {
            m.palette_query.clear();
            m.palette_index = 0;
        }
    });
}

fn close(model: Signal<Model>) {
    model.update(|m| m.palette_open = false);
}

fn execute_action(model: Signal<Model>, action: PaletteAction) {
    close(model);
    match action {
        PaletteAction::GoPage(dest) => match dest {
            PaletteDestination::Dashboard => shell::go(model, shell::Destination::Dashboard),
            PaletteDestination::Sessions => shell::go(model, shell::Destination::Sessions),
            PaletteDestination::Assess => shell::go(model, shell::Destination::Assess),
            PaletteDestination::Memory => shell::go(model, shell::Destination::Memory),
            PaletteDestination::Review => shell::go(model, shell::Destination::Review),
            PaletteDestination::RulesEffective => shell::go(model, shell::Destination::Rules),
            PaletteDestination::RulesBuiltin => {
                shell::go(model, shell::Destination::Rules);
                model.update(|m| m.rules_builtin_open = true);
            }
            PaletteDestination::GlobalDefaults => shell::global_defaults(model),
            PaletteDestination::ProjectAccess => {
                shell::go(model, shell::Destination::ProjectAccess)
            }
            PaletteDestination::GlobalPersonal => shell::go_review(model, ReviewMode::Personal),
            PaletteDestination::RulesProject => shell::go_review(model, ReviewMode::Project),
            PaletteDestination::RuntimeChecks => {
                shell::go(model, shell::Destination::RuntimeChecks)
            }
            PaletteDestination::Workspaces => shell::go(model, shell::Destination::Workspaces),
            PaletteDestination::Agents => shell::go(model, shell::Destination::Agents),
            PaletteDestination::PersonalSync => shell::go(model, shell::Destination::PersonalSync),
            PaletteDestination::Diagnostics => shell::go(model, shell::Destination::Diagnostics),
            PaletteDestination::Settings
            | PaletteDestination::SettingsApplication
            | PaletteDestination::SettingsDaemon => {
                shell::go(model, shell::Destination::Settings);
                model.update(|m| {
                    m.settings_tab = match dest {
                        PaletteDestination::SettingsApplication => {
                            precept_ui_core::SettingsTab::Application
                        }
                        PaletteDestination::SettingsDaemon => precept_ui_core::SettingsTab::Daemon,
                        _ => precept_ui_core::SettingsTab::Appearance,
                    }
                });
            }
        },
        PaletteAction::SwitchProject(index) => crate::switch_project(model, index),
        PaletteAction::OpenPreference(index) => {
            shell::go(model, shell::Destination::Rules);
            model.update(|m| {
                m.rules_scope_filter = Default::default();
                m.rules_state_filter = Default::default();
                m.tag_filter.clear();
                m.set_filter("");
                m.select_preference(index);
            });
        }
        PaletteAction::OpenRepoRule(index) => {
            shell::go(model, shell::Destination::Rules);
            model.update(|m| m.selected_rule = Some(index));
        }
        PaletteAction::OpenBuiltin(id) => {
            shell::go(model, shell::Destination::Rules);
            model.update(|m| {
                m.rules_builtin_open = true;
                m.selected_builtin = Some(id);
            });
        }
        PaletteAction::Reconnect => crate::reconnect(model),
        PaletteAction::ToggleTheme => crate::toggle_theme(model),
        PaletteAction::ToggleLanguage => model.update(|m| {
            m.system_language = false;
            m.locale = match m.locale {
                precept_ui_core::i18n::Locale::En => precept_ui_core::i18n::Locale::ZhCn,
                _ => precept_ui_core::i18n::Locale::En,
            }
        }),
        PaletteAction::OpenShortcuts => crate::shortcuts::open(model),
        PaletteAction::ToggleSidebar => {
            model.update(|m| m.sidebar_collapsed = !m.sidebar_collapsed)
        }
    }
}

fn execute_selected(model: Signal<Model>) {
    let m = model.get();
    let items = search(&m, &m.palette_query);
    if items.is_empty() {
        return;
    }
    let idx = m.palette_index.min(items.len() - 1);
    execute_action(model, items[idx].action.clone());
}

fn render_item(model: Signal<Model>, idx: usize, item: PaletteItem) -> AnyElement {
    let action = item.action.clone();
    let title = item.title;
    let spoken_label = match item.subtitle.as_deref() {
        Some(sub) => format!("{title} · {sub}"),
        None => title.clone(),
    };
    let has_trailing = item.subtitle.is_some() || item.shortcut.is_some();
    let mut b = button(model, title)
        .test_id(match idx {
            0 => "palette.item.0",
            1 => "palette.item.1",
            2 => "palette.item.2",
            _ => "palette.item",
        })
        .spoken(move || spoken_label.clone().into())
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Small)
        .full_width()
        .selected(move || model.get().palette_index == idx)
        .on_press(move || execute_action(model, action.clone()));
    if has_trailing {
        let mut right = view().flex_row().items_center().gap_2();
        if let Some(sub) = item.subtitle {
            right = right.child(
                text(sub)
                    .text_size(scale::text::sized(scale::text::CAPTION))
                    .text_color(move || palette(model).muted),
            );
        }
        if let Some(shortcut) = item.shortcut.as_deref() {
            right = right.child(ui::keycaps(model, shortcut));
        }
        b = b.trailing(right);
    }
    b.into_element()
}

pub(crate) fn dialog(model: Signal<Model>) -> impl IntoElement {
    let input_ref = element_ref();
    let items_signal = computed(move || {
        let m = model.get();
        (search(&m, &m.palette_query), m.locale)
    });
    ui::dialog(model, "")
        .size(ui::DialogSize::Large)
        .icon(icons::SEARCH, ui::DialogTone::Accent)
        .title_fn(word(model, Msg::PaletteTitle))
        .description_fn(word(model, Msg::PaletteHint))
        .initial_focus(&input_ref)
        .content_fn(move || {
            view()
                .w_full()
                .gap_3()
                .on_key_down(move |e: &KeyEvent| {
                    let count = search(&model.get(), &model.get().palette_query).len();
                    match e.key.as_str() {
                        "ArrowDown" if count > 0 => model.update(|m| {
                            m.palette_index = (m.palette_index + 1) % count;
                        }),
                        "ArrowUp" if count > 0 => model.update(|m| {
                            m.palette_index = if m.palette_index == 0 {
                                count - 1
                            } else {
                                m.palette_index - 1
                            };
                        }),
                        "Enter" if count > 0 => execute_selected(model),
                        _ => {}
                    }
                })
                .child(
                    ui::input(model, "")
                        .test_id("palette.input")
                        .element_ref(&input_ref)
                        .label_fn(word(model, Msg::PaletteTitle))
                        .placeholder_fn(word(model, Msg::PalettePlaceholder))
                        .value(move || model.get().palette_query)
                        .on_change(move |v: &str| {
                            model.update(|m| {
                                m.palette_query = v.chars().take(120).collect();
                                m.palette_index = 0;
                            });
                        })
                        .on_submit(move |_| execute_selected(model)),
                )
                .child(scroll().max_h(px(340.0)).w_full().child(dynamic(move || {
                    let (items, _) = items_signal.get();
                    let m = model.get_untracked();
                    if items.is_empty() {
                        return text(m.word(Msg::PaletteEmpty))
                            .text_size(scale::text::sized(scale::text::CAPTION))
                            .text_color(move || palette(model).muted)
                            .py_4()
                            .into_element();
                    }
                    let mut list = view().w_full().gap_2();
                    let mut last_cat: Option<PaletteCategory> = None;
                    for (idx, item) in items.into_iter().enumerate() {
                        if last_cat != Some(item.category) {
                            last_cat = Some(item.category);
                            list = list.child(
                                text(m.word(item.category.heading()))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(scale::text::sized(scale::text::CAPTION))
                                    .text_color(move || palette(model).muted)
                                    .pt_1()
                                    .px_2(),
                            );
                        }
                        list = list.child(render_item(model, idx, item));
                    }
                    list.into_element()
                })))
                .into_element()
        })
        .cancel_fn(word(model, Msg::CloseDialog))
        .confirm_fn(word(model, Msg::MemoryOpenLinked))
        .confirm_disabled(move || {
            let m = model.get();
            search(&m, &m.palette_query).is_empty()
        })
        .open(move || model.get().palette_open)
        .on_cancel(move || close(model))
        .on_confirm(move || execute_selected(model))
}
