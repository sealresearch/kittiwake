//! Settings: the same frame and rows as setup, one column, no cards.
//! Rows are grouped by spacing alone: how you talk to it, what thinks and
//! acts, and what it remembers.

use gpui::{AnyElement, Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};

use crate::{
    brain,
    fetch::Install,
    memory::Memory,
    prefs::{Prefs, SPEEDS, Subscription},
    setup::{ai_value, frame, look_on_return, row, settled, shortcut_value, voice_value},
    theme::*,
    widgets::{Btn, HasMenus, MenuItem, button, dropdown, toggle},
};

pub const WIDTH: f32 = 460.;
pub const HEIGHT: f32 = 664.;

pub struct Settings {
    open_menu: Option<SharedString>,
    _subs: [gpui::Subscription; 3],
}

impl HasMenus for Settings {
    fn open_menu(&mut self) -> &mut Option<SharedString> {
        &mut self.open_menu
    }
}

impl Settings {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // dev flag: --menu <id> opens a dropdown
        Self {
            open_menu: std::env::args().skip_while(|a| a != "--menu").nth(1).map(SharedString::from),
            _subs: [
                cx.observe_global::<Prefs>(|_, cx| cx.notify()),
                cx.observe_global::<Memory>(|_, cx| cx.notify()),
                look_on_return(window, cx),
            ],
        }
    }

    fn is_open(&self, id: &str) -> bool {
        self.open_menu.as_deref() == Some(id)
    }
}

fn group() -> gpui::Div {
    div().flex().flex_col().mt(px(14.))
}

impl Render for Settings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Prefs>();
        let (sub, share, speed) = (p.subscription, p.share_screenshots, p.speed);
        let runs_on = p.ocellus_runs_on();
        let pc = p.pc_summary();

        let (shortcut, taken) = shortcut_value(self.is_open("shortcut"), cx);
        let (voice, voice_why) = voice_value(self.is_open("voice"), cx);
        let (ai, ai_why) = ai_value(self.is_open("ai"), cx);

        let screenshots: AnyElement = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(toggle("share", share).on_click(|_, _, cx| {
                cx.update_global::<Prefs, _>(|p, _| p.share_screenshots = !p.share_screenshots)
            }))
            .child(
                div()
                    .text_size(px(13.5))
                    .text_color(c(INK_2))
                    .child(match sub {
                        _ if !share => "Kept to yourself".to_string(),
                        Subscription::Local => "Stay on this PC".into(),
                        Subscription::ApiKey => "Sent to the AI".into(),
                        _ => format!("Sent to {}", sub.label()),
                    }),
            )
            .into_any_element();

        let ocellus = match &cx.global::<Prefs>().ocellus {
            Install::Ready => settled("Ready"),
            _ => button("open-setup", "Set up", Btn::Link)
                .ml(px(-8.))
                .on_click(|_, _, cx| crate::open_setup(cx))
                .into_any_element(),
        };

        let speed_menu = dropdown(
            "speed",
            SPEEDS[speed].0,
            SPEEDS.iter().map(|(name, what)| MenuItem::new(*name).detail(*what)).collect(),
            speed,
            self.is_open("speed"),
            280.,
            cx,
            |_, i, _, cx| cx.update_global::<Prefs, _>(|p, _| p.speed = i),
        );

        let memory = button("memory", "Show", Btn::Link)
            .ml(px(-8.))
            .on_click(|_, _, cx| crate::open_memory(cx))
            .into_any_element();
        let instructions = button("instructions", "Edit", Btn::Link)
            .ml(px(-8.))
            .on_click(|_, _, _| brain::edit_instructions())
            .into_any_element();
        let m = cx.global::<Memory>();
        let knows: SharedString = match (m.nicks.len() + m.tags.len(), m.app_count()) {
            (0, 0) => "Names and tags you give things".into(),
            (0, apps) => format!("Knows {apps} apps on this PC").into(),
            (1, apps) => format!("1 name or tag, and {apps} apps on this PC").into(),
            (n, apps) => format!("{n} names and tags, and {apps} apps on this PC").into(),
        };

        frame("Settings")
            .child(
                div()
                    .mt(px(8.))
                    .px(px(28.))
                    .flex()
                    .flex_col()
                    .child(
                        group()
                            .child(row("Shortcut", shortcut, taken))
                            .child(row("Voice", voice, Some(voice_why))),
                    )
                    .child(
                        group()
                            .child(row("AI", ai, ai_why))
                            .when(sub != Subscription::None, |d| d.child(row("Screenshots", screenshots, None)))
                            .child(row("Ocellus", ocellus, Some(runs_on)))
                            .when(sub != Subscription::None, |d| {
                                d.child(row("Speed", speed_menu, Some(SPEEDS[speed].1.into())))
                            }),
                    )
                    .child(
                        group()
                            .when(sub != Subscription::None, |d| d.child(row("Instructions", instructions, None)))
                            .child(row("Memory", memory, Some(knows))),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .px(px(28.))
                    .pb(px(16.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(div().text_size(px(12.5)).text_color(c(INK_3)).child(pc))
                    .child(button("quit", "Quit Kittiwake", Btn::Link).mr(px(-8.)).on_click(|_, _, cx| cx.quit())),
            )
    }
}
