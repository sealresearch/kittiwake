//! The Memory window: the names and tags you gave things, each with a way to
//! forget it. They're made by typing in the tab; `memory.rs` keeps them.

use gpui::{Context, Div, FontWeight, IntoElement, Render, SharedString, Window, div, prelude::*, px};

use crate::{
    memory::Memory,
    setup::frame,
    theme::*,
    widgets::{Btn, button},
};

pub const WIDTH: f32 = 460.;
pub const HEIGHT: f32 = 520.;

pub struct Remembered {
    /// "Forget all" was clicked once.
    sure: bool,
    /// The file couldn't be written.
    trouble: Option<SharedString>,
    _sub: gpui::Subscription,
}

impl Remembered {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self { sure: false, trouble: None, _sub: cx.observe_global::<Memory>(|_, cx| cx.notify()) }
    }

    fn row(&self, i: usize, say: String, what: String, cx: &mut Context<Self>) -> Div {
        let name = say.clone();
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(9.))
            .border_b_1()
            .border_color(c(LINE))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).truncate().child(say))
                    .child(div().text_size(px(12.5)).text_color(c(INK_3)).truncate().child(what)),
            )
            .child(button(("forget", i), "Forget", Btn::Link).on_click(cx.listener(move |this, _, _, cx| {
                let end = cx.update_global::<Memory, _>(|m, _| m.forget(&name));
                this.trouble = end.err().map(SharedString::from);
                this.sure = false;
                cx.notify();
            })))
    }
}

/// What you could type, in the tab's own face.
fn example(text: &str, then: &str) -> Div {
    div()
        .mt(px(14.))
        .child(div().font_family(FONT_BRAND).text_size(px(17.)).child(text.to_string()))
        .child(div().mt(px(2.)).text_size(px(13.)).line_height(px(18.)).text_color(c(INK_2)).child(then.to_string()))
}

impl Render for Remembered {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = cx.global::<Memory>();
        let apps = m.app_count();
        let mut all: Vec<(String, String)> = m.nicks.iter().map(|n| (n.say.clone(), n.means.clone())).collect();
        all.extend(m.tags.iter().map(|t| {
            let s = |k: &str| t[k].as_str().unwrap_or_default().to_string();
            let what = if s("name").is_empty() { "Known by how it looks".into() } else { format!("The {} “{}”", s("kind"), s("name")) };
            (s("say"), what)
        }));
        let n = all.len();
        let quiet = |t: String| div().text_size(px(13.)).line_height(px(18.)).text_color(c(INK_2)).child(t);

        let list = div()
            .id("names")
            .mt(px(14.))
            .px(px(28.))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(all.into_iter().enumerate().map(|(i, (say, what))| self.row(i, say, what, cx)).collect::<Vec<_>>())
            .when(n < 3, |d| {
                d.child(
                    div()
                        .mt(px(if n == 0 { 4. } else { 18. }))
                        .child(quiet(if n == 0 { "Nothing yet. Type this in the tab:".into() } else { "To add more, type this in the tab:".into() }))
                        .child(example("when I say web, open Helium", "A name of your own for an app or anything else."))
                        .child(example("tag this as render button", "Then click the thing. Good for icons without words.")),
                )
            });

        let known = match apps {
            0 => "Only kept on this PC.".to_string(),
            n => format!("It also knows the {n} apps in your Start menu. All of this stays on this PC."),
        };
        frame("Memory").child(list).child(
            div()
                .px(px(28.))
                .pt(px(14.))
                .pb(px(20.))
                .flex()
                .items_center()
                .gap(px(16.))
                .child(div().flex_1().text_size(px(12.5)).line_height(px(17.)).text_color(c(INK_3)).child(
                    self.trouble.clone().unwrap_or(known.into()),
                ))
                .when(n > 0, |d| {
                    let label = if self.sure { format!("Forget all {n}?") } else { "Forget all".into() };
                    d.child(button("forget-all", label, if self.sure { Btn::Primary } else { Btn::Quiet }).on_click(cx.listener(
                        |this, _, _, cx| {
                            if std::mem::replace(&mut this.sure, true) {
                                let end = cx.update_global::<Memory, _>(|m, _| m.forget_all());
                                this.trouble = end.err().map(SharedString::from);
                                this.sure = false;
                            }
                            cx.notify();
                        },
                    )))
                }),
        )
    }
}
