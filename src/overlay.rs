//! The full-screen, click-through overlay: the cobalt tab that hangs from
//! the top edge of the screen, the agent cursor, notes, ink annotations and
//! the approval panel.
//!
//! The window is a transparent, top-most pop-up made layered +
//! `WS_EX_TRANSPARENT`, so the desktop stays usable. A 60 Hz poll of the
//! cursor switches click-through off while the pointer is over something
//! interactive (bar, card, notes), using bounds captured during prepaint.
//!
//! The tab is a single shape in every state. `Hud` says what it should be;
//! `tick` moves its width, height and contents there on springs.
//!
//! What you say or type there is carried out in `overlay/task.rs`. Meanwhile
//! the tab says what it's doing, and the cobalt cursor follows the real pointer.

mod task;

use std::{
    cell::RefCell,
    f32::consts::PI,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

use gpui::{
    App, BorrowAppContext, Bounds, Context, CursorStyle, Div, Entity, FocusHandle, Focusable, FontWeight, HighlightStyle, Hsla,
    InteractiveElement, IntoElement, LineCap, LineJoin, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PathBuilder, PathStyle, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, StrokeOptions, Styled, StyledText, Subscription, TextRun, Window,
    actions, canvas, div, font, img, point, prelude::*, px, relative, white,
};

use serde_json::Value;

use task::{Early, Guess, Pick, Pointer, Stage, Task};

use crate::{
    brain::{self, Answer, Brain, Turn},
    diary,
    ears::{self, Ears, Heard},
    fetch::Install,
    hands::{self, Done, Hands, Said, Shot},
    memory::{self, Lesson, Memory},
    mic::Source,
    mock_app,
    motion::{CLOSE, Feel, LEAVE, OPEN, SMALL, Spring},
    prefs::{self, Prefs, SHORTCUTS, Voice},
    text_input::{InputEvent, TextInput},
    theme::*,
    widgets::{Btn, button, glyph, ico, with_flares},
    win32::{self, Hotkey, Hwnd},
};

actions!(kittiwake_overlay, [ToggleVoice]);

// ------------------------------------------------------------------ model

#[derive(Clone, PartialEq, Debug)]
pub enum Hud {
    /// The tab with a text field: "What should I do?", mic, and stop while working.
    Bar { working: bool },
    /// The tab as a status line: "Working" or a task label.
    Chip { label: SharedString, working: bool },
    /// Listening: what you said so far, and how loud it is.
    Listen,
    /// Tucked away: a small nub with the mark (after clicking the mark).
    Mini,
    Hidden,
}

/// What's written on the tab between the mark and the stop button. A change
/// of content cross-fades; a change of shape alone doesn't.
#[derive(Clone, PartialEq, Debug)]
enum Content {
    Field,
    Label(SharedString),
    /// The words change in place while you talk.
    Words,
}

impl Content {
    fn of(hud: &Hud) -> Option<Self> {
        match hud {
            Hud::Bar { .. } => Some(Content::Field),
            Hud::Chip { label, .. } => Some(Content::Label(label.clone())),
            Hud::Listen => Some(Content::Words),
            Hud::Mini | Hud::Hidden => None,
        }
    }
}

/// One piece of content on its way in or out.
struct Layer {
    content: Content,
    /// 0 to 1 as it fades in.
    shown: f32,
    /// Seconds to hold back, so the tab opens before its contents arrive.
    wait: f32,
    leaving: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Snap {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NoteStyle {
    White,
    Green,
    Black,
    RedOnBlack,
}

impl NoteStyle {
    /// Background, text, and the pen dot that leads the text as it's written.
    fn colors(self) -> (Hsla, Hsla, Hsla) {
        match self {
            NoteStyle::White => (c(PAPER), c(INK), c(COBALT)),
            NoteStyle::Green => (c(NOTE_GREEN), c(INK), c(INK)),
            NoteStyle::Black => (c(INK), c(PAPER), c(0x8FA8FF)),
            NoteStyle::RedOnBlack => (c(0x000000), c(NOTE_RED), c(NOTE_RED)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegionId {
    Hud,
    Mark,
    Tip,
    Approval,
    Note(usize),
    Backdrop,
}

type Regions = Rc<RefCell<Vec<(RegionId, Bounds<Pixels>)>>>;

#[derive(Clone)]
struct Note {
    id: usize,
    key: u32,
    x: f32,
    y: f32,
    text: String,
    style: NoteStyle,
    /// The style it's changing from, and when that started.
    restyled: Option<(NoteStyle, Instant)>,
    born: Instant,
    /// When it leaves by itself.
    until: Option<Instant>,
    gone: Option<Instant>,
    cps: f32,
    max_w: f32,
}

impl Note {
    fn shown_len(&self, now: Instant) -> usize {
        let t = now.saturating_duration_since(self.born).as_secs_f32();
        let n = (t * self.cps) as usize;
        let mut len = n.min(self.text.chars().count());
        // byte index of `len` chars
        len = self.text.char_indices().nth(len).map(|(i, _)| i).unwrap_or(self.text.len());
        len
    }
    /// It's all there, and has been for a moment.
    fn read_at(&self, now: Instant) -> bool {
        self.pen_gone(now - Duration::from_millis(700)) >= 1.
    }
    /// How far the pen has faded since the last word was written.
    fn pen_gone(&self, now: Instant) -> f32 {
        let wrote = self.text.chars().count() as f32 / self.cps;
        clamp01((now.saturating_duration_since(self.born).as_secs_f32() - wrote) / PEN_FADE)
    }
    fn font(&self) -> f32 {
        if self.style == NoteStyle::RedOnBlack { 34. } else { 18. }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum InkKind {
    Arrow { from: (f32, f32), to: (f32, f32), bend: f32 },
    Underline { from: (f32, f32), to: (f32, f32) },
    Box { x: f32, y: f32, w: f32, h: f32 },
    Loop { cx: f32, cy: f32, rx: f32, ry: f32 },
}

#[derive(Clone)]
struct Ink {
    kind: InkKind,
    color: Hsla,
    width: f32,
    born: Instant,
    dur: f32,
    dashed: bool,
    seed: f32,
    /// The colour it's changing from, and when that started.
    recolored: Option<(Hsla, Instant)>,
    /// When it leaves by itself.
    until: Option<Instant>,
    gone: Option<Instant>,
    /// Where the mouse was in it when the last bit was drawn.
    mouse: Option<(f32, f32)>,
}

impl Ink {
    fn around(&self, (x, y): (f32, f32)) -> bool {
        const NEAR: f32 = 6.;
        let (x0, y0, x1, y1) = match self.kind {
            InkKind::Arrow { from, to, .. } | InkKind::Underline { from, to } => {
                (from.0.min(to.0), from.1.min(to.1), from.0.max(to.0), from.1.max(to.1))
            }
            InkKind::Box { x, y, w, h } => (x, y, x + w, y + h),
            InkKind::Loop { cx, cy, rx, ry } => {
                let (rx, ry) = (rx + NEAR, ry + NEAR);
                return ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.;
            }
        };
        x >= x0 - NEAR && x <= x1 + NEAR && y >= y0 - NEAR && y <= y1 + NEAR
    }
    /// Whether the mouse goes over it. A mouse that was there already has to
    /// move first, or you'd never see what was pointed out.
    fn touched(&mut self, at: (f32, f32), now: Instant) -> bool {
        let there = self.around(at);
        if now < self.born + Duration::from_secs_f32(self.dur) {
            self.mouse = there.then_some(at);
            return false;
        }
        if !there {
            self.mouse = None;
        }
        there && self.mouse.is_none_or(|m| (m.0 - at.0).hypot(m.1 - at.1) > 12.)
    }
}

struct Stroke {
    pts: Vec<Point<Pixels>>,
    color: Hsla,
    width: f32,
    dashed: bool,
}

#[derive(Clone, Copy)]
struct CursorMove {
    from: (f32, f32),
    to: (f32, f32),
    start: Instant,
    dur: f32,
}

struct Drop {
    from: (f32, f32), // absolute (window) coordinates
    to: (f32, f32),   // stage-relative
    born: Instant,
}

#[derive(Clone)]
pub struct Approval {
    pub title: SharedString,
    pub body: SharedString,
    pub approve: SharedString,
    pub on_approve_note: Option<String>,
}

struct Drag {
    start_mouse: f32,
    /// Where on the tab it was grabbed, measured from its centre.
    grab: f32,
    last: (f32, Instant),
    /// Smoothed pointer speed, so a flick carries into the snap.
    speed: f32,
    moved: bool,
}

enum Cmd {
    Hud(Hud),
    Say(String),
    Hear(PathBuf),
    HideCursor,
    Type(String, f32),
    ClearInput,
    Note { key: u32, x: f32, y: f32, style: NoteStyle, text: String, max_w: f32 },
    Restyle(u32, NoteStyle),
    Ink(InkKind, u32, f32, bool),
    RecolorInks(u32),
    CursorTo((f32, f32), f32),
    Click,
    Drop((f32, f32)),
    Tool(Option<usize>),
    Approval(Approval),
    Backdrop(bool),
}

// ------------------------------------------------------------------ view

pub struct Overlay {
    hwnd: Option<Hwnd>,
    scale: f32,
    /// Logical pixels of the window that sit above the top of the screen.
    overhang: f32,
    focus: FocusHandle,
    pub input: Entity<TextInput>,
    hud: Hud,
    // the tab's live shape; see `tick`
    tab_w: Spring,
    tab_h: Spring,
    /// 0 = open, mark at the left; 1 = tucked, mark in the middle.
    tucked: Spring,
    stop_in: Spring,
    mark_hover: Spring,
    layers: Vec<Layer>,
    last_tick: Instant,
    ticking: bool,
    snap: Snap,
    /// How far the tab's centre is from where it rests, after a drag.
    slide: Spring,
    /// The tab's centre as last drawn.
    tab_x: f32,
    drag: Option<Drag>,
    pub voice_tip: bool,
    tip_in: Spring,
    notes: Vec<Note>,
    inks: Vec<Ink>,
    cursor_pos: Option<(f32, f32)>,
    cursor_move: Option<CursorMove>,
    cursor_shown_at: Instant,
    /// The cursor fading out where it was last seen.
    cursor_gone: Option<((f32, f32), Instant)>,
    press_at: Option<Instant>,
    ripples: Vec<((f32, f32), Instant)>,
    drops: Vec<Drop>,
    approval: Option<Approval>,
    /// An answered approval on its way out.
    approval_gone: Option<Approval>,
    approval_in: Spring,
    backdrop: bool,
    backdrop_at: Instant,
    tool: Option<usize>,
    schedule: Vec<(Instant, Cmd)>,
    typing: Option<(String, Instant, f32)>,
    regions: Regions,
    hovered: Option<RegionId>,
    click_through: bool,
    stage: (f32, f32),
    t0: Instant,
    next_id: usize,
    hands: Hands,
    ears: Ears,
    brain: Brain,
    hotkey: Hotkey,
    /// What you said so far, and how loud you are, 0 to 1.
    words: SharedString,
    level: f32,
    task: Option<Task>,
    /// What you may be about to ask, and how often that was guessed.
    guess: Option<Guess>,
    guesses: usize,
    /// What's being done before you've finished the sentence.
    early: Early,
    /// What happened while you talked, for the log.
    heard: Vec<(Instant, String)>,
    /// How the last task ended, if the AI doesn't know that yet.
    untold: Option<String>,
    pick: Option<Pick>,
    pointer: Pointer,
    /// The app that was in front before you clicked the tab.
    front: Option<Hwnd>,
    /// Put the cursor in the text field.
    wants_keys: bool,
    /// Left out of screenshots, so Ocellus sees what's underneath.
    unseen: bool,
    /// You keep the tab tucked away, so it goes back there after a command.
    mini: bool,
    /// Something was said or typed since, so it may go back once that's over.
    used: bool,
    /// Never leave it out, for recording the screen (`--filmable`).
    pub filmable: bool,
    _subs: Vec<Subscription>,
}

const STAGE_W: f32 = mock_app::W;
const STAGE_H: f32 = mock_app::H;

/// Height of the tab hanging from the top edge.
const TAB_H: f32 = 48.;
/// Width of the tab in its text-field state.
const BAR_W: f32 = 400.;
/// The tab tucked away.
const NUB_W: f32 = 60.;
const NUB_H: f32 = 28.;
/// Radius of the curves where the tab meets the top of the screen.
const FLARE: f32 = 24.;
const NUB_FLARE: f32 = 12.;
/// Inset from the screen edge when snapped left or right (clear of the curve).
const SIDE: f32 = FLARE + 12.;
/// Centre of the mark, from the tab's left edge.
const MARK_X: f32 = 25.;
/// Where the field or label starts.
const TEXT_X: f32 = 52.;
const LABEL_MAX: f32 = 300.;
/// What you say may be longer; then you see the end of it.
const WORDS_MAX: f32 = 460.;
const STOP: f32 = 32.;
/// Gap between the stop button or mic and the tab's right edge.
const END: f32 = 8.;
const LEVELS_W: f32 = 15.;
const APPROVAL_W: f32 = 380.;
/// The label after a command, with no stop button.
const DONE: &str = "Done";
/// The note that says why a command stopped; there's one at a time.
const TASK_NOTE: u32 = 99;
/// Seconds in which the pen leaves a note that's finished.
const PEN_FADE: f32 = 0.35;
/// How long notes, ink and the cursor take to leave.
const FADE: f32 = 0.16;

struct Shape {
    w: f32,
    h: f32,
    tucked: f32,
    stop: f32,
}

/// 1 down to 0 over `FADE` once something has been told to go.
fn fade_out(gone: Option<Instant>, now: Instant) -> f32 {
    gone.map(|t| 1. - clamp01(now.saturating_duration_since(t).as_secs_f32() / FADE)).unwrap_or(1.)
}

impl Overlay {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let hwnd = win32::hwnd(window);
        if let Some(h) = hwnd {
            win32::make_overlay(h);
        }
        let input = cx.new(|cx| {
            let mut t = TextInput::new(cx, "What should I do?");
            t.font_size = px(17.);
            t.text_color = white();
            t.placeholder_color = ca(PAPER, 0.72);
            t.caret_color = white();
            t
        });
        let sub = cx.subscribe(&input, |this, _, ev: &InputEvent, cx| match ev {
            InputEvent::Submitted(text) => this.submit(text.trim().to_string(), None, cx),
            InputEvent::Edited => this.get_ready(cx),
            InputEvent::Escaped => {
                this.hud = Hud::Mini;
                this.mini = true;
                cx.notify();
            }
        });
        let hotkey = Hotkey::new(cx.global::<Prefs>().shortcut);
        let prefs_sub = cx.observe_global::<Prefs>(|this, cx| {
            this.hotkey.set(cx.global::<Prefs>().shortcut);
            cx.notify()
        });
        let mut hands = Hands::default();
        hands.know(cx.global::<Memory>().tags.clone());
        let memory_sub = cx.observe_global::<Memory>(|this, cx| this.hands.know(cx.global::<Memory>().tags.clone()));
        let now = Instant::now();
        let this = Self {
            hwnd,
            scale: window.scale_factor(),
            overhang: 0.,
            focus: cx.focus_handle(),
            input,
            // out of sight until setup is done; see `drop_in`
            hud: Hud::Hidden,
            tab_w: Spring::new(NUB_W, 0.2),
            tab_h: Spring::new(0., 0.2),
            tucked: Spring::new(1., 0.003),
            stop_in: Spring::new(0., 0.003),
            mark_hover: Spring::new(0., 0.003),
            layers: Vec::new(),
            last_tick: now,
            ticking: false,
            snap: Snap::Center,
            slide: Spring::new(0., 0.2),
            tab_x: 0.,
            drag: None,
            voice_tip: true,
            tip_in: Spring::new(0., 0.003),
            notes: Vec::new(),
            inks: Vec::new(),
            cursor_pos: None,
            cursor_move: None,
            cursor_shown_at: now,
            cursor_gone: None,
            press_at: None,
            ripples: Vec::new(),
            drops: Vec::new(),
            approval: None,
            approval_gone: None,
            approval_in: Spring::new(0., 0.003),
            backdrop: false,
            // long ago, so it doesn't fade out at launch
            backdrop_at: now.checked_sub(Duration::from_secs(1)).unwrap_or(now),
            tool: None,
            schedule: Vec::new(),
            typing: None,
            regions: Rc::new(RefCell::new(Vec::new())),
            hovered: None,
            click_through: true,
            stage: (0., 0.),
            t0: now,
            next_id: 1,
            hands,
            ears: Ears::default(),
            brain: Brain::default(),
            hotkey,
            words: SharedString::default(),
            level: 0.,
            task: None,
            guess: None,
            guesses: 0,
            early: Early::default(),
            heard: Vec::new(),
            untold: None,
            pick: None,
            pointer: Pointer::default(),
            front: None,
            wants_keys: false,
            unseen: false,
            mini: false,
            used: false,
            filmable: false,
            _subs: vec![sub, prefs_sub, memory_sub],
        };
        Self::start_poll(cx);
        this
    }

    fn start_poll(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(16)).await;
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn poll(&mut self, cx: &mut Context<Self>) {
        let Some(h) = self.hwnd else { return };
        if let Some(o) = win32::client_overhang_top(h) {
            let o = o as f32 / self.scale;
            if o != self.overhang {
                self.overhang = o;
                cx.notify();
            }
        }
        if self.hotkey.pressed() {
            self.call(cx);
        }
        let taken = self.hotkey.taken();
        if taken != cx.global::<Prefs>().shortcut_taken {
            cx.update_global::<Prefs, _>(|p, _| p.shortcut_taken = taken);
        }
        self.follow_ears(cx);
        self.follow_task(h, cx);
        self.follow_pick(h, cx);
        self.expire(cx);
        self.tuck_again(cx);
        let Some((x, y)) = win32::cursor_in_client(h) else { return };
        self.follow_pointer((x, y), cx);
        self.wipe((x, y), cx);
        let p = point(px(x / self.scale), px(y / self.scale));
        // a click of Ocellus is never for us
        let busy = self.task.as_ref().is_some_and(|t| t.stage == Stage::Act) && !self.pointer.by_hand;
        let hit = self
            .regions
            .borrow()
            .iter()
            .rev()
            .find(|(_, b)| !busy && b.contains(&p))
            .map(|(id, _)| *id);
        if hit != self.hovered {
            self.hovered = hit;
            cx.notify();
        }
        let picking = self.pick.as_ref().is_some_and(|p| p.up.is_none());
        let through = hit.is_none() && self.drag.is_none() && !picking;
        if through != self.click_through {
            self.click_through = through;
            win32::set_click_through(h, through);
        }
    }

    // ------------------------------------------------------------ public API

    pub fn set_hud(&mut self, hud: Hud, cx: &mut Context<Self>) {
        self.mini = hud == Hud::Mini;
        self.hud = hud;
        cx.notify();
    }

    /// The first appearance: a nub drops out of the top edge, opens into the
    /// tab, and the voice tip follows. Does nothing if it's already showing.
    pub fn drop_in(&mut self, cx: &mut Context<Self>) {
        if self.hud != Hud::Hidden {
            return;
        }
        self.tab_w.set(NUB_W);
        self.tab_h.set(0.);
        self.tucked.set(1.);
        self.stop_in.set(0.);
        self.tip_in.set(0.);
        self.layers.clear();
        self.hud = Hud::Bar { working: false };
        self.voice_tip = true;
        cx.notify();
    }

    pub fn set_voice_tip(&mut self, on: bool, cx: &mut Context<Self>) {
        self.voice_tip = on;
        cx.notify();
    }

    pub fn set_backdrop(&mut self, on: bool, cx: &mut Context<Self>) {
        self.backdrop = on;
        self.backdrop_at = Instant::now();
        cx.notify();
    }

    pub fn backdrop(&self) -> bool {
        self.backdrop
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.schedule.clear();
        self.typing = None;
        let now = Instant::now();
        for n in &mut self.notes {
            n.gone.get_or_insert(now);
        }
        for i in &mut self.inks {
            i.gone.get_or_insert(now);
        }
        self.hide_cursor(now);
        self.ripples.clear();
        self.drops.clear();
        self.close_approval();
        self.tool = None;
        self.input.update(cx, |i, cx| {
            i.force_caret = false;
            i.set_text("", cx)
        });
        cx.notify();
    }

    fn hide_cursor(&mut self, now: Instant) {
        if let Some(p) = self.cursor_now(now).filter(|_| now >= self.cursor_shown_at) {
            self.cursor_gone = Some((p, now));
        }
        self.cursor_move = None;
        self.cursor_pos = None;
    }

    /// Take the approval down; it fades out while the caller acts on it.
    fn close_approval(&mut self) -> Option<Approval> {
        let a = self.approval.take();
        if a.is_some() {
            self.approval_gone = a.clone();
        }
        a
    }

    /// Listen to a recording instead of the microphone, after `secs` (`--hear`).
    pub fn hear(&mut self, file: PathBuf, secs: f32, cx: &mut Context<Self>) {
        self.t0 = Instant::now();
        self.at(secs, Cmd::Hear(file));
        cx.notify();
    }

    pub fn add_note(&mut self, style: NoteStyle, cx: &mut Context<Self>) {
        let (text, x, y, w) = match style {
            NoteStyle::White => ("Tap Export, then choose PNG. I'll wait here while you pick a folder.", 120., 120., 460.),
            NoteStyle::Green => ("1. Quick Selection (W) is highlighted in the left toolbar. I'll use it to select the sharp blossoms.", 96., 108., 520.),
            NoteStyle::Black => ("Merged 3 layers and exported Blossoms-web.png to your Desktop.", 520., 420., 420.),
            NoteStyle::RedOnBlack => ("Don't close this yet", 300., 260., 600.),
        };
        self.push_note(0, x, y, style, text.into(), w);
        cx.notify();
    }

    pub fn add_ink(&mut self, kind: InkKind, color: u32, cx: &mut Context<Self>) {
        self.push_ink(kind, color, 0.6, false);
        cx.notify();
    }

    pub fn show_approval(&mut self, approval: Approval, cx: &mut Context<Self>) {
        self.approval = Some(approval);
        self.voice_tip = false;
        cx.notify();
    }

    pub fn safety_card() -> Approval {
        Approval {
            title: "Didn't publish the event".into(),
            body: "It isn't clear you meant to publish it with these details. Publish it anyway?".into(),
            approve: "Publish".into(),
            on_approve_note: Some("Published the event.".into()),
        }
    }

    // ------------------------------------------------------------ demos

    fn at(&mut self, secs: f32, cmd: Cmd) {
        self.schedule.push((self.t0 + Duration::from_secs_f32(secs), cmd));
    }

    /// The "tutor" flow from OpenAI's Photoshop demo, re-staged on a mock editor.
    pub fn play_teach(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.t0 = Instant::now();
        self.voice_tip = false;
        let tool = mock_app::tool_center(3);
        let (ix, iy, _, _) = mock_app::image_rect();
        let cluster = (ix + 168., iy + 150.);
        self.at(0.0, Cmd::Backdrop(true));
        self.at(0.0, Cmd::Hud(Hud::Bar { working: false }));
        self.at(0.6, Cmd::Type("How do I select just the sharp blossoms?".into(), 24.));
        self.at(2.7, Cmd::ClearInput);
        self.at(2.7, Cmd::Hud(Hud::Bar { working: true }));
        self.at(2.7, Cmd::Drop((tool.0 + 60., tool.1 - 40.)));
        self.at(3.55, Cmd::CursorTo(tool, 0.6));
        self.at(4.2, Cmd::Click);
        self.at(4.25, Cmd::Tool(Some(3)));
        self.at(4.4, Cmd::Note {
            key: 1,
            x: 112.,
            y: 104.,
            style: NoteStyle::White,
            text: "1. Quick Selection (W) is highlighted in the left toolbar. I'll use it to select the sharp blossoms.".into(),
            max_w: 540.,
        });
        self.at(4.5, Cmd::Ink(InkKind::Arrow { from: (150., 178.), to: (46., 214.), bend: 22. }, INK_COBALT, 0.55, false));
        self.at(7.8, Cmd::Type("change the background of the text to green".into(), 28.));
        self.at(9.6, Cmd::ClearInput);
        self.at(9.9, Cmd::Restyle(1, NoteStyle::Green));
        self.at(9.9, Cmd::RecolorInks(INK_GREEN));
        self.at(10.6, Cmd::CursorTo(cluster, 0.6));
        let pts = 10;
        for k in 0..=pts {
            let a = -PI / 2. + k as f32 / pts as f32 * 2. * PI;
            let p = (cluster.0 + 92. * a.cos(), cluster.1 + 58. * a.sin());
            self.at(11.2 + k as f32 * 0.14, Cmd::CursorTo(p, 0.14));
        }
        self.at(11.2, Cmd::Ink(InkKind::Loop { cx: cluster.0, cy: cluster.1, rx: 92., ry: 58. }, INK_COBALT, 1.45, true));
        self.at(12.0, Cmd::Note {
            key: 2,
            x: ix + 300.,
            y: iy + 296.,
            style: NoteStyle::Green,
            text: "2. Brush over the blossoms in focus. Hold Alt to subtract any sky you pick up.".into(),
            max_w: 420.,
        });
        self.at(14.6, Cmd::Hud(Hud::Bar { working: false }));
        cx.notify();
    }

    /// Hands-free "do it for me": voice chip, cursor flight, ink, then a
    /// pause-before-sending approval card.
    pub fn play_do_it(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.t0 = Instant::now();
        self.voice_tip = false;
        let file = mock_app::menu_center(0);
        let layer = mock_app::layer_row_center(0);
        self.at(0.0, Cmd::Backdrop(true));
        self.at(0.0, Cmd::Hud(Hud::Listen));
        self.at(1.8, Cmd::Hud(Hud::Chip { label: "Working".into(), working: true }));
        self.at(2.4, Cmd::Hud(Hud::Chip { label: "Exporting for web".into(), working: true }));
        self.at(2.4, Cmd::Drop((file.0 + 40., file.1 + 30.)));
        self.at(3.25, Cmd::CursorTo(file, 0.45));
        self.at(3.75, Cmd::Click);
        self.at(3.85, Cmd::Ink(InkKind::Underline { from: (file.0 - 16., file.1 + 11.), to: (file.0 + 17., file.1 + 11.) }, INK_COBALT, 0.35, false));
        self.at(4.5, Cmd::CursorTo(layer, 0.75));
        self.at(5.3, Cmd::Click);
        self.at(5.5, Cmd::Ink(
            InkKind::Box {
                x: mock_app::W - mock_app::PANEL_W + 6.,
                y: mock_app::TITLE_H + mock_app::MENU_H + 46.,
                w: mock_app::PANEL_W - 12.,
                h: 124.,
            },
            INK_COBALT,
            0.8,
            false,
        ));
        self.at(6.0, Cmd::Note {
            key: 3,
            x: 470.,
            y: 430.,
            style: NoteStyle::Black,
            text: "Merged 3 layers and exported Blossoms-web.png to your Desktop.".into(),
            max_w: 400.,
        });
        self.at(8.6, Cmd::Hud(Hud::Chip { label: "Waiting for you".into(), working: false }));
        self.at(8.6, Cmd::Approval(Approval {
            title: "Send Blossoms-web.png to Maya?".into(),
            body: "Kittiwake stops before anything leaves your PC. Check the message, then send it.".into(),
            approve: "Send".into(),
            on_approve_note: Some("Sent to Maya.".into()),
        }));
        cx.notify();
    }

    /// The agent cursor flying between targets, with click ripples.
    pub fn play_cursor_tour(&mut self, cx: &mut Context<Self>) {
        self.schedule.clear();
        self.t0 = Instant::now();
        let pts = [
            mock_app::tool_center(1),
            mock_app::menu_center(4),
            mock_app::layer_row_center(2),
            (500., 340.),
            mock_app::tool_center(4),
        ];
        self.at(0.0, Cmd::Drop((pts[0].0 + 80., pts[0].1)));
        let mut t = 0.85;
        for p in pts {
            self.at(t, Cmd::CursorTo(p, 0.55));
            self.at(t + 0.6, Cmd::Click);
            t += 1.0;
        }
        cx.notify();
    }

    /// The tab on its own, through every shape it takes.
    pub fn play_tab(&mut self, cx: &mut Context<Self>) {
        self.clear(cx);
        self.t0 = Instant::now();
        self.voice_tip = false;
        let label = |s: &'static str, working| Hud::Chip { label: s.into(), working };
        self.at(1.0, Cmd::Hud(Hud::Mini));
        self.at(2.0, Cmd::Hud(Hud::Bar { working: false }));
        self.at(3.0, Cmd::Hud(Hud::Bar { working: true }));
        self.at(4.0, Cmd::Hud(Hud::Listen));
        self.at(5.0, Cmd::Hud(label("Working", true)));
        self.at(6.0, Cmd::Hud(label("Exporting for web", true)));
        self.at(7.0, Cmd::Hud(Hud::Mini));
        // a change of mind halfway through
        self.at(8.0, Cmd::Hud(Hud::Bar { working: false }));
        self.at(8.15, Cmd::Hud(Hud::Mini));
        self.at(9.0, Cmd::Hud(Hud::Bar { working: false }));
        self.at(10.0, Cmd::Hud(Hud::Hidden));
        self.at(11.0, Cmd::Hud(Hud::Bar { working: false }));
        cx.notify();
    }

    // ------------------------------------------------------------ internals

    fn push_note(&mut self, key: u32, x: f32, y: f32, style: NoteStyle, text: String, max_w: f32) {
        let id = self.next_id;
        self.next_id += 1;
        self.notes.push(Note {
            id,
            key,
            x,
            y,
            text,
            style,
            restyled: None,
            born: Instant::now(),
            until: None,
            gone: None,
            cps: 48.,
            max_w,
        });
    }

    fn push_ink(&mut self, kind: InkKind, color: u32, dur: f32, dashed: bool) {
        let seed = self.next_id as f32 * 1.7;
        self.next_id += 1;
        self.inks.push(Ink {
            kind,
            color: c(color),
            width: if dashed { 3. } else { 4.5 },
            born: Instant::now(),
            dur,
            dashed,
            seed,
            recolored: None,
            until: None,
            gone: None,
            mouse: None,
        });
    }

    fn cursor_now(&self, now: Instant) -> Option<(f32, f32)> {
        match self.cursor_move {
            Some(m) => {
                let t = now.saturating_duration_since(m.start).as_secs_f32() / m.dur.max(0.01);
                let u = ease_in_out(t);
                // a gentle arc, like a hand moving a mouse
                let (dx, dy) = (m.to.0 - m.from.0, m.to.1 - m.from.1);
                let len = (dx * dx + dy * dy).sqrt().max(1.);
                let (nx, ny) = (-dy / len, dx / len);
                let arc = (u * PI).sin() * (len * 0.08).min(40.);
                Some((m.from.0 + dx * u + nx * arc, m.from.1 + dy * u + ny * arc))
            }
            None => self.cursor_pos,
        }
    }

    fn run_due(&mut self, now: Instant, cx: &mut Context<Self>) {
        if self.schedule.is_empty() {
            return;
        }
        let mut due = Vec::new();
        let mut i = 0;
        while i < self.schedule.len() {
            if self.schedule[i].0 <= now {
                due.push(self.schedule.remove(i));
            } else {
                i += 1;
            }
        }
        due.sort_by_key(|(t, _)| *t);
        for (_, cmd) in due {
            self.apply(cmd, now, cx);
        }
    }

    fn apply(&mut self, cmd: Cmd, now: Instant, cx: &mut Context<Self>) {
        match cmd {
            Cmd::Hud(h) => self.hud = h,
            Cmd::Say(text) => self.submit(text, None, cx),
            Cmd::Hear(file) => self.listen(Source::File(file), cx),
            Cmd::HideCursor => self.hide_cursor(now),
            Cmd::Type(s, cps) => {
                self.typing = Some((s, now, cps));
                self.input.update(cx, |i, cx| {
                    i.force_caret = true;
                    i.set_text("", cx)
                });
            }
            Cmd::ClearInput => {
                self.typing = None;
                self.input.update(cx, |i, cx| {
                    i.force_caret = false;
                    i.set_text("", cx)
                });
            }
            Cmd::Note { key, x, y, style, text, max_w } => self.push_note(key, x, y, style, text, max_w),
            Cmd::Restyle(key, style) => {
                for n in self.notes.iter_mut().filter(|n| n.key == key) {
                    n.restyled = Some((n.style, now));
                    n.style = style;
                }
            }
            Cmd::Ink(kind, color, dur, dashed) => self.push_ink(kind, color, dur, dashed),
            Cmd::RecolorInks(color) => {
                for ink in &mut self.inks {
                    ink.recolored = Some((ink.color, now));
                    ink.color = c(color);
                }
            }
            Cmd::CursorTo(to, dur) => {
                let from = self.cursor_now(now).unwrap_or(to);
                if self.cursor_pos.is_none() {
                    self.cursor_shown_at = now;
                }
                self.cursor_move = Some(CursorMove { from, to, start: now, dur });
                self.cursor_pos = Some(to);
            }
            Cmd::Click => {
                if let Some(p) = self.cursor_now(now) {
                    self.press_at = Some(now);
                    self.ripples.push((p, now));
                }
            }
            Cmd::Drop(to) => {
                let from = self.hud_bottom_center();
                self.drops.push(Drop { from, to, born: now });
                // the cursor appears where the gull lands
                self.hide_cursor(now);
                self.cursor_pos = Some(to);
                self.cursor_shown_at = now + Duration::from_millis(800);
            }
            Cmd::Tool(t) => self.tool = t,
            Cmd::Approval(a) => self.approval = Some(a),
            Cmd::Backdrop(on) => {
                if on != self.backdrop {
                    self.backdrop = on;
                    self.backdrop_at = now;
                }
            }
        }
    }

    fn hud_bottom_center(&self) -> (f32, f32) {
        self.regions
            .borrow()
            .iter()
            .find(|(id, _)| *id == RegionId::Hud)
            .map(|(_, b)| {
                let x: f32 = (b.origin.x + b.size.width / 2.).into();
                let y: f32 = (b.origin.y + b.size.height).into();
                (x, y)
            })
            .unwrap_or((self.stage.0 + STAGE_W / 2., 70.))
    }

    fn update_typing(&mut self, now: Instant, cx: &mut Context<Self>) {
        if let Some((text, start, cps)) = &self.typing {
            let n = (now.saturating_duration_since(*start).as_secs_f32() * cps) as usize;
            let s: String = text.chars().take(n).collect();
            let cur = self.input.read(cx).text();
            if cur.as_ref() != s {
                self.input.update(cx, |i, cx| i.set_text(s, cx));
            }
        }
    }

    // ------------------------------------------------------------ mouse (drag to snap)

    fn on_hud_down(&mut self, e: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let mx: f32 = e.position.x.into();
        // you're busy with it
        self.used = false;
        self.drag = Some(Drag {
            start_mouse: mx,
            grab: mx - self.tab_x,
            last: (mx, Instant::now()),
            speed: 0.,
            moved: false,
        });
        cx.notify();
    }

    fn on_root_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.drag {
            if e.pressed_button != Some(MouseButton::Left) {
                self.drag = None;
                cx.notify();
                return;
            }
            let (mx, now): (f32, _) = (e.position.x.into(), Instant::now());
            let dt = now.saturating_duration_since(d.last.1).as_secs_f32();
            if dt > 0.002 {
                d.speed = lerp(d.speed, (mx - d.last.0) / dt, 0.4);
                d.last = (mx, now);
            }
            if (mx - d.start_mouse).abs() > 4. {
                d.moved = true;
            }
            cx.notify();
        }
    }

    fn on_root_up(&mut self, _: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.drag.take() else { return };
        if d.moved {
            let vw: f32 = window.viewport_size().width.into();
            // held still before letting go: no flick
            let speed = if d.last.1.elapsed().as_millis() > 80 { 0. } else { d.speed.clamp(-2500., 2500.) };
            let heading = self.tab_x + speed * 0.12;
            self.snap = if heading < vw / 3. {
                Snap::Left
            } else if heading > vw * 2. / 3. {
                Snap::Right
            } else {
                Snap::Center
            };
            self.slide.release(self.tab_x - self.rest_x(vw), speed, 0., OPEN);
        } else if self.hud == Hud::Mini {
            self.mini = false;
            self.hud = Hud::Bar { working: false };
        }
        cx.notify();
    }

    /// Where the tab's centre sits when nobody is dragging it.
    fn rest_x(&self, vw: f32) -> f32 {
        let half = self.tab_w.x / 2.;
        match self.snap {
            Snap::Left => SIDE + half,
            Snap::Center => vw / 2.,
            Snap::Right => vw - SIDE - half,
        }
    }

    // ------------------------------------------------------------ the tab's shape

    fn shape(&self, window: &Window) -> Shape {
        match &self.hud {
            Hud::Bar { working } => Shape { w: BAR_W, h: TAB_H, tucked: 0., stop: if *working { 1. } else { 0. } },
            Hud::Chip { .. } | Hud::Listen => {
                let (label, most) = match &self.hud {
                    Hud::Chip { label, .. } => (label.clone(), LABEL_MAX),
                    _ => (self.words_shown(), WORDS_MAX),
                };
                let run = TextRun {
                    len: label.len(),
                    font: font(FONT_BRAND),
                    color: white(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().shape_line(label.clone(), px(17.), &[run], None);
                let text: f32 = line.width.into();
                let levels = if self.hud == Hud::Listen { 8. + LEVELS_W } else { 0. };
                let w = TEXT_X + text.ceil().min(most) + levels + 14. + END;
                // nothing left to stop
                let stop = if label.as_ref() == DONE { 0. } else { 1. };
                Shape { w: w + STOP * stop, h: TAB_H, tucked: 0., stop }
            }
            // the nub leans out a little to meet the pointer
            Hud::Mini if self.hovered == Some(RegionId::Hud) => {
                Shape { w: NUB_W + 8., h: NUB_H + 4., tucked: 1., stop: 0. }
            }
            Hud::Mini => Shape { w: NUB_W, h: NUB_H, tucked: 1., stop: 0. },
            Hud::Hidden => Shape { w: NUB_W, h: 0., tucked: 1., stop: 0. },
        }
    }

    fn tip_wanted(&self, cx: &App) -> bool {
        self.voice_tip
            && self.approval.is_none()
            && self.hud == Hud::Bar { working: false }
            && cx.global::<Prefs>().voice != Voice::TypingOnly
    }

    /// Move everything that rides on a spring forward to `now`.
    fn tick(&mut self, now: Instant, window: &Window, cx: &App) {
        // after a pause there's no previous frame to measure from
        let dt = if self.ticking {
            now.saturating_duration_since(self.last_tick).as_secs_f32().min(0.05)
        } else {
            0.008
        };
        self.last_tick = now;

        // Coming out of the edge, drop first and then open; going back in,
        // fold first and then lift.
        let to = self.shape(window);
        let w = if self.tab_h.x < NUB_H * 0.6 { NUB_W } else { to.w };
        let h = if to.h == 0. && self.tab_w.x > NUB_W + 40. { NUB_H } else { to.h };
        self.tab_w.aim(w, OPEN, CLOSE);
        self.tab_h.aim(h, OPEN, CLOSE);
        self.tucked.aim(to.tucked, CLOSE, OPEN);
        self.stop_in.aim(to.stop, SMALL, LEAVE);
        let mark = if self.hovered == Some(RegionId::Mark) && to.tucked == 0. { 1. } else { 0. };
        self.mark_hover.aim(mark, SMALL, SMALL);

        let want = Content::of(&self.hud);
        if let Some(content) = &want
            && !self.layers.iter().any(|l| l.content == *content)
        {
            let wait = if self.tab_h.x < NUB_H * 0.6 {
                0.2
            } else if self.tab_w.x < NUB_W * 2. {
                0.1
            } else {
                0.05
            };
            self.layers.push(Layer { content: content.clone(), shown: 0., wait, leaving: false });
        }
        for l in &mut self.layers {
            l.leaving = want.as_ref() != Some(&l.content);
            if l.leaving {
                l.shown -= dt / 0.09;
            } else if l.wait > 0. {
                l.wait -= dt;
            } else {
                l.shown = (l.shown + dt / 0.18).min(1.);
            }
        }
        self.layers.retain(|l| !l.leaving || l.shown > 0.);

        let open = self.tab_w.x > BAR_W - 12. && self.layers.iter().any(|l| l.shown >= 1.);
        let tip = if self.tip_wanted(cx) && open { 1. } else { 0. };
        let panel: Feel = (0.30, 0.82);
        self.tip_in.aim(tip, panel, LEAVE);
        self.approval_in.aim(if self.approval.is_some() { 1. } else { 0. }, panel, LEAVE);

        for s in [
            &mut self.tab_w,
            &mut self.tab_h,
            &mut self.tucked,
            &mut self.stop_in,
            &mut self.mark_hover,
            &mut self.slide,
            &mut self.tip_in,
            &mut self.approval_in,
        ] {
            s.step(dt);
        }
        if self.approval.is_some() || self.approval_in.settled() {
            self.approval_gone = None;
        }
    }

    fn springs_settled(&self) -> bool {
        [
            self.tab_w,
            self.tab_h,
            self.tucked,
            self.stop_in,
            self.mark_hover,
            self.slide,
            self.tip_in,
            self.approval_in,
        ]
        .iter()
        .all(Spring::settled)
    }

    // ------------------------------------------------------------ rendering pieces

    fn region(&self, id: RegionId) -> impl IntoElement {
        let regions = self.regions.clone();
        canvas(
            move |bounds, _, _| regions.borrow_mut().push((id, bounds)),
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// Centre of the mark on a tab `w` wide.
    fn mark_x(&self, w: f32) -> f32 {
        lerp(MARK_X, w / 2., self.tucked.x)
    }

    /// The mark, which slides from the start of the tab to the middle of the
    /// nub. On the open tab, hovering turns it into a "tuck away" chevron.
    fn render_mark(&self, w: f32, h: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.tucked.x;
        let hover = clamp01(self.mark_hover.x);
        let open = self.hud != Hud::Mini && self.hud != Hud::Hidden;
        // half-pixel steps: smooth, without drawing a new size every frame
        let size = (lerp(24., 17., k) * 2.).round() / 2.;
        let layer = |dy: f32, alpha: f32| {
            div()
                .absolute()
                .left_0()
                .top(px(dy))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .opacity(clamp01(alpha))
        };
        div()
            .id("tab-mark")
            .absolute()
            .left(px(self.mark_x(w) - 19.))
            .top(px(h / 2. - 19.))
            .size(px(38.))
            .rounded(px(10.))
            .bg(ca(PAPER, 0.14 * hover))
            .child(layer(-6. * hover, 1. - hover * 1.4).child(glyph(size, white())))
            .when(hover > 0., |d| {
                d.child(layer(6. * (1. - hover), hover * 1.4 - 0.4).child(ico("chevron-up", 20., white())))
            })
            .when(open, |d| {
                d.cursor_pointer()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.hud = Hud::Mini;
                        this.mini = true;
                        this.voice_tip = false;
                        cx.notify();
                    }))
            })
    }

    /// A white button that grows out of the right end of the tab.
    fn render_stop(&self, w: f32, h: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let size = STOP * self.stop_in.x.max(0.);
        div()
            .id("tab-stop")
            .absolute()
            .left(px(w - END - STOP / 2. - size / 2.))
            .top(px((h - size) / 2.))
            .size(px(size))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(white())
            .cursor_pointer()
            .hover(|s| s.bg(c(0xDCE4FF)))
            .active(|s| s.bg(c(0xC3D0FF)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
            .child(div().size(px(size * 0.34)).rounded(px(size * 0.08)).bg(c(COBALT)))
    }

    /// Three bars that show how loud you are.
    fn level_bars(&self, now: Instant) -> Div {
        let t = now.saturating_duration_since(self.t0).as_secs_f32();
        // without a microphone, for the previews, they breathe
        let level = if self.ears.listening() { self.level } else { 0.25 };
        let mut row = div().flex().flex_none().items_center().gap(px(3.)).h(px(18.));
        for (phase, k) in [(0.0f32, 0.75), (0.33, 1.), (0.66, 0.85)] {
            let h = 4. + 14. * (level * k * (0.45 + 0.35 * breathe(t / 0.7 + phase))).min(1.);
            row = row.child(div().w(px(3.)).h(px(h)).rounded_full().bg(white()));
        }
        row
    }

    fn words_shown(&self) -> SharedString {
        if self.words.is_empty() { "Listening".into() } else { self.words.clone() }
    }

    /// The text field and mic. Laid out at its full width from the start, so
    /// the tab uncovers it as it opens instead of squashing it.
    fn render_field(&self, cx: &mut Context<Self>) -> Div {
        let p = cx.global::<Prefs>();
        let (typing_only, ready) = (p.voice == Voice::TypingOnly, p.cheep == Install::Ready);
        let stop = (STOP + 6.) * self.stop_in.x.max(0.);
        div()
            .w(px(BAR_W - TEXT_X - END - stop))
            .gap(px(8.))
            .child(self.input.clone())
            .when(!typing_only, |d| {
                d.child(
                    div()
                        .id("bar-mic")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(36.))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca(PAPER, 0.14)))
                        .active(|s| s.bg(ca(PAPER, 0.24)))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_click(cx.listener(|this, _, _, cx| this.listen(Source::Microphone, cx)))
                        .child(ico(if ready { "mic" } else { "mic-off" }, 21., white())),
                )
            })
    }

    fn render_label(&self, text: SharedString) -> Div {
        div().font_family(FONT_BRAND).text_size(px(17.)).text_color(white()).child(
            div().flex_none().max_w(px(LABEL_MAX)).truncate().child(text),
        )
    }

    /// What you said so far. Of a long sentence you see the end.
    fn render_words(&self, now: Instant) -> Div {
        div()
            .gap(px(8.))
            .font_family(FONT_BRAND)
            .text_size(px(17.))
            .text_color(white())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .max_w(px(WORDS_MAX))
                    .overflow_hidden()
                    .child(div().flex_none().whitespace_nowrap().child(self.words_shown())),
            )
            .child(self.level_bars(now))
    }

    /// The tab: cobalt, square where it meets the screen edge, rounded at
    /// the bottom. `x`, `w` and `h` are already on whole device pixels.
    fn render_tab(&self, x: f32, top: f32, w: f32, h: f32, now: Instant, cx: &mut Context<Self>) -> impl IntoElement {
        // the curves grow with the height: none at the edge, small on the nub
        let k = (h - NUB_H) / (TAB_H - NUB_H);
        let (flare, round) = if k < 0. {
            (NUB_FLARE * h / NUB_H, (12f32).min(h / 2.))
        } else {
            (lerp(NUB_FLARE, FLARE, k.min(1.)), lerp(12., 16., k.min(1.)))
        };
        // Text keeps its distance from the mark as it slides, and is cut off
        // where the stop button begins, so nothing ever overlaps.
        let mark = self.mark_x(w);
        let stop = (END + STOP + 4.) * self.stop_in.x.max(0.);
        let mut words = div().absolute().top_0().left_0().h_full().w(px((w - stop).max(0.))).overflow_hidden();
        for l in &self.layers {
            let content = match &l.content {
                Content::Field => self.render_field(cx),
                Content::Label(text) => self.render_label(text.clone()),
                Content::Words => self.render_words(now),
            };
            let k = ease_out_cubic(l.shown);
            // labels roll upwards as one replaces another
            let roll = match (&l.content, l.leaving) {
                (Content::Field, _) => 0.,
                (_, true) => -8. * (1. - k),
                (_, false) => 8. * (1. - k),
            };
            words = words.child(
                content
                    .absolute()
                    .left(px(mark + TEXT_X - MARK_X))
                    .top(px((h - TAB_H) / 2. + roll))
                    .h(px(TAB_H))
                    .flex()
                    .items_center()
                    .opacity(k),
            );
        }
        let face = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .overflow_hidden()
            .child(words)
            .child(self.render_mark(w, h, cx))
            .when(self.stop_in.x > 0.02, |d| d.child(self.render_stop(w, h, cx)));
        let body = div()
            .absolute()
            .left(px(x))
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .rounded_b(px(round))
            .bg(c(COBALT))
            .child(face)
            .child(self.region(RegionId::Hud))
            .when(self.tucked.x < 0.5, |d| {
                d.child(
                    div().absolute().left(px(MARK_X - 19.)).top(px(5.)).size(px(38.)).child(self.region(RegionId::Mark)),
                )
            });
        with_flares(body, flare, c(COBALT))
            .id("hud")
            .when(self.hud == Hud::Mini, |d| d.cursor_pointer())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_hud_down))
            // a right-click is the quick way to settings
            .on_mouse_down(MouseButton::Right, |_, _, cx| {
                cx.stop_propagation();
                cx.defer(crate::open_settings);
            })
    }

    /// A paper note under the tab, pointing up at the mic.
    fn render_tip(&self, right: f32, top: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.tip_in.x;
        let live = self.tip_wanted(cx);
        let shortcut = SHORTCUTS[cx.global::<Prefs>().shortcut];
        let notch = canvas(
            |_, _, _| {},
            |b, _, window, _| {
                let mut p = PathBuilder::fill();
                let (x, y) = (b.origin.x, b.origin.y);
                p.move_to(point(x, y + px(8.)));
                p.line_to(point(x + px(8.), y));
                p.line_to(point(x + px(16.), y + px(8.)));
                p.close();
                if let Ok(path) = p.build() {
                    window.paint_path(path, c(PAPER));
                }
            },
        )
        .absolute()
        .top(px(-8.))
        .right(px(18.))
        .w(px(16.))
        .h(px(8.));
        div()
            .id("voice-tip")
            .absolute()
            .top(px(top - (1. - k) * 10.))
            .left(px(right - 300.))
            .w(px(300.))
            .opacity(clamp01(k))
            .px(px(16.))
            .py(px(12.))
            .rounded(px(12.))
            .bg(c(PAPER))
            .shadow(paper_shadow())
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                this.voice_tip = false;
                cx.notify();
            }))
            .child(notch)
            .child(
                div()
                    .font_family(FONT_BRAND)
                    .text_size(px(15.5))
                    .text_color(c(INK))
                    .child("Try your voice"),
            )
            .child(
                div()
                    .mt(px(2.))
                    .text_size(px(13.5))
                    .line_height(px(19.))
                    .text_color(c(INK_2))
                    .child(format!("Click the mic or press {shortcut}, then say what you want done.")),
            )
            .when(live, |d| d.child(self.region(RegionId::Tip)))
    }

    fn render_note(&self, n: &Note, now: Instant, cx: &mut Context<Self>) -> impl IntoElement {
        let (ox, oy) = self.stage;
        let shown = n.shown_len(now);
        let done = shown >= n.text.len();
        let pen_gone = n.pen_gone(now);
        // stay right under the tab when that tucks itself away
        let up = if n.key == TASK_NOTE { (TAB_H - self.tab_h.x).clamp(0., TAB_H - NUB_H) } else { 0. };
        let age = now.saturating_duration_since(n.born).as_secs_f32();
        let appear = ease_out_cubic(age / 0.26);
        let leave = fade_out(n.gone, now);
        let (mut bg, mut fg, mut pen) = n.style.colors();
        if let Some((from, at)) = n.restyled {
            let k = ease_in_out(now.saturating_duration_since(at).as_secs_f32() / 0.36);
            let (bg0, fg0, pen0) = from.colors();
            (bg, fg, pen) = (mix(bg0, bg, k), mix(fg0, fg, k), mix(pen0, pen, k));
        }
        let size = n.font();
        let red = n.style == NoteStyle::RedOnBlack;
        let mut text = n.text[..shown].to_string();
        let mut marks = Vec::new();
        if !done {
            // the pen: a dot that leads the words as they're written
            text.push_str(" ●");
            marks.push((shown..text.len(), HighlightStyle { color: Some(pen), ..Default::default() }));
        }
        let id = n.id;
        let hovered = self.hovered == Some(RegionId::Note(id)) && n.gone.is_none();
        div()
            .absolute()
            .left(px(ox + n.x))
            .top(px(oy + n.y - up + (1. - appear) * 10. - (1. - leave) * 6.))
            .opacity(appear * leave)
            .max_w(px(n.max_w))
            .child(
                div()
                    .relative()
                    .px(px(if red { 26. } else { 18. }))
                    .py(px(if red { 14. } else { 12. }))
                    .rounded(px(14.))
                    .bg(bg)
                    .shadow(paper_shadow())
                    .text_size(px(size))
                    .line_height(px(size * 1.35))
                    .when(red, |d| d.font_family(FONT_BRAND).font_weight(FontWeight::BOLD))
                    .text_color(fg)
                    .child(StyledText::new(text).with_highlights(marks))
                    .when(done && pen_gone < 1., |d| {
                        // the pen comes to rest on the note's edge, and leaves
                        d.child(
                            div()
                                .absolute()
                                .right(px(-6.))
                                .top(relative(0.5))
                                .mt(px(-6.))
                                .size(px(12.))
                                .opacity(1. - pen_gone)
                                .rounded_full()
                                .border_2()
                                .border_color(bg)
                                .bg(pen),
                        )
                    })
                    .when(n.gone.is_none(), |d| d.child(self.region(RegionId::Note(id))))
                    .when(hovered, |d| {
                        d.child(
                            div()
                                .id(("note-x", id))
                                .absolute()
                                .left(px(-7.))
                                .top(px(-7.))
                                .size(px(20.))
                                .rounded_full()
                                .bg(c(PAPER))
                                .border_1()
                                .border_color(c(LINE))
                                .shadow(paper_shadow())
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    for n in this.notes.iter_mut().filter(|n| n.id == id) {
                                        n.gone = Some(Instant::now());
                                    }
                                    this.hovered = None;
                                    cx.notify();
                                }))
                                .child(ico("x", 11., c(INK_2))),
                        )
                    }),
            )
    }

    /// Asks before anything risky, right under the tab.
    fn render_approval(&self, a: &Approval, x: f32, top: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.approval_in.x;
        let live = self.approval.is_some();
        div()
            .absolute()
            .left(px(x))
            .top(px(top - (1. - k) * 14.))
            .opacity(clamp01(k))
            .w(px(APPROVAL_W))
            .px(px(18.))
            .pt(px(14.))
            .pb(px(12.))
            .rounded(px(14.))
            .bg(c(PAPER))
            .shadow(paper_shadow())
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_none().size(px(8.)).rounded_full().bg(c(SIGNAL)))
                    .child(
                        div()
                            .font_family(FONT_BRAND)
                            .text_size(px(16.))
                            .text_color(c(INK))
                            .child(a.title.clone()),
                    ),
            )
            .child(
                div()
                    .mt(px(4.))
                    .pl(px(18.))
                    .text_size(px(13.5))
                    .line_height(px(19.))
                    .text_color(c(INK_2))
                    .child(a.body.clone()),
            )
            .child(
                div()
                    .mt(px(12.))
                    .flex()
                    .justify_end()
                    .gap(px(4.))
                    .child(
                        button("approval-dismiss", "Not now", Btn::Quiet)
                            .on_click(cx.listener(|this, _, _, cx| this.on_approval(false, cx))),
                    )
                    .child(
                        button("approval-approve", a.approve.clone(), Btn::Primary)
                            .on_click(cx.listener(|this, _, _, cx| this.on_approval(true, cx))),
                    ),
            )
            .when(live, |d| d.child(self.region(RegionId::Approval)))
    }

    fn ink_strokes(&self, now: Instant) -> Vec<Stroke> {
        let (ox, oy) = self.stage;
        let mut out = Vec::new();
        for ink in &self.inks {
            let p = clamp01(now.saturating_duration_since(ink.born).as_secs_f32() / ink.dur);
            let mut color = ink.color;
            if let Some((from, at)) = ink.recolored {
                color = mix(from, color, ease_in_out(now.saturating_duration_since(at).as_secs_f32() / 0.36));
            }
            let color = color.opacity(fade_out(ink.gone, now));
            let wob = |u: f32, amp: f32| amp * (u * 2. * PI * 1.3 + ink.seed).sin();
            let mk = |pts: Vec<(f32, f32)>| -> Vec<Point<Pixels>> {
                pts.into_iter().map(|(x, y)| point(px(ox + x), px(oy + y))).collect()
            };
            match ink.kind {
                InkKind::Arrow { from, to, bend } => {
                    let shaft_p = ease_out_cubic(p / 0.8);
                    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                    let len = (dx * dx + dy * dy).sqrt().max(1.);
                    let (nx, ny) = (-dy / len, dx / len);
                    let ctrl = (from.0 + dx / 2. + nx * bend, from.1 + dy / 2. + ny * bend);
                    let n = 40;
                    let k = ((n as f32) * shaft_p).ceil() as usize;
                    let mut pts = Vec::new();
                    for i in 0..=k.min(n) {
                        let u = i as f32 / n as f32;
                        let a = (1. - u) * (1. - u);
                        let b = 2. * (1. - u) * u;
                        let cc = u * u;
                        let w = wob(u, 1.0) * (1. - u);
                        pts.push((
                            a * from.0 + b * ctrl.0 + cc * to.0 + nx * w,
                            a * from.1 + b * ctrl.1 + cc * to.1 + ny * w,
                        ));
                    }
                    if pts.len() >= 2 {
                        out.push(Stroke { pts: mk(pts), color, width: ink.width, dashed: false });
                    }
                    let head = ease_out_cubic((p - 0.8) / 0.2);
                    if head > 0. {
                        // direction at the tip
                        let u = 0.97;
                        let tx = 2. * (1. - u) * (ctrl.0 - from.0) + 2. * u * (to.0 - ctrl.0);
                        let ty = 2. * (1. - u) * (ctrl.1 - from.1) + 2. * u * (to.1 - ctrl.1);
                        let tl = (tx * tx + ty * ty).sqrt().max(1.);
                        let (ux, uy) = (tx / tl, ty / tl);
                        let hl = 17. * head;
                        for sgn in [1.0f32, -1.0] {
                            let ang = 0.5 * sgn;
                            let (cs, sn) = (ang.cos(), ang.sin());
                            let rx = ux * cs - uy * sn;
                            let ry = ux * sn + uy * cs;
                            out.push(Stroke {
                                pts: mk(vec![to, (to.0 - rx * hl, to.1 - ry * hl)]),
                                color,
                                width: ink.width,
                                dashed: false,
                            });
                        }
                    }
                }
                InkKind::Underline { from, to } => {
                    let q = ease_out_cubic(p);
                    let n = 24;
                    let k = ((n as f32) * q).ceil() as usize;
                    let pts: Vec<(f32, f32)> = (0..=k.min(n))
                        .map(|i| {
                            let u = i as f32 / n as f32;
                            (from.0 + (to.0 - from.0) * u, from.1 + (to.1 - from.1) * u + wob(u, 1.2) - 2. * u * u)
                        })
                        .collect();
                    if pts.len() >= 2 {
                        out.push(Stroke { pts: mk(pts), color, width: ink.width, dashed: false });
                    }
                }
                InkKind::Box { x, y, w, h } => {
                    let q = ease_in_out(p);
                    let per = 2. * (w + h);
                    let mut pts = Vec::new();
                    let n = 96;
                    let k = ((n as f32) * q * 1.04).ceil() as usize;
                    for i in 0..=k.min(n + 4) {
                        let d = (i as f32 / n as f32) * per;
                        let (mut px_, mut py_) = rect_point(x, y, w, h, d.rem_euclid(per));
                        // soften corners a touch
                        px_ = px_.clamp(x + 0.5, x + w - 0.5);
                        py_ = py_.clamp(y + 0.5, y + h - 0.5);
                        let wv = wob(i as f32 / n as f32, 1.1);
                        pts.push((px_ + wv * 0.6, py_ + wv * 0.6));
                    }
                    if pts.len() >= 2 {
                        out.push(Stroke { pts: mk(pts), color, width: ink.width - 0.5, dashed: false });
                    }
                }
                InkKind::Loop { cx: ex, cy: ey, rx, ry } => {
                    let q = p;
                    let n = 80;
                    let k = ((n as f32) * q).ceil() as usize;
                    let pts: Vec<(f32, f32)> = (0..=k.min(n))
                        .map(|i| {
                            let a = -PI / 2. + i as f32 / n as f32 * 2. * PI;
                            let w = wob(i as f32 / n as f32, 3.0);
                            (ex + (rx + w) * a.cos(), ey + (ry + w) * a.sin())
                        })
                        .collect();
                    if pts.len() >= 2 {
                        out.push(Stroke { pts: mk(pts), color, width: ink.width, dashed: ink.dashed });
                    }
                }
            }
        }
        out
    }

    fn is_animating(&self, now: Instant) -> bool {
        !self.schedule.is_empty()
            || self.typing.is_some()
            || !self.springs_settled()
            || self.layers.iter().any(|l| {
                l.leaving || l.shown < 1. || l.content == Content::Words
            })
            || self.cursor_gone.is_some()
            || !self.ripples.is_empty()
            || !self.drops.is_empty()
            || self.cursor_move.map(|m| now < m.start + Duration::from_secs_f32(m.dur + 0.05)).unwrap_or(false)
            || self.press_at.map(|t| now < t + Duration::from_millis(400)).unwrap_or(false)
            || now < self.cursor_shown_at + Duration::from_millis(300)
            || now < self.backdrop_at + Duration::from_millis(300)
            || self.notes.iter().any(|n| n.pen_gone(now) < 1. || now < n.born + Duration::from_millis(300) || n.gone.is_some())
            || self.notes.iter().any(|n| n.restyled.map(|(_, t)| now < t + Duration::from_millis(400)).unwrap_or(false))
            || self.inks.iter().any(|i| now < i.born + Duration::from_secs_f32(i.dur + 0.05) || i.gone.is_some())
            || self.inks.iter().any(|i| i.recolored.map(|(_, t)| now < t + Duration::from_millis(400)).unwrap_or(false))
    }
}

fn rect_point(x: f32, y: f32, w: f32, h: f32, d: f32) -> (f32, f32) {
    if d < w {
        (x + d, y)
    } else if d < w + h {
        (x + w, y + (d - w))
    } else if d < 2. * w + h {
        (x + w - (d - w - h), y + h)
    } else {
        (x, y + h - (d - 2. * w - h))
    }
}

impl Focusable for Overlay {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        self.run_due(now, cx);
        self.update_typing(now, cx);
        self.tick(now, window, cx);
        self.notes.retain(|n| fade_out(n.gone, now) > 0.);
        self.inks.retain(|i| fade_out(i.gone, now) > 0.);
        self.cursor_gone = self.cursor_gone.filter(|(_, t)| fade_out(Some(*t), now) > 0.);
        self.ripples.retain(|(_, t)| now < *t + Duration::from_millis(520));
        self.drops.retain(|d| now < d.born + Duration::from_millis(950));
        if let Some(m) = self.cursor_move {
            if now > m.start + Duration::from_secs_f32(m.dur) {
                self.cursor_pos = Some(m.to);
                self.cursor_move = None;
            }
        }

        if std::mem::take(&mut self.wants_keys) {
            window.activate_window();
            let field = self.input.focus_handle(cx);
            window.focus(&field, cx);
        }

        // hit regions are re-captured on every frame
        self.regions.borrow_mut().clear();

        let vp = window.viewport_size();
        let (vw, vh): (f32, f32) = (vp.width.into(), vp.height.into());
        self.stage = (((vw - STAGE_W) / 2.).round(), ((vh - STAGE_H) / 2. + 24.).round().max(120.));
        let (ox, oy) = self.stage;

        let mut root = div()
            .id("overlay-root")
            .size_full()
            .relative()
            .font_family(FONT)
            .key_context("Overlay")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &ToggleVoice, _, cx| this.call(cx)))
            .on_mouse_move(cx.listener(Self::on_root_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_root_up))
            .when(self.pick.as_ref().is_some_and(|p| p.up.is_none()), |d| d.cursor(CursorStyle::Crosshair));

        // 1. backdrop app
        let since = now.saturating_duration_since(self.backdrop_at).as_secs_f32();
        let k = if self.backdrop { ease_out_cubic(since / 0.3) } else { 1. - clamp01(since / FADE) };
        if k > 0. {
            root = root.child(
                mock_app::render(point(px(ox), px(oy + (1. - k) * 12.)), self.tool, k)
                    .when(self.backdrop, |d| d.child(self.region(RegionId::Backdrop))),
            );
        }

        // 2. ink
        let strokes = self.ink_strokes(now);
        if !strokes.is_empty() {
            root = root.child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        // A white keyline under every stroke (all of them
                        // first), so ink reads on dark apps and light ones.
                        for halo in [true, false] {
                            for s in &strokes {
                                let w = if halo { s.width + 4. } else { s.width };
                                let mut b = PathBuilder::stroke(px(w)).with_style(PathStyle::Stroke(StrokeOptions {
                                    line_width: w,
                                    line_cap: LineCap::Round,
                                    line_join: LineJoin::Round,
                                    miter_limit: 4.,
                                }));
                                if s.dashed {
                                    b = b.dash_array(&[px(8.), px(7.)]);
                                }
                                b.move_to(s.pts[0]);
                                for p in &s.pts[1..] {
                                    b.line_to(*p);
                                }
                                if let Ok(path) = b.build() {
                                    let color = if halo { ca(PAPER, 0.92 * s.color.a) } else { s.color };
                                    window.paint_path(path, color);
                                }
                            }
                        }
                    },
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        }

        // 3. notes
        let notes = self.notes.clone();
        for n in &notes {
            root = root.child(self.render_note(n, now, cx));
        }

        // 4. the gull that flies to the cursor
        for d in &self.drops {
            let t = clamp01(now.saturating_duration_since(d.born).as_secs_f32() / 0.9);
            let u = t * t * (3. - 2. * t);
            let to = (ox + d.to.0, oy + d.to.1);
            let x = lerp(d.from.0, to.0, ease_out_cubic(t));
            let y = lerp(d.from.1, to.1, u);
            let size = lerp(40., 22., t);
            let alpha = if t > 0.75 { 1. - (t - 0.75) / 0.25 } else { clamp01(t / 0.1) };
            root = root.child(
                img("brand/drop.svg")
                    .absolute()
                    .left(px(x - size / 2.))
                    .top(px(y - size / 2.))
                    .size(px(size))
                    .opacity(alpha),
            );
        }

        // 5. click ripples
        for ((x, y), t) in &self.ripples {
            let p = clamp01(now.saturating_duration_since(*t).as_secs_f32() / 0.5);
            let r = 6. + 20. * ease_out_cubic(p);
            root = root.child(
                div()
                    .absolute()
                    .left(px(ox + x - r))
                    .top(px(oy + y - r))
                    .size(px(2. * r))
                    .rounded_full()
                    .border_2()
                    .border_color(ca(INK_COBALT, 1. - p))
                    .bg(ca(INK_COBALT, 0.18 * (1. - p))),
            );
        }

        // 6. agent cursor
        if let Some(((x, y), t)) = self.cursor_gone {
            let hot = 5. / 32. * 34.;
            root = root.child(
                img("brand/agent-cursor.svg")
                    .absolute()
                    .left(px(ox + x - hot))
                    .top(px(oy + y - hot))
                    .size(px(34.))
                    .opacity(fade_out(Some(t), now)),
            );
        }
        if let Some((x, y)) = self.cursor_now(now) {
            if now >= self.cursor_shown_at {
                let appear = ease_out_cubic(now.saturating_duration_since(self.cursor_shown_at).as_secs_f32() / 0.25);
                let press = self
                    .press_at
                    .map(|t| press_curve(now.saturating_duration_since(t).as_secs_f32() / 0.36))
                    .unwrap_or(1.);
                let s = 34. * press;
                let hot = 5. / 32. * s;
                root = root.child(
                    img("brand/agent-cursor.svg")
                        .absolute()
                        .left(px(ox + x - hot))
                        .top(px(oy + y - hot))
                        .size(px(s))
                        .opacity(appear),
                );
            }
        }

        // 7. the tab, with the voice tip or an approval hanging under it
        let rest = self.rest_x(vw);
        self.tab_x = match &self.drag {
            Some(d) if d.moved => {
                // past the last place it can sit, it only follows reluctantly
                let x = f32::from(window.mouse_position().x) - d.grab;
                let half = self.tab_w.x / 2. + SIDE;
                let held = x.clamp(half, (vw - half).max(half));
                held + (x - held) * 0.15
            }
            _ => rest + self.slide.x,
        };
        // whole device pixels, edge by edge, so a centred tab stays centred
        let scale = window.scale_factor();
        let snap = |v: f32| (v * scale).round() / scale;
        // the client area can start above the screen; keep the tab flush
        let top = self.overhang;
        let (left, right) = (snap(self.tab_x - self.tab_w.x / 2.), snap(self.tab_x + self.tab_w.x / 2.));
        let h = snap(self.tab_h.x.max(0.));
        if h > 0. {
            root = root.child(self.render_tab(left, top, right - left, h, now, cx));
        }
        if let Some(a) = self.approval.clone().or_else(|| self.approval_gone.clone()) {
            let x = match self.snap {
                Snap::Left => left,
                Snap::Center => snap(self.tab_x - APPROVAL_W / 2.),
                Snap::Right => right - APPROVAL_W,
            };
            let x = x.clamp(12., (vw - APPROVAL_W - 12.).max(12.));
            root = root.child(self.render_approval(&a, x, top + h + 12., cx));
        }
        if self.tip_in.x > 0.01 {
            root = root.child(self.render_tip(right, top + h + 12., cx));
        }

        self.ticking = self.is_animating(now);
        if self.ticking {
            window.request_animation_frame();
        }
        root
    }
}
