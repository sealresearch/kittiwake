//! First-run setup: one screen, four rows, one button.
//!
//! Ocellus is the only required piece, so it starts downloading as soon as
//! the window opens. Voice is pre-picked from the PC's specs, AI is optional,
//! and the shortcut has a sensible default. Start (or closing the window)
//! drops the tab in from the top of the screen.

use gpui::{
    AnyElement, Context, Div, FontWeight, IntoElement, Render, SharedString, Window,
    WindowControlArea, div, prelude::*, px, relative,
};

use crate::{
    brain::{self, Link},
    ears,
    fetch::Install,
    hands,
    prefs::{Prefs, SHORTCUTS, Subscription, Voice},
    theme::*,
    widgets::{Btn, HasMenus, MenuItem, brand_tab, button, close_button, dropdown, ico},
};

pub const WIDTH: f32 = 460.;
pub const HEIGHT: f32 = 478.;

pub struct Setup {
    open_menu: Option<SharedString>,
    _subs: [gpui::Subscription; 2],
}

impl HasMenus for Setup {
    fn open_menu(&mut self) -> &mut Option<SharedString> {
        &mut self.open_menu
    }
}

impl Setup {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        if cx.global::<Prefs>().specs.ocellus_ok() {
            hands::install(cx);
        }
        if cx.global::<Prefs>().voice == Voice::Cheep {
            ears::install(cx);
        }
        Self {
            open_menu: std::env::args().skip_while(|a| a != "--menu").nth(1).map(SharedString::from),
            _subs: [cx.observe_global::<Prefs>(|_, cx| cx.notify()), look_on_return(window, cx)],
        }
    }

    fn is_open(&self, id: &str) -> bool {
        self.open_menu.as_deref() == Some(id)
    }
}

/// The frame both setup and settings use: a cobalt tab hanging from the top
/// edge, a close button, and a draggable strip across the top.
pub fn frame(title: &str) -> Div {
    div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .bg(c(PAPER))
        .font_family(FONT)
        .text_color(c(INK))
        .child(
            div()
                .id("drag-strip")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(48.))
                .window_control_area(WindowControlArea::Drag),
        )
        .child(div().absolute().top_0().left(px(28.)).child(brand_tab(44., 30., 19.)))
        .child(div().absolute().top_0().right_0().child(close_button(c(INK_2))))
        .child(
            div()
                .mt(px(62.))
                .px(px(28.))
                .font_family(FONT_BRAND)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(26.))
                .line_height(px(32.))
                .child(title.to_string()),
        )
}

/// Label on the left, value (and an optional quiet line under it) on the right.
pub fn row(label: &str, value: AnyElement, sub: Option<SharedString>) -> Div {
    div()
        .flex()
        .items_start()
        .py(px(8.))
        .child(
            div()
                .w(px(116.))
                .flex_none()
                .pt(px(6.))
                .text_size(px(14.))
                .text_color(c(INK_2))
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().h(px(32.)).flex().items_center().child(value))
                .when_some(sub, |d, s| {
                    d.child(div().text_size(px(12.5)).line_height(px(17.)).text_color(c(INK_3)).child(s))
                }),
        )
}

/// "Ready" with a check, or any other settled state.
pub fn settled(text: impl Into<SharedString>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(14.))
        .child(ico("check", 16., c(COBALT)))
        .child(text.into())
        .into_any_element()
}

/// Next to the AI you chose: whether it can be used, or the button for what's
/// needed first. Under it, a line that explains.
pub fn ai_value<V: HasMenus>(open: bool, cx: &mut Context<V>) -> (AnyElement, Option<SharedString>) {
    let p = cx.global::<Prefs>();
    let (sub, link) = (p.subscription, p.link.clone());
    let menu = dropdown(
        "ai",
        sub.label(),
        Subscription::ALL
            .iter()
            .map(|s| MenuItem::new(s.label()).detail(s.detail()).disabled_because(s.unavailable()))
            .collect(),
        Subscription::ALL.iter().position(|s| *s == sub).unwrap_or(0),
        open,
        300.,
        cx,
        |_, i, _, cx| {
            cx.update_global::<Prefs, _>(|p, _| p.subscription = Subscription::ALL[i]);
            brain::look(cx)
        },
    );
    let quiet = |t: SharedString| div().min_w_0().truncate().text_size(px(13.5)).text_color(c(INK_3)).child(t);
    let state = match &link {
        Link::Checking => quiet("Looking".into()).into_any_element(),
        Link::SigningIn => quiet("Finish in your browser".into()).into_any_element(),
        Link::Ready(_) if sub == Subscription::ApiKey => div().into_any_element(),
        Link::Ready(s) => settled(if s.is_empty() { "Signed in".into() } else { s.clone() }),
        _ => div().into_any_element(),
    };
    let value = div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(px(8.))
        .child(menu)
        .child(state)
        .when_some(brain::button(sub, &link), |d, word| {
            d.child(button("ai-link", word, Btn::Link).on_click(|_, _, cx| brain::connect(cx)))
        })
        .into_any_element();
    let why: Option<SharedString> = match (sub, link) {
        (Subscription::None, _) => None,
        (_, Link::Missing) => Some(sub.needs().into()),
        (_, Link::Failed(why)) => Some(why.into()),
        (Subscription::ApiKey, Link::SignedOut) => Some("Copy your key, then click Paste key.".into()),
        (Subscription::ApiKey, Link::Ready(whose)) => Some(format!("Through {whose}; you pay per use").into()),
        (Subscription::Claude, Link::SignedOut | Link::SigningIn) => Some("You sign in with Anthropic, not with Kittiwake.".into()),
        (Subscription::ChatGpt, Link::SignedOut | Link::SigningIn) => Some("You sign in with OpenAI, not with Kittiwake.".into()),
        (_, Link::Ready(_)) => Some("Plans longer tasks and writes for you.".into()),
        _ => Some(sub.detail().into()),
    };
    (value, why)
}

pub fn voice_value<V: HasMenus>(open: bool, cx: &mut Context<V>) -> (AnyElement, SharedString) {
    let p = cx.global::<Prefs>();
    let rec = p.recommendation();
    let (voice, cheep) = (p.voice, p.cheep.clone());
    let items = Voice::ALL
        .iter()
        .map(|v| {
            MenuItem::new(v.label())
                .detail(v.detail())
                .recommended(*v == rec.voice)
                .disabled_because(v.unavailable(&p.specs))
        })
        .collect();
    let menu = dropdown(
        "voice",
        voice.label(),
        items,
        Voice::ALL.iter().position(|v| *v == voice).unwrap_or(0),
        open,
        320.,
        cx,
        |_, i, _, cx| {
            cx.update_global::<Prefs, _>(|p, _| p.voice = Voice::ALL[i]);
            if Voice::ALL[i] == Voice::Cheep {
                ears::install(cx);
            }
        },
    );
    let quiet = |t: String| div().text_size(px(13.5)).text_color(c(INK_3)).child(t).into_any_element();
    let (state, trouble) = match cheep {
        _ if voice != Voice::Cheep => (None, None),
        Install::Ready => (Some(settled("Ready")), None),
        Install::Downloading(k) => (Some(quiet(format!("Downloading, {:.0}%", k * 100.))), None),
        Install::Checking => (Some(quiet("Checking the download".into())), None),
        other => {
            let again = button("cheep-get", "Download", Btn::Link).on_click(|_, _, cx| ears::install(cx)).into_any_element();
            (Some(again), if let Install::Failed(why) = other { Some(why) } else { None })
        }
    };
    let value = div().flex().items_center().gap(px(8.)).child(menu).children(state).into_any_element();
    let why = if voice == rec.voice { rec.voice_why.into() } else { voice.detail().into() };
    (value, trouble.map(Into::into).unwrap_or(why))
}

pub fn shortcut_value<V: HasMenus>(open: bool, cx: &mut Context<V>) -> (AnyElement, Option<SharedString>) {
    let p = cx.global::<Prefs>();
    let (current, taken) = (p.shortcut, p.shortcut_taken);
    let menu = dropdown(
        "shortcut",
        SHORTCUTS[current],
        SHORTCUTS.iter().map(|s| MenuItem::new(*s)).collect(),
        current,
        open,
        220.,
        cx,
        |_, i, _, cx| cx.update_global::<Prefs, _>(|p, _| p.shortcut = i),
    );
    (menu, taken.then(|| "Taken by another program. Pick another.".into()))
}

/// Coming back from the browser, look whether what was missing is there now.
pub fn look_on_return<V: 'static>(window: &mut Window, cx: &mut Context<V>) -> gpui::Subscription {
    cx.observe_window_activation(window, |_, window, cx| {
        if window.is_window_active() {
            brain::look_again(cx)
        }
    })
}

impl Render for Setup {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = cx.global::<Prefs>();
        let (state, fits) = (p.ocellus.clone(), p.specs.ocellus_ok());
        let ready = state == Install::Ready;
        let finds: SharedString = "Finds things on screen and moves the pointer.".into();
        let quiet = |text: String| div().text_size(px(13.5)).text_color(c(INK_2)).child(text);
        let (ocellus, ocellus_sub) = match state {
            Install::Ready => (settled("Ready"), finds),
            _ if !fits => (quiet("Can't run on this PC".into()).into_any_element(), p.ocellus_runs_on()),
            Install::Failed(why) => (
                button("ocellus-retry", "Try again", Btn::Link)
                    .ml(px(-8.))
                    .on_click(|_, _, cx| hands::install(cx))
                    .into_any_element(),
                why.into(),
            ),
            Install::Checking => (quiet("Checking the download".into()).into_any_element(), finds),
            Install::No | Install::Downloading(_) => {
                let k = if let Install::Downloading(k) = state { k.min(0.99) } else { 0. };
                let bar = div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(150.))
                            .h(px(4.))
                            .rounded_full()
                            .bg(c(LINE))
                            .child(div().h_full().w(relative(k)).rounded_full().bg(c(COBALT))),
                    )
                    .child(quiet(format!("Downloading, {:.0}%", k * 100.)));
                (bar.into_any_element(), finds)
            }
        };

        let (voice, voice_why) = voice_value(self.is_open("voice"), cx);
        let (ai, ai_why) = ai_value(self.is_open("ai"), cx);
        let (shortcut, taken) = shortcut_value(self.is_open("shortcut"), cx);

        frame(&format!("Set up {APP_NAME}"))
            .child(
                div()
                    .mt(px(4.))
                    .px(px(28.))
                    .text_size(px(14.))
                    .text_color(c(INK_2))
                    .child("Tell your PC what to do, by voice or by typing."),
            )
            .child(
                div()
                    .mt(px(18.))
                    .px(px(28.))
                    .flex()
                    .flex_col()
                    .child(row("Ocellus", ocellus, Some(ocellus_sub)))
                    .child(row("Voice", voice, Some(voice_why)))
                    .child(row("AI", ai, Some(ai_why.unwrap_or("Optional. Plans longer tasks and writes for you.".into()))))
                    .child(row("Shortcut", shortcut, Some(taken.unwrap_or("Press it anywhere to call Kittiwake.".into())))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .px(px(28.))
                    .pb(px(24.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.5))
                            .text_color(c(INK_3))
                            .when(!ready && fits, |d| d.child("Start unlocks when Ocellus is ready.")),
                    )
                    .child(if ready {
                        button("start", "Start", Btn::Primary)
                            .px(px(26.))
                            .on_click(|_, window, cx| {
                                crate::drop_in_overlay(cx);
                                window.remove_window();
                            })
                    } else {
                        button("start", "Start", Btn::Disabled).px(px(26.))
                    }),
            )
    }
}
