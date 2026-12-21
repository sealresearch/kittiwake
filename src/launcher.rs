//! Developer controls (`--controls`): a small window for stepping through
//! every screen and overlay state. Commands typed into the tab are real;
//! these are previews. Closing it quits the app.

use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, IntoElement, Render, SharedString, Window, div,
    img, prelude::*, px,
};

use crate::{
    overlay::{Hud, InkKind, NoteStyle, Overlay},
    theme::*,
    widgets::{Btn, button, toggle},
};

pub struct Launcher {
    overlay: Entity<Overlay>,
    _sub: gpui::Subscription,
}

impl Launcher {
    pub fn new(overlay: Entity<Overlay>, cx: &mut Context<Self>) -> Self {
        let sub = cx.observe(&overlay, |_, _, cx| cx.notify());
        Self { overlay, _sub: sub }
    }
}

fn section(title: &str) -> Div {
    div()
        .mt(px(16.))
        .mb(px(8.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(INK_2))
        .child(title.to_string())
}

fn grid(items: Vec<AnyElement>) -> Div {
    div().flex().flex_wrap().gap(px(6.)).children(items)
}

impl Launcher {
    fn act(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        f: impl Fn(&mut Overlay, &mut Context<Overlay>) + 'static,
    ) -> AnyElement {
        let overlay = self.overlay.clone();
        button(id, label, Btn::Outline)
            .on_click(move |_, _, cx| overlay.update(cx, |o, cx| f(o, cx)))
            .into_any_element()
    }
}

impl Render for Launcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let o = self.overlay.read(cx);
        let tip = o.voice_tip;
        let backdrop = o.backdrop();
        let overlay = self.overlay.clone();
        let overlay2 = self.overlay.clone();

        let windows = grid(vec![
            button("open-setup", "Setup", Btn::Outline)
                .on_click(|_, _, cx| crate::open_setup(cx))
                .into_any_element(),
            button("open-settings", "Settings", Btn::Outline)
                .on_click(|_, _, cx| crate::open_settings(cx))
                .into_any_element(),
            button("open-memory", "Memory", Btn::Outline)
                .on_click(|_, _, cx| crate::open_memory(cx))
                .into_any_element(),
            self.act("drop-in", "Drop the tab in", |o, cx| {
                o.set_hud(Hud::Hidden, cx);
                o.drop_in(cx)
            }),
        ]);

        let hud = grid(vec![
            self.act("hud-bar", "Text field", |o, cx| o.set_hud(Hud::Bar { working: false }, cx)),
            self.act("hud-bar-working", "Text field, working", |o, cx| o.set_hud(Hud::Bar { working: true }, cx)),
            self.act("hud-listening", "Listening", |o, cx| o.set_hud(Hud::Listen, cx)),
            self.act("hud-working", "Working", |o, cx| o.set_hud(Hud::Chip { label: "Working".into(), working: true }, cx)),
            self.act("hud-task", "Task label", |o, cx| {
                o.set_hud(Hud::Chip { label: "Renaming 24 photos".into(), working: true }, cx)
            }),
            self.act("hud-mini", "Tucked away", |o, cx| o.set_hud(Hud::Mini, cx)),
            self.act("hud-hidden", "Hidden", |o, cx| o.set_hud(Hud::Hidden, cx)),
        ]);

        let demos = grid(vec![
            self.act("demo-teach", "Teach me", |o, cx| o.play_teach(cx)),
            self.act("demo-doit", "Do it for me", |o, cx| o.play_do_it(cx)),
            self.act("demo-cursor", "Cursor tour", |o, cx| o.play_cursor_tour(cx)),
        ]);

        let parts = grid(vec![
            self.act("note-white", "Note", |o, cx| o.add_note(NoteStyle::White, cx)),
            self.act("note-green", "Green note", |o, cx| o.add_note(NoteStyle::Green, cx)),
            self.act("note-black", "Navy note", |o, cx| o.add_note(NoteStyle::Black, cx)),
            self.act("note-red", "Red on black", |o, cx| o.add_note(NoteStyle::RedOnBlack, cx)),
            self.act("ink-arrow", "Arrow", |o, cx| {
                o.add_ink(InkKind::Arrow { from: (420., 300.), to: (300., 220.), bend: -30. }, INK_COBALT, cx)
            }),
            self.act("ink-underline", "Underline", |o, cx| {
                o.add_ink(InkKind::Underline { from: (320., 380.), to: (520., 380.) }, INK_COBALT, cx)
            }),
            self.act("ink-box", "Box", |o, cx| {
                o.add_ink(InkKind::Box { x: 560., y: 180., w: 200., h: 110. }, INK_COBALT, cx)
            }),
            self.act("ink-loop", "Circle", |o, cx| {
                o.add_ink(InkKind::Loop { cx: 400., cy: 300., rx: 90., ry: 60. }, INK_GREEN, cx)
            }),
            self.act("safety", "Approval", |o, cx| o.show_approval(Overlay::safety_card(), cx)),
        ]);

        let option = |label: &str, el: AnyElement| {
            div()
                .flex()
                .items_center()
                .child(div().flex_1().text_size(px(13.)).text_color(c(INK)).child(label.to_string()))
                .child(el)
        };
        let toggles = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(option(
                "Voice tip under the tab",
                toggle("tip", tip)
                    .on_click(move |_, _, cx| overlay.update(cx, |o, cx| o.set_voice_tip(!o.voice_tip, cx)))
                    .into_any_element(),
            ))
            .child(option(
                "Mock app behind the overlay",
                toggle("backdrop", backdrop)
                    .on_click(move |_, _, cx| {
                        overlay2.update(cx, |o, cx| {
                            let on = !o.backdrop();
                            o.set_backdrop(on, cx)
                        })
                    })
                    .into_any_element(),
            ));

        div()
            .size_full()
            .font_family(FONT)
            .bg(c(MIST))
            .p(px(18.))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(img("brand/app-icon.svg").size(px(40.)))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .font_family(FONT_BRAND)
                                    .text_size(px(18.))
                                    .text_color(c(INK))
                                    .child(format!("{APP_NAME} developer controls")),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(c(INK_3))
                                    .child("Type a command in the tab to use it. These only preview."),
                            ),
                    ),
            )
            .child(section("Windows"))
            .child(windows)
            .child(section("The tab"))
            .child(hud)
            .child(section("Demos"))
            .child(demos)
            .child(section("Overlay pieces"))
            .child(parts)
            .child(section("Options"))
            .child(toggles)
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(self.act("clear", "Clear overlay", |o, cx| o.clear(cx)))
                    .child(button("quit", "Quit", Btn::Outline).on_click(|_, _, cx| cx.quit())),
            )
    }
}
