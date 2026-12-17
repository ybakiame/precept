use super::navigation::{Destination, current, go, go_setup, title_key};
use crate::*;
use features::setup;
use precept_ui_core::{Section, SetupTab, i18n::Msg};
use tokens::{compact, palette};

/// The daemon's state in one short word, and the dot that reinforces it.
fn status_of(m: &Model) -> (ui::Status, Msg) {
    use ui::Status;
    if m.wsl_reason().is_some() {
        return (Status::Down, Msg::StatusUnreachable);
    }
    match m.phase {
        Phase::Loading => (Status::Busy, Msg::StatusReading),
        Phase::Ready | Phase::Empty if m.live => (Status::Live, Msg::StatusConnected),
        Phase::Ready | Phase::Empty => (Status::Idle, Msg::StatusPreview),
        Phase::Error => (Status::Attention, Msg::StatusAttention),
        Phase::Unavailable if m.permission_denied => (Status::Down, Msg::StatusRefused),
        Phase::Unavailable => (Status::Down, Msg::StatusUnreachable),
    }
}

/// Short target name for the one-line sidebar status row (e.g. "archlinux").
fn short_target(m: &Model) -> String {
    match m.connection.target {
        precept_ui_core::connection::Target::Wsl if !m.connection.distribution.is_empty() => {
            m.connection.distribution.clone()
        }
        _ => target_words(m),
    }
}

/// The sidebar's foot: one line (status dot + target name only). The full state
/// stays in its tooltip and accessible name; pressing it opens Runtime checks →
/// Connection.
fn status_row(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || model.with(status_of).0);
    ui::button(model, "")
        .test_id("daemon.status")
        .label_fn(move || model.with(short_target).into())
        .truncate_label()
        .spoken(move || {
            let m = model.get();
            format!(
                "{} {} · {} · {} · {}",
                m.word(Msg::StatusOpensConnection),
                m.word(status_of(&m).1),
                target_words(&m),
                m.read_label(),
                m.read_time()
            )
            .into()
        })
        .variant(ui::ButtonVariant::Ghost)
        .size(ui::ButtonSize::Small)
        .blur_on_pointer_press()
        .full_width()
        .leading(ui::status_dot(model, move || state.get()))
        .tooltip(ui::tooltip(model, status_details(model)))
        .selected(move || {
            let m = model.get();
            current(&m) == Destination::RuntimeChecks && m.setup_tab == SetupTab::Connection
        })
        .on_press(move || go_setup(model, SetupTab::Connection))
}

fn status_details(model: Signal<Model>) -> impl IntoElement {
    view()
        .gap_1()
        .child(
            text(move || {
                let m = model.get();
                format!(
                    "{} · {} · {}",
                    m.word(status_of(&m).1),
                    target_words(&m),
                    m.read_label()
                )
            })
            .font_weight(FontWeight::MEDIUM)
            .text_size(ui::scale::text::sized(ui::scale::text::BODY)),
        )
        .child(
            text(move || model.get().read_time())
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
}

fn sidebar_key(d: Destination) -> Destination {
    match d {
        Destination::Assess => Destination::Sessions,
        other => other,
    }
}

fn destination(model: Signal<Model>, item: Destination, path: &'static str) -> AnyElement {
    let label_msg = if item == Destination::Sessions {
        Msg::ActivityDestination
    } else {
        title_key(item)
    };
    if item == Destination::Review {
        // Work waiting: an exact count from the daemon, or nothing.
        let count = computed(move || model.with(|m| m.review_count).filter(|n| *n > 0));
        return ui::nav_item_counted(
            model,
            ui::NavIdentity::new(item.test_id(), path),
            move || model.with(|m| m.word(label_msg)).into(),
            move || count.get(),
            move || {
                let m = model.get();
                match count.get() {
                    Some(n) => format!(
                        "{}, {}",
                        m.word(label_msg),
                        m.word(Msg::ReviewWaiting).replace("{n}", &n.to_string())
                    )
                    .into(),
                    None => m.word(label_msg).into(),
                }
            },
            move || sidebar_key(model.with(current)) == item,
            move || go(model, item),
        )
        .into_element();
    }
    if item == Destination::RuntimeChecks {
        let done = computed(move || model.with(setup::completed_count));
        let trailing = dynamic(move || {
            let n = done.get();
            if n == 2 {
                let pop = ui::motion::pop();
                return view()
                    .text_color(move || palette(model).success)
                    .bind_motion(&pop)
                    .child(ui::icon::glyph(icons::CHECK, ui::scale::icon::SM))
                    .into_element();
            }
            text(format!("{n}/2"))
                .tabular_nums()
                .text_size(ui::scale::text::sized(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .into_element()
        });
        return ui::nav_item_trailing(
            model,
            ui::NavIdentity::new(item.test_id(), path),
            move || model.with(|m| m.word(label_msg)).into(),
            trailing,
            move || sidebar_key(model.with(current)) == item,
            move || go(model, item),
        )
        .into_element();
    }
    if item == Destination::Agents {
        let attention = computed(move || {
            model
                .get()
                .agents
                .refresh
                .as_ref()
                .is_some_and(|r| r.count() > 0)
        });
        let trailing = dynamic(move || {
            if !attention.get() {
                return crate::ui::nothing();
            }
            ui::status_dot(model, || ui::Status::Warning).into_element()
        });
        return ui::nav_item_trailing(
            model,
            ui::NavIdentity::new(item.test_id(), path),
            move || model.with(|m| m.word(label_msg)).into(),
            trailing,
            move || sidebar_key(model.with(current)) == item,
            move || go(model, item),
        )
        .into_element();
    }
    ui::nav_item(
        model,
        ui::NavIdentity::new(item.test_id(), path),
        move || model.with(|m| m.word(label_msg)).into(),
        move || sidebar_key(model.with(current)) == item,
        move || go(model, item),
    )
    .into_element()
}

fn workspace_initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map(|ch| ch.to_uppercase().to_string())
        .unwrap_or_else(|| "P".into())
}

fn workspace_branch_line(m: &Model) -> String {
    let Some(p) = m.project() else {
        return String::new();
    };
    let r = &p.context.repository;
    let branch = r
        .branch
        .as_deref()
        .map(|b| precept_ui_core::presentation::sanitize(b, 48))
        .unwrap_or_else(|| m.word(Msg::Unknown).into());
    let clean = match r.dirty {
        Some(false) => m.word(Msg::WorktreeCleanLower),
        Some(true) => m.word(Msg::WorktreeChangesLower),
        None => m.word(Msg::Unknown),
    };
    format!("{branch} · {clean}")
}

/// The ONE workspace switcher in the app: 28px rounded avatar tile with the
/// workspace's initial, display name (500), "branch · clean/changes" in muted
/// caption (sans-serif), and a chevron; or an explicit Add workspace button
/// when no workspaces exist yet.
fn workspace_switcher(model: Signal<Model>) -> impl IntoElement {
    let names = computed(move || {
        let m = model.get();
        m.project_names
            .iter()
            .map(|name| m.display_name(name))
            .collect::<Vec<_>>()
    });
    dynamic(move || {
        let names = names.get();
        if names.is_empty() {
            return ui::button(model, "")
                .test_id("workspace.add")
                .label_fn(move || model.with(|m| m.word(Msg::AddWorkspaceCta)).into())
                .icon(icons::PLUS)
                .variant(ui::ButtonVariant::Default)
                .size(ui::ButtonSize::Small)
                .full_width()
                .on_press(move || {
                    go_setup(model, SetupTab::Workspaces);
                    model.update(|m| m.project_add.open = true);
                })
                .into_element();
        }
        let avatar = view()
            .size(px(ui::scale::disc::MD))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .rounded(px(7.0))
            .bg(move || palette(model).inset)
            .accessibility_elements_hidden(true)
            .child(
                text(move || workspace_initial(&current_project(model)))
                    .text_size(ui::scale::text::sized(ui::scale::text::SECTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || palette(model).primary),
            );
        names
            .into_iter()
            .enumerate()
            .fold(
                ui::menu(model, move || current_project(model).into())
                    .test_id("workspace.switcher")
                    .quiet()
                    .leading(avatar)
                    .subtitle(move || model.with(workspace_branch_line).into())
                    .spoken(move || {
                        let m = model.get();
                        m.word(Msg::WorkspaceSwitchSpoken)
                            .replace("{name}", &current_project(model))
                            .replace("{branch}", &workspace_branch_line(&m))
                            .into()
                    }),
                |menu, (index, name)| {
                    menu.item(
                        name,
                        move || model.with(|m| m.selected == index),
                        move || switch_project(model, index),
                    )
                },
            )
            .into_element()
    })
}

fn current_project(model: Signal<Model>) -> String {
    let m = model.get();
    m.selected_project
        .clone()
        .or_else(|| m.project().map(|p| p.name.clone()))
        .map(|name| m.display_name(&name))
        .unwrap_or_else(|| m.word(Msg::ChooseProject).into())
}

/// Where the data comes from, in words: the target and, for WSL, the distribution.
pub(crate) fn target_words(m: &Model) -> String {
    match m.connection.target {
        precept_ui_core::connection::Target::Wsl if !m.connection.distribution.is_empty() => {
            format!("{} · {}", m.target_label(), m.connection.distribution)
        }
        _ => m.target_label().into(),
    }
}

pub(super) fn sidebar(model: Signal<Model>) -> impl IntoElement {
    use Destination::*;
    let work = [
        (Dashboard, icons::section_path(Section::Dashboard)),
        (Review, icons::REVIEW),
        (Rules, icons::section_path(Section::Rules)),
        (Sessions, icons::LIST),
        (Memory, icons::MEMORY),
        (ProjectAccess, icons::AGENTS),
    ];
    let global_items = [
        (GlobalRules, icons::section_path(Section::Rules)),
        (Workspaces, icons::section_path(Section::Projects)),
        (Agents, icons::AGENTS),
        (PersonalSync, icons::SYNC),
    ];
    let system_items = [
        (RuntimeChecks, icons::CONNECTION),
        (Diagnostics, icons::section_path(Section::Diagnostics)),
    ];
    let foot = [(Settings, icons::SETTINGS)];
    let row = || {
        view()
            .gap_0p5()
            .style_when(compact, |s| s.flex_row().flex_wrap().gap_1())
    };
    // Each indicator measures its rows in the same scrolling coordinate space.
    let slide = ui::Slide::<Destination>::default();
    let rows = &slide;
    let work_group = row().children(
        work.into_iter()
            .map(move |(d, path)| rows.row(d, destination(model, d, path))),
    );
    let pinned = ui::Slide::<Destination>::default();
    let foot_ref = element_ref();
    let foot_indicator = pinned.indicator(
        foot_ref,
        move || sidebar_key(model.with(current)),
        tokens::compact,
        move || tokens::surface_palette(model),
        ui::scale::radius::control,
    );
    let foot_group = row().children(
        foot.into_iter()
            .map(|(d, path)| pinned.row(d, destination(model, d, path))),
    );
    let container = element_ref();
    let indicator = slide.indicator(
        container,
        move || sidebar_key(model.with(current)),
        tokens::compact,
        move || tokens::surface_palette(model),
        ui::scale::radius::control,
    );
    let group = |key, items: &[(Destination, &'static str)]| {
        row()
            .child(
                view()
                    .style_when(compact, |s| s.hidden())
                    .child(ui::nav_group_header(model, key)),
            )
            .children(
                items
                    .iter()
                    .map(|&(d, path)| rows.row(d, destination(model, d, path))),
            )
    };
    view()
        .w(move || {
            px(if compact() {
                (window().width.0 - 16.0).max(1.0)
            } else {
                ui::scale::layout::SIDEBAR
            })
        })
        .flex_shrink_0()
        .gap_3()
        .px_2()
        .pb_2()
        .pt_1()
        // The column's rest under the brand bar, so the foot group sits at
        // the bottom; a wrapped row when compact.
        .style_when(move || !compact(), |s| s.flex_1().min_h_0())
        .style_when(compact, |s| s.p_2().gap_2())
        .child(
            view()
                .flex_shrink_0()
                .style_when(compact, |s| s.w(px(180.0)))
                .child(workspace_switcher(model)),
        )
        .child(
            scroll()
                .style_when(move || !compact(), |s| s.flex_1().min_h_0())
                .child(
                    view()
                        .element_ref(&container)
                        .gap_3()
                        .child(indicator)
                        .child(slide.group(work_group))
                        .child(slide.group(group(Msg::GlobalGroup, &global_items)))
                        .child(slide.group(group(Msg::SetupGroup, &system_items))),
                ),
        )
        .child(
            view()
                .flex_shrink_0()
                .element_ref(&foot_ref)
                .child(foot_indicator)
                .child(pinned.group(foot_group)),
        )
        // The foot: hairline, then one-line daemon status + search + shortcuts.
        .child(
            view()
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .gap_1()
                .pt_2()
                .border_t_1()
                .border_color(move || palette(model).hairline)
                .child(view().flex_1().min_w_0().child(status_row(model)))
                .child(
                    ui::icon_button(model, icons::SEARCH, move || {
                        model.with(|m| m.word(Msg::KeyPaletteOpen)).into()
                    })
                    .test_id("palette.open")
                    .variant(ui::ButtonVariant::Ghost)
                    .size(ui::ButtonSize::Small)
                    .tooltip(ui::tooltip(
                        model,
                        ui::keycaps(
                            model,
                            model
                                .get_untracked()
                                .keymap
                                .primary("palette.open")
                                .as_deref()
                                .unwrap_or("mod+k"),
                        ),
                    ))
                    .on_press(move || features::palette::open(model)),
                )
                .child(
                    ui::icon_button(model, icons::KEYBOARD, move || {
                        model.with(|m| m.word(Msg::KeysTitle)).into()
                    })
                    .test_id("shortcuts.open")
                    .variant(ui::ButtonVariant::Ghost)
                    .size(ui::ButtonSize::Small)
                    .selected(move || model.with(|m| m.shortcuts_open))
                    .on_press(move || crate::shortcuts::open(model)),
                ),
        )
}

/// The brand at the top of the sidebar, level with the window's buttons;
/// dragging it moves the window.
pub(super) fn brand_bar(model: Signal<Model>) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(ui::scale::layout::TITLE_BAR))
        .px_4()
        // After macOS's traffic lights, which sit over this bar.
        .pl(move || px(16.0 + super::chrome::controls_inset()))
        .flex_shrink_0()
        .window_drag(true)
        .bg(move || tokens::canvas_chrome(model))
        .style_when(compact, |s| s.hidden())
        .child(ui::icon::brand(model, ui::scale::icon::LG))
        .child(
            text("Precept")
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(ui::scale::text::sized(ui::scale::text::BODY)),
        )
}
