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

/// The sidebar's foot: the daemon's state and target, always visible; it
/// opens Runtime checks on the Connection tab.
fn status_row(model: Signal<Model>) -> impl IntoElement {
    let state = computed(move || status_of(&model.get()).0);
    ui::button(model, "")
        .test_id("daemon.status")
        .label_fn(move || {
            let m = model.get();
            // One line in the sidebar: under WSL the distribution alone; the
            // tooltip and the spoken name carry the full target.
            let place = match m.connection.target {
                precept_ui_core::connection::Target::Wsl
                    if !m.connection.distribution.is_empty() =>
                {
                    m.connection.distribution.clone()
                }
                _ => target_words(&m),
            };
            format!("{} · {place}", m.word(status_of(&m).1)).into()
        })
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
        .variant(ui::ButtonVariant::Default)
        .size(ui::ButtonSize::Small)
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
                format!("{} · {}", target_words(&m), m.read_label())
            })
            .font_weight(FontWeight::MEDIUM)
            .text_size(px(ui::scale::text::BODY)),
        )
        .child(
            text(move || model.get().read_time())
                .text_size(px(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted),
        )
}

fn group_label(model: Signal<Model>, key: Msg) -> impl IntoElement {
    text(move || model.get().word(key))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(ui::scale::text::CAPTION))
        .text_color(move || palette(model).muted)
        .px_2()
        .style_when(compact, |s| s.hidden())
}

fn sidebar_key(d: Destination) -> Destination {
    match d {
        Destination::Handoff | Destination::Assess => Destination::Sessions,
        other => other,
    }
}

fn setup_destination(d: Destination) -> bool {
    matches!(
        d,
        Destination::RuntimeChecks
            | Destination::Workspaces
            | Destination::Agents
            | Destination::PersonalSync
    )
}

fn destination(model: Signal<Model>, item: Destination, path: &'static str) -> AnyElement {
    let label_msg = if item == Destination::Sessions {
        Msg::ActivityDestination
    } else {
        title_key(item)
    };
    if item == Destination::Review {
        // Work waiting: an exact count from the daemon, or nothing.
        let count = computed(move || model.get().review_count.filter(|n| *n > 0));
        return ui::nav_item_counted(
            model,
            ui::NavIdentity::new(item.test_id(), path),
            move || model.get().word(label_msg).into(),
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
            move || sidebar_key(current(&model.get())) == item,
            move || go(model, item),
        )
        .into_element();
    }
    if item == Destination::RuntimeChecks {
        let done = computed(move || setup::completed_count(&model.get()));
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
                .text_size(px(ui::scale::text::CAPTION))
                .text_color(move || palette(model).muted)
                .into_element()
        });
        return ui::button(model, "")
            .test_id(item.test_id())
            .label_fn(move || model.get().word(label_msg).into())
            .variant(ui::ButtonVariant::Ghost)
            .icon(path)
            .full_width()
            .selected(move || sidebar_key(current(&model.get())) == item)
            .quiet_selection(move || !compact())
            .trailing(trailing)
            .on_press(move || go(model, item))
            .into_element();
    }
    ui::nav_item(
        model,
        ui::NavIdentity::new(item.test_id(), path),
        move || model.get().word(label_msg).into(),
        move || sidebar_key(current(&model.get())) == item,
        move || go(model, item),
    )
    .into_element()
}

/// The ONE workspace switcher in the app: lists the daemon's ready workspaces
/// with the active one checked, or guides the user straight to Runtime checks
/// → Workspaces when none exist yet.
fn workspace_switcher(model: Signal<Model>) -> impl IntoElement {
    // The operator's display names, in the daemon's order of names.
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
                .label_fn(move || model.get().word(Msg::AddWorkspaceCta).into())
                .icon(icons::PLUS)
                .variant(ui::ButtonVariant::Default)
                .size(ui::ButtonSize::Small)
                .full_width()
                .on_press(move || go_setup(model, SetupTab::Workspaces))
                .into_element();
        }
        let switcher = names.into_iter().enumerate().fold(
            ui::menu(model, move || current_project(model).into()).test_id("workspace.switcher"),
            |menu, (index, name)| {
                menu.item(
                    name,
                    move || model.get().selected == index,
                    move || switch_project(model, index),
                )
            },
        );
        let branch_line = dynamic(move || {
            if compact() {
                return view().into_element();
            }
            let m = model.get();
            let Some(p) = m.project() else {
                return view().into_element();
            };
            let r = &p.context.repository;
            let branch = r
                .branch
                .as_deref()
                .map(|b| precept_ui_core::presentation::sanitize(b, 48))
                .unwrap_or_else(|| m.word(Msg::Unknown).into());
            let clean = match r.dirty {
                Some(false) => m.word(Msg::NoChanges),
                Some(true) => m.word(Msg::HasChanges),
                None => m.word(Msg::Unknown),
            };
            view()
                .px_2()
                .child(
                    text(format!("{branch} · {clean}"))
                        .font_family(crate::ui::fonts::UI_MONO)
                        .text_size(px(ui::scale::text::CAPTION))
                        .text_color(move || palette(model).muted),
                )
                .into_element()
        });
        view()
            .gap_1()
            .child(switcher)
            .child(branch_line)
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
    // Workspace: Overview, Review, Rules, Activity (Sessions / Handoff / Assess), and Memory.
    let work = [
        (Dashboard, icons::section_path(Section::Dashboard)),
        (Review, icons::REVIEW),
        (Rules, icons::section_path(Section::Rules)),
        (Sessions, icons::LIST),
        (Memory, icons::MEMORY),
    ];
    // Set up follows the launch guide: connection and Profile, workspace
    // registration, then access for the workspace selected above.
    let setup_items = [
        (RuntimeChecks, icons::CONNECTION),
        (Workspaces, icons::section_path(Section::Projects)),
        (Agents, icons::AGENTS),
        (PersonalSync, icons::SYNC),
    ];
    let foot = [
        (Diagnostics, icons::section_path(Section::Diagnostics)),
        (Settings, icons::SETTINGS),
    ];
    let row = || {
        view()
            .gap_0p5()
            .style_when(compact, |s| s.flex_row().flex_wrap().gap_1())
    };
    // One selection slides between every destination row, across groups.
    let slide = ui::Slide::<Destination>::default();
    let rows = &slide;
    let work_group = row().children(
        work.into_iter()
            .map(move |(d, path)| rows.row(d, destination(model, d, path))),
    );
    let setup_group = row().children(
        setup_items
            .into_iter()
            .map(move |(d, path)| rows.row(d, destination(model, d, path))),
    );
    let foot_group = row().children(
        foot.into_iter()
            .map(move |(d, path)| rows.row(d, destination(model, d, path))),
    );
    let setup_collapsed = move || {
        let m = model.get();
        !compact() && m.setup_group_collapsed && !setup_destination(current(&m))
    };
    let setup_hidden = computed(setup_collapsed);
    let container = element_ref();
    let indicator = slide.indicator(model, container, move || sidebar_key(current(&model.get())));
    let slide_for_collapse = slide.clone();
    effect(move || {
        let _ = setup_hidden.get();
        slide_for_collapse.invalidate();
    });
    let setup_header = view().style_when(compact, |s| s.hidden()).child(
        ui::button(model, "")
            .test_id("sidebar.setup-toggle")
            .label_fn(move || model.get().word(Msg::SetupGroup).into())
            .spoken(move || model.get().word(Msg::SetupGroupToggle).into())
            .variant(ui::ButtonVariant::Ghost)
            .size(ui::ButtonSize::Small)
            .full_width()
            .trailing(dynamic(move || {
                let m = model.get();
                let collapsed = setup_collapsed();
                let icon = if collapsed {
                    icons::CHEVRON_RIGHT
                } else {
                    icons::CHEVRON_DOWN
                };
                let mut trail = view().flex_row().items_center().gap_1();
                if collapsed && setup::completed_count(&m) == 2 {
                    trail = trail.child(
                        view()
                            .text_color(move || palette(model).success)
                            .child(ui::icon::glyph(icons::CHECK, ui::scale::icon::SM)),
                    );
                }
                trail
                    .child(
                        view()
                            .text_color(move || palette(model).muted)
                            .child(ui::icon::glyph(icon, ui::scale::icon::SM)),
                    )
                    .into_element()
            }))
            .on_press(move || model.update(|m| m.setup_group_collapsed = !m.setup_group_collapsed)),
    );
    view()
        .element_ref(&container)
        .child(indicator)
        .w(move || {
            px(if compact() {
                (window().width.0 - 16.0).max(1.0)
            } else {
                ui::scale::layout::SIDEBAR
            })
        })
        .flex_shrink_0()
        .gap_4()
        .p_3()
        // The column's rest under the brand bar, so the foot group sits at
        // the bottom; a wrapped row when compact.
        .style_when(move || !compact(), |s| s.flex_1())
        .style_when(compact, |s| s.p_2().gap_2())
        .child(
            slide.group(
                view()
                    .gap_1p5()
                    .child(group_label(model, Msg::WorkspaceGroup))
                    .child(
                        view()
                            .style_when(compact, |s| s.w(px(180.0)))
                            .child(workspace_switcher(model)),
                    )
                    .child(work_group),
            ),
        )
        .child(
            slide.group(
                view().gap_1().child(setup_header).child(
                    view()
                        .style_when(setup_collapsed, |s| s.hidden())
                        .accessibility_elements_hidden(setup_collapsed)
                        .child(setup_group),
                ),
            ),
        )
        .child(view().flex_1().style_when(compact, |s| s.hidden()))
        .child(slide.group(foot_group))
        // The foot: the daemon's state, command palette launcher, and keyboard shortcuts.
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_1()
                .child(view().flex_1().min_w_0().child(status_row(model)))
                .child(
                    ui::icon_button(model, icons::SEARCH, move || {
                        model.get().word(Msg::KeyPaletteOpen).into()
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
                        model.get().word(Msg::KeysTitle).into()
                    })
                    .test_id("shortcuts.open")
                    .variant(ui::ButtonVariant::Ghost)
                    .size(ui::ButtonSize::Small)
                    .selected(move || model.get().shortcuts_open)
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
        .flex_shrink_0()
        .window_drag(true)
        .bg(move || tokens::canvas_chrome(model))
        .style_when(compact, |s| s.hidden())
        .child(ui::icon::brand(model, ui::scale::icon::LG))
        .child(
            text("Precept")
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(ui::scale::text::BODY)),
        )
}
