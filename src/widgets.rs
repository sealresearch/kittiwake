//! Small shared building blocks: icons, the brand tab, buttons, a toggle, a
//! borderless dropdown and the Windows close button.

use std::rc::Rc;

use gpui::{
    Anchor, AnchoredPositionMode, AnyElement, Bounds, Context, Div, ElementId, FontWeight, Hsla,
    InteractiveElement, IntoElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Svg, Window, WindowControlArea, anchored, deferred, div,
    point, prelude::*, px, size, svg, white,
};

use crate::{assets::icon, theme::*};

pub fn ico(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(icon(name)).size(px(size)).flex_none().text_color(color)
}

/// The one-colour gull mark.
pub fn glyph(size: f32, color: Hsla) -> Svg {
    svg().path("brand/glyph.svg").size(px(size)).flex_none().text_color(color)
}

/// Concave fillets on both top corners of a tab, so it flares into the edge
/// it hangs from (like a browser tab meeting its tab strip, upside down).
/// `d` must be `relative()`; the flares sit just outside its left and right.
///
/// Each flare is a thick ring clipped to a small square beside the tab: what
/// shows is the square minus a quarter circle. (GPUI paths get clipped at the
/// very top of a window, so this is built from quads instead.)
pub fn with_flares(d: Div, r: f32, color: Hsla) -> Div {
    let flare = |left: bool| {
        // the square is one pixel wider and tucks under the tab: no seam
        let w = r + 1.;
        let t = r * 0.6 + 1.;
        let outer = r + t;
        let centre_x = if left { 0. } else { w };
        let ring = div()
            .absolute()
            .left(px(centre_x - outer))
            .top(px(r - outer))
            .size(px(2. * outer))
            .rounded_full()
            .border(px(t))
            .border_color(color);
        let square = div().absolute().top_0().w(px(w)).h(px(r)).overflow_hidden().child(ring);
        if left { square.left(px(-r)) } else { square.right(px(-r)) }
    };
    d.child(flare(true)).child(flare(false))
}

/// The cobalt tab that hangs from the top edge of every Kittiwake surface.
pub fn brand_tab(w: f32, h: f32, glyph_size: f32) -> Div {
    let tab = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(w))
        .h(px(h))
        .rounded_b(px(10.))
        .bg(c(COBALT))
        .child(glyph(glyph_size, white()));
    with_flares(tab, 14., c(COBALT))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    /// Cobalt: the one thing to do next.
    Primary,
    /// Text only, for "not now" style choices.
    Quiet,
    Disabled,
    /// Cobalt text, sits inline in a row.
    Link,
    /// Bordered, for the developer controls.
    Outline,
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, kind: Btn) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(36.))
        .px(px(18.))
        .rounded(px(10.))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(label.into());
    match kind {
        Btn::Primary => base
            .bg(c(COBALT))
            .text_color(white())
            .cursor_pointer()
            .hover(|s| s.bg(c(COBALT_DEEP))),
        Btn::Quiet => base
            .px(px(14.))
            .text_color(c(INK_2))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .hover(|s| s.bg(c(MIST)).text_color(c(INK))),
        Btn::Disabled => base.bg(c(MIST)).text_color(c(INK_3)),
        Btn::Link => base
            .h(px(30.))
            .px(px(8.))
            .rounded(px(8.))
            .text_color(c(COBALT))
            .cursor_pointer()
            .hover(|s| s.bg(ca(COBALT, 0.08))),
        Btn::Outline => base
            .h(px(30.))
            .px(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(c(LINE))
            .bg(white())
            .text_size(px(13.))
            .font_weight(FontWeight::NORMAL)
            .text_color(c(INK))
            .cursor_pointer()
            .hover(|s| s.bg(c(MIST))),
    }
}

pub fn toggle(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .w(px(38.))
        .h(px(22.))
        .rounded_full()
        .p(px(3.))
        .cursor_pointer()
        .bg(if on { c(COBALT) } else { c(0xC9CFE0) })
        .when(on, |d| d.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(white()))
}

/// The Windows close button, for windows opened with `titlebar: None`.
pub fn close_button(fg: Hsla) -> Stateful<Div> {
    div()
        .id("caption-close")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(46.))
        .h(px(34.))
        .rounded_tr(px(8.))
        .group("caption-close")
        .window_control_area(WindowControlArea::Close)
        .hover(|s| s.bg(c(0xC42B1C)))
        .child(ico("x", 14., fg).group_hover("caption-close", |s| s.text_color(white())))
}

pub struct MenuItem {
    pub label: SharedString,
    pub detail: Option<SharedString>,
    pub recommended: bool,
    pub disabled: Option<SharedString>,
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self { label: label.into(), detail: None, recommended: false, disabled: None }
    }
    pub fn detail(mut self, d: impl Into<SharedString>) -> Self {
        self.detail = Some(d.into());
        self
    }
    pub fn recommended(mut self, yes: bool) -> Self {
        self.recommended = yes;
        self
    }
    pub fn disabled_because(mut self, why: Option<&'static str>) -> Self {
        self.disabled = why.map(SharedString::from);
        self
    }
}

/// Views that host dropdowns keep track of which one is open.
pub trait HasMenus: 'static + Sized {
    fn open_menu(&mut self) -> &mut Option<SharedString>;
}

/// A value you can click to change: plain text and a chevron, no border.
/// The menu opens below it, left-aligned.
pub fn dropdown<V: HasMenus>(
    id: &'static str,
    current: impl Into<SharedString>,
    items: Vec<MenuItem>,
    selected: usize,
    open: bool,
    menu_width: f32,
    cx: &mut Context<V>,
    on_pick: impl Fn(&mut V, usize, &mut Window, &mut Context<V>) + 'static,
) -> AnyElement {
    let on_pick = Rc::new(on_pick);
    let trigger = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .h(px(32.))
        .ml(px(-10.))
        .px(px(10.))
        .rounded(px(8.))
        .when(open, |d| d.bg(c(MIST)))
        .text_size(px(14.))
        .text_color(c(INK))
        .cursor_pointer()
        .hover(|s| s.bg(c(MIST)))
        .on_click(cx.listener(move |this, _, _, cx| {
            let slot = this.open_menu();
            *slot = if slot.as_deref() == Some(id) { None } else { Some(id.into()) };
            cx.notify();
        }))
        .child(current.into())
        .child(ico("chevron-down", 13., c(INK_3)));

    let mut wrap = div().relative().flex_none().child(trigger);
    if open {
        let mut menu = div()
            .id((id, 9999usize))
            .occlude()
            .w(px(menu_width))
            .p(px(6.))
            .rounded(px(12.))
            .bg(white())
            .border_1()
            .border_color(c(LINE))
            .shadow(menu_shadow())
            .flex()
            .flex_col()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                *this.open_menu() = None;
                cx.notify();
            }));
        for (i, item) in items.into_iter().enumerate() {
            let pick = on_pick.clone();
            let enabled = item.disabled.is_none();
            let is_sel = i == selected;
            let row = div()
                .id((id, i))
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(c(MIST))))
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |this, _, window, cx| {
                        *this.open_menu() = None;
                        pick(this, i, window, cx);
                        cx.notify();
                    }))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(14.))
                                .text_color(if enabled { c(INK) } else { c(INK_3) })
                                .child(item.label)
                                .when(item.recommended, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(c(COBALT))
                                            .child("Recommended"),
                                    )
                                }),
                        )
                        .when_some(item.detail.filter(|_| enabled), |d, det| {
                            d.child(div().text_size(px(12.5)).text_color(c(INK_3)).child(det))
                        })
                        .when_some(item.disabled, |d, why| {
                            d.child(div().text_size(px(12.5)).text_color(c(INK_3)).child(why))
                        }),
                )
                .child(
                    div()
                        .w(px(16.))
                        .pt(px(2.))
                        .flex_none()
                        .when(is_sel, |d| d.child(ico("check", 15., c(COBALT)))),
                );
            menu = menu.child(row);
        }
        // Below the value; flips above it when there's no room underneath,
        // and stays inside the window either way.
        let trigger = Bounds::new(point(px(-10.), px(0.)), size(px(0.), px(32.)));
        wrap = wrap.child(
            deferred(
                anchored()
                    .position_mode(AnchoredPositionMode::Local)
                    .attach(trigger, Anchor::BottomLeft)
                    .anchor(Anchor::TopLeft)
                    .offset(point(px(0.), px(4.)))
                    .child(menu),
            )
            .with_priority(1),
        );
    }
    wrap.into_any_element()
}
