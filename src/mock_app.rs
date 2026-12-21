//! A fake photo editor used as a backdrop for overlay demos, so notes,
//! arrows and the agent cursor have something to point at.

use gpui::{Div, FontWeight, Pixels, Point, div, img, prelude::*, px};

use crate::{theme::*, widgets::ico};

pub const W: f32 = 980.;
pub const H: f32 = 620.;
pub const TITLE_H: f32 = 36.;
pub const MENU_H: f32 = 28.;
pub const TOOLS_W: f32 = 48.;
pub const PANEL_W: f32 = 220.;
pub const TOOLS: [&str; 6] = ["move", "marquee", "lasso", "quick-select", "brush", "type"];
pub const MENUS: [&str; 9] = ["File", "Edit", "Image", "Layer", "Select", "Filter", "View", "Window", "Help"];

/// Stage-relative centre of tool `i`.
pub fn tool_center(i: usize) -> (f32, f32) {
    (TOOLS_W / 2., TITLE_H + MENU_H + 12. + i as f32 * 42. + 18.)
}

/// Stage-relative image rect (x, y, w, h).
pub fn image_rect() -> (f32, f32, f32, f32) {
    let body_h = H - TITLE_H - MENU_H;
    let area_w = W - TOOLS_W - PANEL_W;
    (TOOLS_W + (area_w - 640.) / 2., TITLE_H + MENU_H + (body_h - 400.) / 2., 640., 400.)
}

pub fn layer_row_center(i: usize) -> (f32, f32) {
    (W - PANEL_W / 2., TITLE_H + MENU_H + 44. + 20. + i as f32 * 40.)
}

pub fn menu_center(i: usize) -> (f32, f32) {
    // approximate: 12px padding + measured-ish widths of the labels
    let widths = [26., 28., 38., 36., 38., 34., 32., 52., 30.];
    let mut x = 10.;
    for w in widths.iter().take(i) {
        x += w + 18.;
    }
    (x + widths[i] / 2., TITLE_H + MENU_H / 2.)
}

pub fn render(origin: Point<Pixels>, highlighted_tool: Option<usize>, opacity: f32) -> Div {
    let fg = c(0xD7D8DB);
    let dim = c(0x9A9CA3);
    let mut tools = div().flex().flex_col().items_center().gap(px(6.)).pt(px(12.));
    for (i, t) in TOOLS.iter().enumerate() {
        let on = highlighted_tool == Some(i);
        tools = tools.child(
            div()
                .size(px(36.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.bg(c(0x4A4D55)).border_1().border_color(c(0x7A7E88)))
                .child(ico(t, 19., if on { c(0xFFFFFF) } else { fg })),
        );
    }

    let mut menus = div().flex().items_center().gap(px(18.)).pl(px(10.)).h(px(MENU_H)).bg(c(0x2A2B2F));
    for m in MENUS {
        menus = menus.child(div().text_size(px(13.)).text_color(c(0xC9CACD)).child(m));
    }

    let layer = |name: &str, sel: bool, thumb: u32| {
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(40.))
            .px(px(12.))
            .when(sel, |d| d.bg(c(0x3A3D44)))
            .child(ico("eye", 15., dim))
            .child(div().size(px(26.)).rounded(px(4.)).bg(c(thumb)).border_1().border_color(c(0x55585F)))
            .child(div().text_size(px(13.)).text_color(fg).child(name.to_string()))
    };

    let (ix, iy, _, _) = image_rect();

    div()
        .absolute()
        .left(origin.x)
        .top(origin.y)
        .w(px(W))
        .h(px(H))
        .opacity(opacity)
        .rounded(px(10.))
        .overflow_hidden()
        .bg(c(0x1B1C1F))
        .border_1()
        .border_color(c(0x3A3B40))
        .shadow(menu_shadow())
        .flex()
        .flex_col()
        // title bar
        .child(
            div()
                .flex()
                .items_center()
                .h(px(TITLE_H))
                .bg(c(0x1F2023))
                .pl(px(12.))
                .gap(px(8.))
                .child(
                    div()
                        .size(px(18.))
                        .rounded(px(4.))
                        .bg(linear_gradient_pink())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(ico("image", 12., c(0xFFFFFF))),
                )
                .child(div().text_size(px(12.5)).text_color(c(0xBFC1C6)).child("Blossoms.png - Photo Studio"))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .child(div().w(px(46.)).flex().justify_center().child(ico("minus", 14., dim)))
                        .child(div().w(px(46.)).flex().justify_center().child(ico("square", 12., dim)))
                        .child(div().w(px(46.)).flex().justify_center().child(ico("x", 14., dim))),
                ),
        )
        .child(menus)
        // body
        .child(
            div()
                .flex()
                .flex_1()
                .child(div().w(px(TOOLS_W)).h_full().bg(c(0x26272B)).child(tools))
                .child(
                    div().flex_1().h_full().relative().child(
                        img("mock/blossoms.svg")
                            .absolute()
                            .left(px(ix - TOOLS_W))
                            .top(px(iy - TITLE_H - MENU_H))
                            .w(px(640.))
                            .h(px(400.)),
                    ),
                )
                .child(
                    div()
                        .w(px(PANEL_W))
                        .h_full()
                        .bg(c(0x26272B))
                        .border_l_1()
                        .border_color(c(0x34363B))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .h(px(44.))
                                .px(px(12.))
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(0xE6E7EA))
                                .child(ico("layers", 15., fg))
                                .child("Layers"),
                        )
                        .child(layer("Blossoms", true, 0xF1B3CB))
                        .child(layer("Sky", false, 0x8EC0EA))
                        .child(layer("Background", false, 0xE9EEF3))
                        .child(div().h(px(1.)).bg(c(0x34363B)).mt(px(12.)))
                        .child(
                            div()
                                .px(px(12.))
                                .pt(px(12.))
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(0xE6E7EA))
                                .child("Properties"),
                        )
                        .child(slider("Exposure", 0.52))
                        .child(slider("Saturation", 0.64))
                        .child(slider("Softness", 0.30)),
                ),
        )
}

fn slider(label: &str, v: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(12.))
        .pt(px(12.))
        .child(div().text_size(px(12.)).text_color(c(0xA9ABB1)).child(label.to_string()))
        .child(
            div()
                .relative()
                .h(px(4.))
                .rounded_full()
                .bg(c(0x3A3D44))
                .child(div().absolute().left_0().top_0().h_full().w(px(196. * v)).rounded_full().bg(c(0x6FA8F6)))
                .child(
                    div()
                        .absolute()
                        .left(px(196. * v - 6.))
                        .top(px(-4.))
                        .size(px(12.))
                        .rounded_full()
                        .bg(c(0xF2F2F4)),
                ),
        )
}

fn linear_gradient_pink() -> gpui::Background {
    gpui::linear_gradient(
        135.,
        gpui::linear_color_stop(c(0xF59AC0), 0.),
        gpui::linear_color_stop(c(0x8F6CF0), 1.),
    )
}
