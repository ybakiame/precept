//! The app's `Sheet`: supplementary work beside the page, from the trailing
//! edge over a scrim (the `nsh/base` sheet: focus, Escape and backdrop
//! dismissal, a dialog role named by its title). A header with the title and
//! a Close button, a scrolling body and a footer for the sheet's actions.
//! The caller owns whether it is open and closes it in `on_close`.
use super::prelude::*;
use nsh_base::{SheetEvent, sheet as base_sheet};
use std::rc::Rc;

type LabelFn = Rc<dyn Fn() -> SharedString>;
type ContentFn = Rc<dyn Fn() -> AnyElement>;

pub struct Sheet {
    model: Signal<Model>,
    title: LabelFn,
    subtitle: Option<LabelFn>,
    close: LabelFn,
    open: Rc<dyn Fn() -> bool>,
    on_close: Option<Rc<dyn Fn()>>,
    body: Option<ContentFn>,
    footer: Option<ContentFn>,
    width: f32,
}

pub fn sheet(model: Signal<Model>) -> Sheet {
    Sheet {
        model,
        title: Rc::new(|| "".into()),
        subtitle: None,
        close: Rc::new(|| "Close".into()),
        open: Rc::new(|| false),
        on_close: None,
        body: None,
        footer: None,
        width: scale::layout::SHEET,
    }
}

impl Sheet {
    pub fn title_fn(mut self, title: impl Fn() -> SharedString + 'static) -> Self {
        self.title = Rc::new(title);
        self
    }
    /// Optional muted caption line under the sheet title.
    pub fn subtitle_fn(mut self, subtitle: impl Fn() -> SharedString + 'static) -> Self {
        self.subtitle = Some(Rc::new(subtitle));
        self
    }
    /// The Close button's name (localized).
    pub fn close_fn(mut self, label: impl Fn() -> SharedString + 'static) -> Self {
        self.close = Rc::new(label);
        self
    }
    pub fn open(mut self, open: impl Fn() -> bool + 'static) -> Self {
        self.open = Rc::new(open);
        self
    }
    pub fn on_close(mut self, on_close: impl Fn() + 'static) -> Self {
        self.on_close = Some(Rc::new(on_close));
        self
    }
    /// The content (made once; keep it current with bindings or `dynamic`).
    pub fn body(mut self, body: impl Fn() -> AnyElement + 'static) -> Self {
        self.body = Some(Rc::new(body));
        self
    }
    /// A wider sheet (a list with several lanes); the default suits a record.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    /// The sheet's actions, pinned below the body.
    pub fn footer(mut self, footer: impl Fn() -> AnyElement + 'static) -> Self {
        self.footer = Some(Rc::new(footer));
        self
    }
}

impl IntoElement for Sheet {
    fn into_element(self) -> AnyElement {
        let Sheet {
            model,
            title,
            subtitle,
            close,
            open,
            on_close,
            body,
            footer,
            width,
        } = self;
        let close_cb = on_close.clone();
        let changed = on_close.clone();
        let label = title.clone();
        base_sheet()
            .open(move || Some(open()))
            .side(Placement::Right)
            .accessibility_label(move || Some(label()))
            .on_open_change(move |e: &SheetEvent| {
                if let SheetEvent::OpenChange(false, _) = e
                    && let Some(cb) = &changed
                {
                    cb();
                }
            })
            .backdrop_style(|s| s.bg(black().opacity(0.5)))
            .popup_style(move |s| {
                // Read where the window is known: on a narrow window the
                // sheet leaves 32 points of the page showing.
                s.w(move || px((window().width.0 - 32.0).clamp(280.0, width)))
                    .h_full()
                    .border_l_1()
                    // Bindings: the sheet is mounted once and must follow a
                    // light/dark or theme change.
                    .border_color(move || palette(model).hairline)
                    .bg(move || palette(model).raised)
                    .text_color(move || palette(model).text)
                    .shadow_xl()
            })
            .child({
                let mut panel = view()
                    .size_full()
                    .child(
                        view()
                            .flex_row()
                            .items_start()
                            .gap_2()
                            .px_4()
                            .py_3()
                            .border_b_1()
                            .border_color(move || palette(model).hairline)
                            .child({
                                let mut head = view().flex_1().min_w_0().gap_0p5().child(
                                    text({
                                        let title = title.clone();
                                        move || title()
                                    })
                                    .role(AccessibilityRole::Header)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(scale::text::sized(scale::text::SUBTITLE)),
                                );
                                if let Some(sub) = subtitle {
                                    head = head.child(
                                        text(move || sub())
                                            .text_size(scale::text::sized(scale::text::CAPTION))
                                            .text_color(move || palette(model).muted),
                                    );
                                }
                                head
                            })
                            .child(
                                super::button::button(model, "")
                                    .label_fn({
                                        let close = close.clone();
                                        move || close()
                                    })
                                    .variant(super::button::ButtonVariant::Ghost)
                                    .size(super::button::ButtonSize::Small)
                                    .on_press(move || {
                                        if let Some(cb) = &close_cb {
                                            cb();
                                        }
                                    }),
                            ),
                    )
                    .child(
                        scroll().flex_1().min_h_0().child(
                            view()
                                .p_4()
                                .gap_4()
                                .flex_shrink_0()
                                .children(body.as_ref().map(|b| b())),
                        ),
                    );
                if let Some(footer) = &footer {
                    panel = panel.child(
                        view()
                            .px_4()
                            .py_3()
                            .border_t_1()
                            .border_color(move || palette(model).hairline)
                            .child(footer()),
                    );
                }
                panel
            })
            .into_element()
    }
}
