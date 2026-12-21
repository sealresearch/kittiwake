//! What happens with what you say or type.
//!
//! A command goes to Ocellus first, which plans a direct one ("click save and
//! type hello") by itself, at once. When it takes more than that, the AI you
//! linked plans: it gets your words and a picture of the screen and answers
//! with steps, Ocellus carries them out, and what came of them goes back to
//! the AI with a new picture, until it's done. Before anything that can't be
//! taken back, you're asked.
//!
//! They don't wait for each other, or for you, if that can be helped. When you
//! begin with "open the browser and go to GitHub", Ocellus does that as soon as
//! it hears it, while you go on talking (`Early`). And the AI starts to think
//! at the first short pause in what you say (`Guess`).

use super::*;

/// What a command is waiting for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Stage {
    /// Ocellus makes steps of your words.
    Plan,
    /// Ocellus takes a picture for the AI.
    Look,
    /// The AI thinks.
    Think,
    /// Ocellus reads the steps of the AI.
    Read,
    /// You have to agree first.
    Ask,
    /// Ocellus carries out the steps.
    Act,
    /// Ocellus looks for the thing that the AI wants to point out.
    Show,
}

/// A command that is being carried out.
pub(super) struct Task {
    began: Instant,
    text: String,
    spoken: bool,
    pub(super) stage: Stage,
    /// What this stage waits for wasn't asked yet, but will be at this moment:
    /// Windows needs some time to put your app back in front, and a page to
    /// appear.
    send_at: Option<Instant>,
    steps: Vec<Value>,
    done: Vec<Done>,
    /// The cursor has been to the place of the current step.
    landed: bool,
    /// When Stop was pressed.
    stopped: Option<Instant>,
    /// The AI, if it plans this.
    ai: Option<Planner>,
    /// What Ocellus was asked last. Anything else it says isn't about this.
    asked: u64,
    /// The steps or the answer of the AI are there, but wait until Ocellus has
    /// opened what you began with.
    held: bool,
    answer: Option<Result<Answer, String>>,
    /// Ocellus has tried the beginning already.
    tried: bool,
}

impl Task {
    fn new(text: String, spoken: bool) -> Self {
        Self {
            began: Instant::now(),
            text,
            spoken,
            stage: Stage::Plan,
            send_at: None,
            steps: Vec::new(),
            done: Vec::new(),
            landed: false,
            stopped: None,
            ai: None,
            asked: 0,
            held: false,
            answer: None,
            tried: false,
        }
    }
}

/// The apps and sites that you began with. Ocellus opens them as soon as it
/// hears them, before you've finished, and while the AI thinks.
#[derive(Default)]
pub(super) struct Early {
    steps: Vec<Value>,
    /// The requests for those that Ocellus isn't done with.
    going: Vec<u64>,
    /// What went wrong.
    failed: Option<String>,
    /// The steps that follow go on from the last of these.
    fresh: bool,
}

impl Early {
    /// What is left of these steps.
    fn rest(&self, steps: Vec<Value>) -> Vec<Value> {
        let what = |s: &Value| {
            let site = s["site"].as_str().map(|a| a.trim_start_matches("https://").trim_start_matches("www.").trim_end_matches('/').to_string());
            (s["do"].clone(), s["id"].clone(), site)
        };
        let done = self.steps.len() <= steps.len() && self.steps.iter().zip(&steps).all(|(a, b)| what(a) == what(b));
        if done { steps[self.steps.len()..].to_vec() } else { steps }
    }

    fn names(steps: &[Value]) -> String {
        steps.iter().filter_map(|s| s["app"].as_str().or(s["site"].as_str())).collect::<Vec<_>>().join(" and ")
    }

    fn last(&mut self) -> Option<Value> {
        std::mem::take(&mut self.fresh).then(|| self.steps.last().cloned()).flatten()
    }
}

/// What you've said so far, at a short pause. You may still go on, so nothing
/// is done, but the thinking starts. It becomes the task if that was all.
pub(super) struct Guess {
    task: Task,
    /// What Ocellus made of it, if it can do this by itself.
    steps: Option<Vec<Value>>,
    /// The AI has thought.
    answer: Option<Result<Answer, String>>,
}

impl Guess {
    /// Whether this is what it was about. The AI understands a command that
    /// was heard a little wrong.
    fn is(&self, text: &str) -> bool {
        let asked = matches!(self.task.stage, Stage::Look | Stage::Think);
        if asked { brain::near(&self.task.text, text) } else { brain::same(&self.task.text, text) }
    }
}

/// How many times that may happen while you say one thing.
const GUESSES: usize = 5;
/// For the AI, if you did go on.
const TOO_EARLY: &str = "The message before this one came too early: the user was still talking. Nothing was done with it.";

struct Planner {
    which: prefs::Subscription,
    speed: usize,
    rounds: usize,
    /// What it hears next.
    news: String,
    /// The screen that its last answer was about, and how much smaller the
    /// picture of it was.
    seen: Option<([i32; 4], f32)>,
    answer: Answer,
    /// It has done something, not just talked.
    acted: bool,
}

/// How often the AI may think about one command.
const ROUNDS: usize = 30;
/// What the last step did may take a moment to show.
/// Ocellus has already waited for the screen to come to rest.
const SETTLE: Duration = Duration::from_millis(100);

/// You're about to click the thing that gets this name.
pub(super) struct Pick {
    say: String,
    since: Instant,
    /// The mouse button was up, so the next press is for us.
    armed: bool,
    /// Where you clicked, on the desktop.
    at: Option<(i32, i32)>,
    /// When the button came up again, and whether Ocellus was asked about it.
    pub(super) up: Option<(Instant, bool)>,
}

/// Tells the hand on the mouse from Ocellus, which puts the pointer somewhere
/// in one jump. While it works, the overlay lets every click through, except
/// when you reach for the tab yourself.
#[derive(Default)]
pub(super) struct Pointer {
    at: (f32, f32),
    moving: u32,
    still: u32,
    pub(super) by_hand: bool,
}

impl Pointer {
    /// Called about 60 times a second. `slides`: the current step moves the
    /// pointer bit by bit. Returns whether it moved.
    fn track(&mut self, at: (f32, f32), slides: bool) -> bool {
        let far = (at.0 - self.at.0).hypot(at.1 - self.at.1);
        self.at = at;
        if far < 2. {
            self.still += 1;
            return false;
        }
        if self.still >= 3 {
            self.moving = 0;
            if far > 60. {
                self.by_hand = false;
            }
        }
        self.still = 0;
        self.moving += 1;
        if self.moving >= 3 && !slides {
            self.by_hand = true;
        }
        true
    }
}

/// What you said without the uhs. A full stop belongs to the sentence, not to
/// the command.
fn command(said: &str) -> String {
    let uh = |w: &&str| !["uh", "uhh", "uhm", "um", "umm", "erm", "eh", "hmm", "hm"].contains(&w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().as_str());
    let t = said.split_whitespace().filter(uh).collect::<Vec<_>>().join(" ");
    t.strip_suffix('.').unwrap_or(&t).to_string()
}

fn working(label: impl Into<SharedString>) -> Hud {
    Hud::Chip { label: label.into(), working: true }
}

const FIELD: Hud = Hud::Bar { working: false };

// ------------------------------------------------------------------ what you say

impl Overlay {
    /// The shortcut: listen, or with the mic off give you the field. While
    /// something is going on, that's over.
    pub fn call(&mut self, cx: &mut Context<Self>) {
        if self.hud == Hud::Hidden {
            self.drop_in(cx);
        } else if self.ears.listening() {
            self.ears.finish();
        } else if self.task.is_some() || self.pick.is_some() {
            self.stop(cx);
        } else if cx.global::<Prefs>().voice == Voice::Cheep {
            self.listen(Source::Microphone, cx);
        } else {
            self.hud = FIELD;
            self.used = false;
            self.wants_keys = true;
            if let Some(h) = self.hwnd {
                win32::to_front(h);
            }
            cx.notify();
        }
    }

    pub fn listen(&mut self, from: Source, cx: &mut Context<Self>) {
        if self.task.is_some() || self.pick.is_some() || self.ears.listening() {
            return;
        }
        self.schedule.clear();
        self.typing = None;
        self.voice_tip = false;
        self.used = true;
        self.dismiss(TASK_NOTE);
        let why_not: Option<String> = if win32::guarded_game() {
            Some("VALORANT is open. I'll listen again when you've closed it.".into())
        } else {
            match &cx.global::<Prefs>().cheep {
                Install::Ready => None,
                Install::Downloading(k) => Some(format!("Cheep is still downloading, {:.0}%. Try again in a moment.", k * 100.)),
                Install::Checking => Some("Cheep is almost ready. Try again in a moment.".into()),
                Install::No => {
                    cx.defer(ears::install);
                    Some("Cheep, which turns speech into text, is downloading now. Try again in a moment.".into())
                }
                Install::Failed(why) => Some(format!("I can't listen yet. {why}")),
            }
        };
        if let Some(why) = why_not {
            self.task_note(why);
            return cx.notify();
        }
        self.get_ready(cx);
        self.guesses = 0;
        self.early = Early::default();
        self.heard.clear();
        if let Some(h) = self.hwnd {
            // a click on the tab takes the front away from your app
            win32::step_aside(h, self.front);
        }
        self.words = SharedString::default();
        self.level = 0.;
        self.ears.listen(from);
        self.hud = Hud::Listen;
        cx.notify();
    }

    /// A command is coming: have everything in memory by the time it's there.
    pub(super) fn get_ready(&mut self, cx: &mut Context<Self>) {
        self.set_unseen(true);
        self.hands.warm();
        let p = cx.global::<Prefs>();
        if let Some(ai) = p.ai() {
            self.brain.warm(ai, p.speed);
        }
        cx.update_global::<Memory, _>(|m, _| m.refresh());
    }

    /// Keep up with what you say; called from `poll`.
    pub(super) fn follow_ears(&mut self, cx: &mut Context<Self>) {
        if self.ears.listening() && win32::escape_down() {
            return self.stop(cx);
        }
        for h in self.ears.heard() {
            match h {
                Heard::Level(l) => self.level = l,
                Heard::Words(w) => {
                    self.open_early(&command(&w), false, cx);
                    self.words = w.into();
                    self.hands.warm();
                }
                Heard::Pause(t) => {
                    self.heard.push((Instant::now(), format!("a pause after “{t}”")));
                    self.open_early(&command(&t), true, cx);
                    self.guess(command(&t), cx);
                }
                Heard::Said(t, quiet) => {
                    self.hud = FIELD;
                    self.submit(command(&t), Some(quiet), cx);
                }
                Heard::Nothing => {
                    self.drop_guess();
                    self.hud = FIELD;
                    self.task_note("I didn't hear anything.".into());
                }
                Heard::Failed(why) => {
                    self.drop_guess();
                    self.hud = FIELD;
                    self.task_note(why);
                }
            }
            cx.notify();
        }
    }

    /// Type this into the tab and press Enter, after `secs` (`--say`).
    pub fn say(&mut self, text: String, secs: f32, cx: &mut Context<Self>) {
        self.t0 = Instant::now();
        self.at(secs, Cmd::Type(text.clone(), 30.));
        self.at(secs + text.chars().count() as f32 / 30. + 0.3, Cmd::Say(text));
        cx.notify();
    }

    /// Find things, but leave the mouse and keyboard alone (`--dry`).
    pub fn set_dry(&mut self) {
        self.hands.dry = true;
    }

    pub(super) fn set_unseen(&mut self, on: bool) {
        if on != self.unseen
            && !self.filmable
            && let Some(h) = self.hwnd
        {
            self.unseen = on;
            win32::hide_from_capture(h, on);
        }
    }
}

// ------------------------------------------------------------------ a command

impl Overlay {
    /// A command, typed or spoken so many seconds ago.
    pub(super) fn submit(&mut self, text: String, spoken: Option<f32>, cx: &mut Context<Self>) {
        if spoken.is_none() || self.early.failed.is_some() {
            self.early = Early::default();
            self.drop_guess();
        }
        if self.guess.as_ref().is_some_and(|g| !g.is(&text)) {
            self.drop_guess();
        }
        if text.is_empty() || self.task.is_some() || self.pick.is_some() {
            return;
        }
        self.schedule.clear();
        self.typing = None;
        self.voice_tip = false;
        self.used = true;
        self.dismiss(TASK_NOTE);
        let lesson = memory::lesson(&text);
        if let Some(l @ (Lesson::Nick(_) | Lesson::Forget(_))) = lesson {
            let said = cx.update_global::<Memory, _>(|m, _| match l {
                Lesson::Nick(n) => m.learn(n),
                Lesson::Forget(say) | Lesson::Tag(say) => m.forget(&say),
            });
            self.clear_input(cx);
            let said = said.unwrap_or_else(|e| e);
            diary::begin(&format!("a name, “{text}”: {said}"));
            self.task_note(said);
            cx.notify();
            return;
        }
        let p = cx.global::<Prefs>();
        let why_not: Option<String> = if !p.specs.ocellus_ok() {
            Some(format!("Ocellus can't run on this PC. {}.", p.ocellus_runs_on()))
        } else {
            match &p.ocellus {
                Install::Ready => None,
                Install::Downloading(k) => Some(format!("Ocellus is still downloading, {:.0}%. Try again in a moment.", k * 100.)),
                Install::Checking => Some("Ocellus is almost ready. Try again in a moment.".into()),
                Install::No | Install::Failed(_) => {
                    cx.defer(crate::open_setup);
                    Some("Ocellus isn't on this PC yet. Setup downloads it.".into())
                }
            }
        };
        if let Some(why) = why_not {
            self.drop_guess();
            self.task_note(why);
            cx.notify();
            return;
        }
        self.clear_input(cx);
        self.set_unseen(true);
        self.get_out_of_the_way();
        if let Some(Lesson::Tag(say)) = lesson {
            if let Some(h) = self.hwnd {
                win32::raise(h);
            }
            self.hud = working("Click the thing to tag");
            self.pick = Some(Pick { say, since: Instant::now(), armed: false, at: None, up: None });
            cx.notify();
            return;
        }
        self.hud = working("Working");
        diary::begin(&match spoken {
            Some(ago) => format!("you said “{text}”, {ago:.2} s ago"),
            None => format!("you typed “{text}”"),
        });
        let task = Task::new(text, spoken.is_some());
        if spoken.is_some() {
            self.heard.drain(..).for_each(|(at, what)| diary::before(task.began, at, &what));
        }
        if let Some(g) = self.guess.take() {
            return self.go_on_with(g, task, cx);
        }
        self.task = Some(Task { send_at: Some(task.began + Duration::from_millis(80)), ..task });
        cx.notify();
    }

    fn clear_input(&mut self, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| {
            i.force_caret = false;
            i.set_text("", cx)
        });
    }

    /// Let clicks through and put your app back in front.
    fn get_out_of_the_way(&mut self) {
        self.hovered = None;
        self.pointer.by_hand = false;
        if let Some(h) = self.hwnd {
            win32::set_click_through(h, true);
            self.click_through = true;
            // what was just opened may still be on its way to the front
            win32::step_aside(h, self.front.filter(|_| self.early.steps.is_empty()));
        }
    }

    /// Stop button: end the task, keep what's on screen.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.ears.listening() {
            self.ears.cancel();
            self.drop_guess();
            if !self.early.going.is_empty() {
                self.hands.stop();
            }
            self.early = Early::default();
            self.hud = FIELD;
            return cx.notify();
        }
        if self.pick.is_some() {
            return self.end_pick(Err("No tag made.".into()), cx);
        }
        if let Some(t) = &mut self.task {
            if self.early.going.is_empty() && (t.send_at.is_some() || matches!(t.stage, Stage::Think | Stage::Ask)) {
                // Ocellus isn't busy with it
                return self.give_up("stopped".into(), cx);
            }
            t.stopped = Some(Instant::now());
            self.hands.stop();
            return;
        }
        self.schedule.clear();
        self.typing = None;
        self.hide_cursor(Instant::now());
        self.drops.clear();
        self.hud = FIELD;
        self.input.update(cx, |i, _| i.force_caret = false);
        cx.notify();
    }

    /// Keep up with Ocellus and the AI; called from `poll`.
    pub(super) fn follow_task(&mut self, h: Hwnd, cx: &mut Context<Self>) {
        let now = Instant::now();
        if self.task.is_none() {
            if let Some(f) = win32::front_app() {
                self.front = Some(f);
            }
            let idle = self.pick.is_none() && !self.ears.listening();
            if self.unseen && idle && (self.hud == Hud::Mini || self.input.read(cx).text().is_empty()) {
                self.set_unseen(false);
            }
        }
        // during the steps, Ocellus watches for Esc itself
        let waiting = self.task.as_ref().is_some_and(|t| matches!(t.stage, Stage::Think | Stage::Ask));
        if waiting && win32::escape_down() {
            return self.stop(cx);
        }
        if self.task.as_ref().and_then(|t| t.send_at).is_some_and(|at| at <= now) {
            self.send(cx);
        }
        for (about, said) in self.hands.heard() {
            if self.hands.dry {
                match &said {
                    Said::Tagged(t) => eprintln!("Tagged({} {} {})", t["name"], t["kind"], t["at"]),
                    _ => eprintln!("{said:?}"),
                }
            }
            self.on_said(h, about, said, cx);
        }
        if let Some(answer) = self.brain.heard() {
            if self.hands.dry {
                eprintln!("{answer:?}");
            }
            match &mut self.guess {
                Some(g) if self.task.is_none() => g.answer = Some(answer),
                _ => self.on_answer(answer, cx),
            }
        }
        // it should have let go by now
        if self.task.as_ref().and_then(|t| t.stopped).is_some_and(|t| t.elapsed() > Duration::from_millis(1500)) {
            self.hands.quit();
            self.give_up("stopped".into(), cx);
        }
    }

    /// Ask Ocellus for what this stage needs.
    fn send(&mut self, cx: &mut Context<Self>) {
        let hasty = cx.global::<Prefs>().ai().is_some();
        let Some(t) = &mut self.task else { return };
        t.send_at = None;
        if t.stage == Stage::Act && !self.early.going.is_empty() {
            t.held = true;
            return;
        }
        let sent = match (t.stage, &t.ai) {
            (Stage::Plan, _) => self.hands.plan(&t.text),
            (Stage::Look, _) => self.hands.shot(),
            (Stage::Act, Some(ai)) => self.hands.act_planned(&t.steps, self.early.last(), ai.answer.done && ai.speed > 0),
            (Stage::Act, None) => self.hands.act(&t.steps, hasty, self.early.last(), true),
            _ => return,
        };
        match sent {
            Ok(n) => t.asked = n,
            Err(e) => return self.give_up(e, cx),
        }
        if t.stage == Stage::Look {
            // once the picture is taken
            self.go_ahead(cx);
        }
    }

    /// `about`: the number of the request.
    fn on_said(&mut self, h: Hwnd, about: Option<u64>, said: Said, cx: &mut Context<Self>) {
        if let Some(k) = about.and_then(|n| self.early.going.iter().position(|g| *g == n)) {
            if let Said::Over(end) = said {
                self.early.going.remove(k);
                let how = end.as_ref().err().map_or("that's open".into(), |e| format!("didn't work: {e}"));
                self.heard.push((Instant::now(), how));
                if let Err(e) = end {
                    self.early.failed.get_or_insert(e);
                }
                if self.early.going.is_empty() && self.task.is_some() {
                    self.on_early(cx);
                }
            }
            return;
        }
        if self.pick.as_ref().is_some_and(|p| p.up.is_some()) {
            match said {
                Said::Tagged(t) => self.end_pick(Ok(t), cx),
                Said::Over(Err(e)) | Said::Gone(e) => self.end_pick(Err(e), cx),
                _ => {}
            }
            return;
        }
        let gone = matches!(said, Said::Gone(_));
        if gone {
            self.early = Early::default();
        }
        let Some(t) = &mut self.task else {
            if let Said::Gone(why) = &said {
                eprintln!("{why}");
            }
            if gone || self.guess.as_ref().is_some_and(|g| about == Some(g.task.asked)) {
                self.on_guess(said, cx);
            }
            return;
        };
        if !gone && about != Some(t.asked) {
            return;
        }
        if t.stopped.is_some() && matches!(said, Said::Plan(_) | Said::Shot(_) | Said::Found(_)) {
            return self.give_up("stopped".into(), cx);
        }
        match &said {
            Said::Step(d) => {
                let what = t.steps.get(t.done.len()).map(|s| diary::steps(std::slice::from_ref(s))).unwrap_or_default();
                diary::note(t.began, &format!("did {what}{}", d.sure.map(|s| format!(", {s} sure")).unwrap_or_default() + &d.was.as_ref().map(|w| format!(", was {w}")).unwrap_or_default()));
            }
            Said::Over(Err(e)) => diary::note(t.began, &format!("didn't work: {e}")),
            Said::Shot(_) => diary::note(t.began, "took a picture"),
            _ => {}
        }
        match (said, t.stage) {
            (Said::Gone(why), _) => self.give_up(why, cx),
            (Said::Plan(steps), Stage::Plan) => self.on_plan(steps, cx),
            (Said::Plan(steps), Stage::Read) => self.on_read(steps, cx),
            (Said::Shot(s), Stage::Look) => self.think(Some(s), cx),
            (Said::Found(place), Stage::Show) => self.on_found(h, place, cx),
            (Said::Step(d), Stage::Act) => {
                let presses = t.steps.get(t.done.len()).is_some_and(hands::presses);
                let seen = std::mem::replace(&mut t.landed, false);
                // with --dry the pointer never goes there, so show it now
                let at = d.at.filter(|_| !seen);
                t.done.push(d);
                if let Some(p) = at.and_then(|at| win32::to_client(h, at)) {
                    self.land(p, presses, cx);
                }
                self.show_step(cx);
            }
            (Said::Over(end), Stage::Act) => self.on_over(end, cx),
            (Said::Over(Err(e)), Stage::Read) => {
                self.consult(format!("Those steps aren't right: {e}. Nothing was done."), Duration::ZERO, cx)
            }
            (Said::Over(Err(e)), Stage::Plan | Stage::Look | Stage::Show) => self.give_up(e, cx),
            _ => {}
        }
    }

    /// What Ocellus made of your words. The AI takes over if that can't be it.
    fn on_plan(&mut self, planned: Vec<Value>, cx: &mut Context<Self>) {
        let Some(t) = &mut self.task else { return };
        let (steps, sure) = fill_in(&t.text, planned, cx);
        let ai = cx.global::<Prefs>().ai();
        if self.hands.dry {
            eprintln!("-> {} {}", Value::Array(steps.clone()), if sure { "" } else { "(not sure)" });
        }
        match ai {
            Some(which) if !sure => self.ask_ai(which, "", cx),
            _ if steps.is_empty() => {
                let more = if ai.is_none() { " For anything longer, choose an AI in Settings." } else { "" };
                self.give_up(format!("I don't know how to do that yet. Try “click Save”, or “open Notepad and type hello”.{more}"), cx)
            }
            _ => {
                t.steps = self.early.rest(steps);
                self.act(Duration::ZERO, cx)
            }
        }
    }

    /// Carry out `Task::steps`.
    fn act(&mut self, wait: Duration, cx: &mut Context<Self>) {
        let Some(t) = &mut self.task else { return };
        t.stage = Stage::Act;
        diary::note(t.began, &format!("steps: {}", diary::steps(&t.steps)));
        t.done.clear();
        t.landed = false;
        t.send_at = Some(Instant::now() + wait);
        if let Some(ai) = &mut t.ai {
            ai.acted = true;
        }
        self.pointer.by_hand = false;
        if t.steps.is_empty() && self.early.going.is_empty() {
            // you said nothing more than what's done already
            return self.finish(cx);
        }
        self.show_step(cx);
        if wait.is_zero() {
            self.send(cx);
        }
    }

    fn on_over(&mut self, end: Result<(), String>, cx: &mut Context<Self>) {
        let Some(t) = &mut self.task else { return };
        let dry = self.hands.dry;
        let report = brain::report(&t.steps, &t.done, &end);
        match (&t.ai, end) {
            // that was you
            (ai, Err(e)) if e == "stopped" || e.contains("moved by hand") => {
                if ai.is_some() {
                    self.untold = Some(format!("The user stopped you before this was finished:\n{report}"));
                }
                self.give_up(e, cx)
            }
            (Some(ai), Ok(())) => {
                let unsure = t.done.iter().any(|d| d.sure.is_some_and(|s| s < brain::SURE));
                let trusted = match ai.speed {
                    0 => false,
                    1 => !unsure,
                    _ => true,
                };
                if dry || ai.answer.done && trusted {
                    return self.finish(cx);
                }
                let check = if ai.answer.done { "\n\nLook at the picture: is everything done?" } else { "" };
                self.consult(format!("{report}{check}"), SETTLE, cx)
            }
            (Some(_), Err(_)) if !dry => self.consult(report, SETTLE, cx),
            (None, Ok(())) => self.finish(cx),
            // it isn't called that, or it's somewhere else: the AI can see that
            (None, Err(e)) if e.starts_with("cannot see") && !dry => match cx.global::<Prefs>().ai() {
                Some(which) => self.ask_ai(which, &format!("\n\nOcellus tried that by itself first:\n{report}"), cx),
                None => self.give_up(e, cx),
            },
            (_, Err(e)) => self.give_up(e, cx),
        }
    }
}

/// The steps of Ocellus with the names and tags that are known here, and
/// whether they can be trusted.
fn fill_in(text: &str, planned: Vec<Value>, cx: &App) -> (Vec<Value>, bool) {
    // just the name of an app or a tag: "helium"
    let only_a_name = planned.is_empty();
    let steps = cx.global::<Memory>().resolve(text, planned);
    let sure = if only_a_name { !steps.is_empty() } else { brain::plain_enough(text, &steps) };
    (steps, sure)
}

// ------------------------------------------------------------------ before you've finished

impl Overlay {
    /// Open what you began with, as far as that's clear. `over`: there's a
    /// pause, or that was all.
    fn open_early(&mut self, text: &str, over: bool, cx: &mut Context<Self>) {
        let p = cx.global::<Prefs>();
        if !p.specs.ocellus_ok() || !matches!(p.ocellus, Install::Ready) || self.early.failed.is_some() || self.pick.is_some() || memory::lesson(text).is_some() {
            return;
        }
        let parts = cx.global::<Memory>().clear_parts(text, over);
        let n = self.early.steps.len();
        // if it turns out that you said something else, leave it at this
        if parts.len() <= n || !parts.starts_with(&self.early.steps) {
            return;
        }
        if let Some(h) = self.hwnd.filter(|_| n == 0) {
            win32::step_aside(h, None);
        }
        for step in &parts[n..] {
            let after = self.early.last();
            match self.hands.open(step, after) {
                Ok(n) => self.early.going.push(n),
                Err(e) => return self.early.failed = Some(e),
            }
            self.early.fresh = true;
            self.early.steps.push(step.clone());
            self.heard.push((Instant::now(), format!("opening {}", Early::names(std::slice::from_ref(step)))));
        }
    }

    /// What you began with is open, or it won't.
    fn on_early(&mut self, cx: &mut Context<Self>) {
        let Some(t) = &mut self.task else { return };
        if t.stopped.is_some() {
            return self.give_up("stopped".into(), cx);
        }
        let (held, answer) = (std::mem::take(&mut t.held), t.answer.take());
        let Some(e) = self.early.failed.clone() else {
            diary::note(t.began, "that's open");
            if t.stage == Stage::Act && t.steps.is_empty() {
                return self.finish(cx);
            }
            if matches!(t.stage, Stage::Look | Stage::Think) {
                self.hud = working("Thinking");
                cx.notify();
            }
            if held {
                self.send(cx);
            }
            if let Some(a) = answer {
                self.on_answer(a, cx);
            }
            return;
        };
        diary::note(t.began, &format!("didn't work: {e}"));
        if e == "stopped" || e.contains("moved by hand") {
            return self.give_up(e, cx);
        }
        let what = Early::names(&self.early.steps);
        self.early = Early::default();
        match t.ai.as_ref().map(|ai| ai.which) {
            Some(which) => {
                if t.stage == Stage::Think && answer.is_none() {
                    self.brain.stop();
                }
                self.ask_ai(which, &format!("\n\nOcellus tried to open {what} already, but: {e}. Nothing else was done yet."), cx);
            }
            // from the start, all of it
            None => {
                t.stage = Stage::Plan;
                self.send(cx);
            }
        }
    }

    /// You're quiet for a moment after this. If the AI will have to think
    /// about it, that can start now.
    fn guess(&mut self, text: String, cx: &mut Context<Self>) {
        if self.guess.as_ref().is_some_and(|g| g.is(&text)) {
            return;
        }
        self.drop_guess();
        let p = cx.global::<Prefs>();
        let ready = p.ai().is_some() && p.specs.ocellus_ok() && matches!(p.ocellus, Install::Ready);
        if ready && self.task.is_none() && self.guesses < GUESSES && brain::whole(&text) && memory::lesson(&text).is_none()
            && let Ok(asked) = self.hands.plan(&text)
        {
            self.guess = Some(Guess { task: Task { asked, ..Task::new(text, true) }, steps: None, answer: None });
        }
    }

    /// You went on, or took it back.
    fn drop_guess(&mut self) {
        let Some(g) = self.guess.take() else { return };
        self.heard.push((Instant::now(), "that wasn't all".into()));
        if g.task.stage == Stage::Think {
            if g.answer.is_none() {
                self.brain.stop();
            }
            self.untold = Some(TOO_EARLY.into());
        }
    }

    /// What Ocellus says while you're still talking.
    fn on_guess(&mut self, said: Said, cx: &mut Context<Self>) {
        let Some(mut g) = self.guess.take() else { return };
        let Some(which) = cx.global::<Prefs>().ai() else { return };
        let shot = match said {
            Said::Plan(_) | Said::Found(None) if matches!(g.task.stage, Stage::Plan | Stage::Show) => {
                let mut why = String::new();
                if let Said::Plan(steps) = said {
                    let (filled, sure) = fill_in(&g.task.text, steps.clone(), cx);
                    if sure {
                        // Ocellus does this by itself, if the first thing is there
                        g.steps = Some(steps);
                        let rest = self.early.rest(filled);
                        let what = rest.first().filter(|s| hands::presses(s)).and_then(|s| s["what"].as_str()).filter(|w| !w.contains(','));
                        if let Some(Ok(n)) = what.map(|w| self.hands.find(w)) {
                            (g.task.stage, g.task.asked) = (Stage::Show, n);
                            g.task.steps = rest;
                        }
                        self.guess = Some(g);
                        return;
                    }
                } else {
                    g.steps = None;
                    let what = std::mem::take(&mut g.task.steps);
                    why = format!("\n\nOcellus can't see “{}” on the screen, so nothing was clicked yet.", what[0]["what"].as_str().unwrap_or_default().replace('"', ""));
                }
                self.guesses += 1;
                self.heard.push((Instant::now(), if why.is_empty() { "this is for the AI" } else { "that isn't on the screen, so it's for the AI" }.into()));
                let news = self.question(&mut g.task, which, &why, false, cx);
                if let Some(ai) = &mut g.task.ai {
                    (ai.news, ai.rounds) = (news, 1);
                }
                if cx.global::<Prefs>().share_screenshots {
                    g.task.stage = Stage::Look;
                    if let Ok(n) = self.hands.shot() {
                        g.task.asked = n;
                        self.guess = Some(g);
                    }
                    return;
                }
                None
            }
            Said::Shot(s) if g.task.stage == Stage::Look => Some(s),
            Said::Over(Err(_)) | Said::Gone(_) => return,
            _ => return self.guess = Some(g),
        };
        self.put(&mut g.task, shot, cx);
        self.guess = Some(g);
    }

    /// That was all you said, so the guess is the task now.
    fn go_on_with(&mut self, g: Guess, task: Task, cx: &mut Context<Self>) {
        let how_far = match (g.task.stage, &g.answer) {
            _ if g.steps.is_some() => "the steps are clear",
            (_, Some(_)) => "the AI has answered",
            (Stage::Think, _) => "the AI is thinking",
            _ => "not asked yet",
        };
        diary::note(task.began, &format!("started {:.2} s ago, {how_far}", g.task.began.elapsed().as_secs_f32()));
        let asked = g.task.ai.is_some();
        self.task = Some(Task { began: task.began, text: task.text, ..g.task });
        if asked {
            self.hud = working("Thinking");
            self.go_ahead(cx);
        }
        if let Some(s) = g.steps {
            self.on_plan(s, cx);
        }
        if let Some(a) = g.answer {
            self.on_answer(a, cx);
        }
        cx.notify();
    }
}

// ------------------------------------------------------------------ the AI

impl Overlay {
    /// From here on the AI plans.
    fn ask_ai(&mut self, which: prefs::Subscription, so_far: &str, cx: &mut Context<Self>) {
        let Some(mut t) = self.task.take() else { return };
        let news = self.question(&mut t, which, so_far, !so_far.is_empty(), cx);
        self.task = Some(t);
        self.consult(news, Duration::ZERO, cx);
    }

    /// What the AI is asked first. `tried`: Ocellus has tried the beginning.
    fn question(&mut self, t: &mut Task, which: prefs::Subscription, so_far: &str, tried: bool, cx: &App) -> String {
        let speed = cx.global::<Prefs>().speed;
        let before = self.untold.take().map(|u| format!("{u}\n\n")).unwrap_or_default();
        let how = if t.spoken { " (spoken, so a word may be misheard)" } else { "" };
        let mut news = format!("{before}The user says{how}: {}{so_far}", t.text);
        t.tried = tried;
        if !tried {
            let parts = cx.global::<Memory>().clear_parts(&t.text, true);
            let steps = if parts.starts_with(&self.early.steps) { &parts } else { &self.early.steps };
            if let Some(last) = steps.last() {
                let last = Early::names(std::slice::from_ref(last));
                news += &format!(
                    "\n\nOcellus opens {} already, so leave that out: {last} is in front when your steps begin. The picture may be from just before that.",
                    Early::names(steps)
                );
            }
        }
        let answer = Answer::default();
        t.ai = Some(Planner { which, speed, rounds: 0, news: String::new(), seen: None, answer, acted: false });
        news
    }

    /// Open what you began with, if that isn't done yet. The AI thinks meanwhile.
    fn go_ahead(&mut self, cx: &mut Context<Self>) {
        let Some(t) = &self.task else { return };
        if t.tried || t.ai.as_ref().is_none_or(|ai| ai.rounds > 1) {
            return;
        }
        let (text, began, n) = (t.text.clone(), t.began, self.early.steps.len());
        self.open_early(&text, true, cx);
        if self.early.steps.len() > n {
            diary::note(began, &format!("meanwhile: {}", diary::steps(&self.early.steps[n..])));
        }
        if let Some(s) = self.early.steps.last().filter(|_| !self.early.going.is_empty()) {
            self.hud = working(hands::label(s));
            cx.notify();
        }
    }

    /// Tell the AI what's new, with a picture of the screen.
    fn consult(&mut self, news: String, wait: Duration, cx: &mut Context<Self>) {
        let share = cx.global::<Prefs>().share_screenshots;
        let Some(t) = &mut self.task else { return };
        let Some(ai) = &mut t.ai else { return };
        ai.rounds += 1;
        ai.news = news;
        ai.seen = None;
        if ai.rounds > ROUNDS {
            return self.give_up(format!("This takes too long: the AI tried {ROUNDS} times."), cx);
        }
        self.hud = working("Thinking");
        cx.notify();
        if share {
            t.stage = Stage::Look;
            t.send_at = Some(Instant::now() + wait);
        } else {
            self.think(None, cx);
        }
    }

    fn think(&mut self, shot: Option<Shot>, cx: &mut Context<Self>) {
        let Some(mut t) = self.task.take() else { return };
        self.put(&mut t, shot, cx);
        diary::note(t.began, "asked the AI");
        self.task = Some(t);
        self.go_ahead(cx);
    }

    /// Send `Planner::news` to the AI.
    fn put(&mut self, t: &mut Task, shot: Option<Shot>, cx: &App) {
        let first = {
            let known = cx.global::<Memory>().briefing();
            let own = brain::instructions().map(|t| format!("What the user wants you to know or do every time:\n{t}"));
            [Some(format!("It is {}.", win32::now())), Some(known), own].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>()
        };
        let Some(ai) = &mut t.ai else { return };
        t.stage = Stage::Think;
        let mut text = std::mem::take(&mut ai.news);
        let picture = match shot {
            Some(s) => {
                let [_, _, w, h] = s.screen;
                text += &format!("\n\nThe picture is the screen now, {w}x{h}");
                if s.scale > 1. {
                    text += &format!("; the picture itself is {:.0}x{:.0}", w as f32 / s.scale, h as f32 / s.scale);
                }
                text.push('.');
                ai.seen = Some((s.screen, s.scale));
                Some(s.jpeg)
            }
            None => {
                text += "\n\nThere's no picture, because the user keeps the screen private. Use names, not positions.";
                None
            }
        };
        self.brain.ask(ai.which, ai.speed, Turn { text, first: first.join("\n\n"), picture });
    }

    fn on_answer(&mut self, answer: Result<Answer, String>, cx: &mut Context<Self>) {
        let Some(t) = self.task.as_mut().filter(|t| t.stage == Stage::Think) else { return };
        if !self.early.going.is_empty() {
            diary::note(t.began, "the AI is ready too");
            return t.answer = Some(answer);
        }
        let Some(ai) = &mut t.ai else { return };
        let answer = match answer {
            Ok(a) => a,
            Err(e) => {
                // signed out, maybe
                cx.defer(brain::look);
                return self.give_up(e, cx);
            }
        };
        ai.answer = answer.clone();
        let more = [(answer.done, "done after this"), (answer.ask.is_some(), "asks you first"), (answer.show.is_some(), "shows something"), (answer.say.is_some(), "says something")];
        let more: Vec<&str> = more.iter().filter(|m| m.0).map(|m| m.1).collect();
        diary::note(t.began, &format!("the AI answered: {} steps {}", answer.steps.len(), more.join(", ")));
        let mut sent = Ok(0);
        if !answer.steps.is_empty() {
            t.stage = Stage::Read;
            let mut steps = answer.steps;
            if let Some((screen, scale)) = ai.seen {
                brain::to_desktop(&mut steps, screen, scale);
            }
            sent = self.hands.read(&steps);
        } else if let Some(what) = &answer.show {
            t.stage = Stage::Show;
            sent = self.hands.find(what);
        } else if answer.done || answer.say.is_some() {
            self.finish(cx);
        } else {
            sent = Err("The AI didn't know what to do.".into());
        }
        if let (Some(t), Ok(n)) = (&mut self.task, &sent) {
            t.asked = *n;
        }
        if let Some(say) = answer.say {
            self.tell(say);
        }
        if let Err(e) = sent {
            self.give_up(e, cx);
        }
        cx.notify();
    }

    /// The steps of the AI, as Ocellus understands them.
    fn on_read(&mut self, steps: Vec<Value>, cx: &mut Context<Self>) {
        let Some(t) = &mut self.task else { return };
        t.steps = cx.global::<Memory>().resolve_planned(steps);
        let asked = t.ai.as_ref().and_then(|ai| ai.answer.ask.clone());
        let Some(ask) = asked.or_else(|| brain::forgot_to_ask(&t.steps, &t.text)) else {
            return self.act(Duration::ZERO, cx);
        };
        t.stage = Stage::Ask;
        // the steps may have opened something else by now
        self.front = win32::front_app().or(self.front);
        self.dismiss(TASK_NOTE);
        self.hide_cursor(Instant::now());
        self.hud = working("Waiting for you");
        let (title, body, approve) = (ask.title.into(), ask.why.into(), ask.yes.into());
        self.show_approval(Approval { title, body, approve, on_approve_note: None }, cx);
    }

    /// You answered the question under the tab.
    pub(super) fn on_approval(&mut self, yes: bool, cx: &mut Context<Self>) {
        let Some(a) = self.close_approval() else { return };
        cx.notify();
        if self.task.as_ref().is_some_and(|t| t.stage == Stage::Ask) {
            self.get_out_of_the_way();
            if yes {
                self.act(Duration::from_millis(80), cx)
            } else {
                self.untold = Some(format!("The user said no to “{}”, so that wasn't done.", a.title));
                self.let_go();
                self.hud = FIELD;
            }
            return;
        }
        // one of the previews
        if let Some(t) = a.on_approve_note.filter(|_| yes) {
            self.push_note(0, STAGE_W / 2. - 120., 150., NoteStyle::White, t, 360.);
        }
        if let Hud::Chip { .. } = self.hud {
            self.hud = FIELD;
        }
    }

    /// Draw a circle around the thing the AI points out.
    fn on_found(&mut self, h: Hwnd, place: Option<[i32; 4]>, cx: &mut Context<Self>) {
        let Some(ai) = self.task.as_ref().and_then(|t| t.ai.as_ref()) else { return };
        let what = ai.answer.show.clone().unwrap_or_default();
        let corners = place.and_then(|[x0, y0, x1, y1]| Some((win32::to_client(h, (x0, y0))?, win32::to_client(h, (x1, y1))?)));
        let Some((a, b)) = corners else {
            return self.consult(format!("Ocellus can't find “{what}” on the screen, so nothing was shown."), Duration::ZERO, cx);
        };
        let ((x0, y0), (x1, y1)) = (self.on_stage(a), self.on_stage(b));
        let (w, h) = (x1 - x0, y1 - y0);
        let kind = if w > 260. || h > 160. || w > 5. * h {
            InkKind::Box { x: x0 - 7., y: y0 - 7., w: w + 14., h: h + 14. }
        } else {
            // a circle around a box has to be wider than the box
            InkKind::Loop { cx: x0 + w / 2., cy: y0 + h / 2., rx: w * 0.62 + 10., ry: h * 0.62 + 10. }
        };
        self.finish(cx);
        self.push_ink(kind, INK_COBALT, 0.6, false);
        if let Some(i) = self.inks.last_mut() {
            i.until = Some(Instant::now() + Duration::from_secs(12));
        }
    }
}

// ------------------------------------------------------------------ the end of it

impl Overlay {
    /// The task is over, however it ended.
    fn let_go(&mut self) -> Option<Task> {
        let t = self.task.take()?;
        if t.stage == Stage::Think {
            self.brain.stop();
        }
        self.early = Early::default();
        self.close_approval();
        self.set_unseen(false);
        self.t0 = Instant::now();
        self.at(0.7, Cmd::HideCursor);
        Some(t)
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        let opened = !self.early.steps.is_empty();
        let Some(t) = self.let_go() else { return };
        diary::note(t.began, "done");
        self.hud = FIELD;
        if opened || t.ai.is_none_or(|ai| ai.acted) {
            self.hud = Hud::Chip { label: DONE.into(), working: false };
            self.at(0.9, Cmd::Hud(FIELD));
        }
        cx.notify();
    }

    fn give_up(&mut self, why: String, cx: &mut Context<Self>) {
        let Some(t) = self.let_go() else { return };
        diary::note(t.began, &format!("gave up: {why}"));
        self.hud = FIELD;
        if t.ai.is_some() && why == "stopped" && self.untold.is_none() {
            self.untold = Some("The user stopped you before that was finished.".into());
        }
        // keep the words, so they can be changed and sent again; selected, so
        // that typing something new replaces them
        self.input.update(cx, |i, cx| {
            i.set_text(t.text, cx);
            i.mark_all(cx)
        });
        let of = if t.ai.is_some() { 0 } else { t.steps.len() };
        self.task_note(hands::explain(&why, t.done.len(), of));
        cx.notify();
    }

    pub(super) fn dismiss(&mut self, key: u32) {
        for n in self.notes.iter_mut().filter(|n| n.key == key) {
            n.gone.get_or_insert(Instant::now());
        }
    }

    /// A note right under the tab that leaves by itself.
    pub(super) fn task_note(&mut self, text: String) {
        self.note_for(text, 8.);
    }

    /// Something the AI says: it stays until you've had the time to read it.
    fn tell(&mut self, text: String) {
        let long = text.chars().count() as f32 / 12.;
        self.note_for(text, long.max(10.));
        // it has kept you waiting already
        if let Some(n) = self.notes.last_mut() {
            n.cps = 90.;
        }
    }

    fn note_for(&mut self, text: String, secs: f32) {
        const MOST: f32 = 440.;
        let wide = (text.chars().count() as f32 * 8.6 + 40.).min(MOST);
        let x = (self.tab_x - wide / 2.).max(12.) - self.stage.0;
        let y = self.overhang + TAB_H + 14. - self.stage.1;
        self.dismiss(TASK_NOTE);
        self.push_note(TASK_NOTE, x, y, NoteStyle::White, text, MOST);
        if let Some(n) = self.notes.last_mut() {
            n.until = Some(Instant::now() + Duration::from_secs_f32(secs));
        }
    }

    /// Go back to the nub once a command is over, if that's how you keep the
    /// tab: after an answer has been written, or when the note about what went
    /// wrong has left, because your words are still in the field until then.
    /// Called from `poll`.
    pub(super) fn tuck_again(&mut self, cx: &mut Context<Self>) {
        let busy = self.task.is_some() || self.pick.is_some() || self.ears.listening() || self.approval.is_some();
        let on_tab = self.hovered.is_some_and(|r| !matches!(r, RegionId::Note(_)));
        if !self.mini || !self.used || busy || on_tab || self.hud != FIELD {
            return;
        }
        let now = Instant::now();
        let words = !self.input.read(cx).text().is_empty();
        let note = self.notes.iter().find(|n| n.key == TASK_NOTE && n.gone.is_none());
        if note.is_some_and(|n| words || !n.read_at(now)) {
            return;
        }
        self.used = false;
        self.hud = Hud::Mini;
        cx.notify();
    }

    /// Take down what has been up for long enough; called from `poll`.
    pub(super) fn expire(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let hovered = self.hovered;
        let notes = self.notes.iter_mut().filter(|n| hovered != Some(RegionId::Note(n.id))).map(|n| (n.until, &mut n.gone));
        for (until, gone) in notes.chain(self.inks.iter_mut().map(|i| (i.until, &mut i.gone))) {
            if gone.is_none() && until.is_some_and(|t| t <= now) {
                *gone = Some(now);
                cx.notify();
            }
        }
    }
}

// ------------------------------------------------------------------ tagging

impl Overlay {
    /// Wait for the click on the thing to tag. The overlay catches it, so the
    /// app underneath doesn't get it.
    pub(super) fn follow_pick(&mut self, h: Hwnd, cx: &mut Context<Self>) {
        let on_tab = self.hovered.is_some();
        let Some(p) = &mut self.pick else { return };
        let pressed = win32::mouse_down();
        match (p.at, p.up) {
            _ if win32::escape_down() || p.since.elapsed() > Duration::from_secs(40) => {
                self.end_pick(Err("No tag made.".into()), cx);
            }
            (None, _) if !pressed => p.armed = true,
            (None, _) if p.armed && !on_tab => p.at = win32::cursor(),
            (Some(_), None) if !pressed => {
                // out of the way, so Ocellus can look at what's underneath
                p.up = Some((Instant::now(), false));
                win32::set_click_through(h, true);
                self.click_through = true;
                win32::step_aside(h, self.front);
                self.hud = working("Looking");
                cx.notify();
            }
            (Some(at), Some((t, false))) if t.elapsed() > Duration::from_millis(150) => {
                p.up = Some((t, true));
                let say = p.say.clone();
                if let Err(e) = self.hands.tag(&say, at) {
                    self.end_pick(Err(e), cx);
                }
            }
            _ => {}
        }
    }

    fn end_pick(&mut self, end: Result<Value, String>, cx: &mut Context<Self>) {
        let Some(p) = self.pick.take() else { return };
        self.set_unseen(false);
        self.hud = FIELD;
        let note = match end {
            Ok(tag) => {
                // show which thing that was
                let at = tag["at"][0].as_i64().zip(tag["at"][1].as_i64()).map(|(x, y)| (x as i32, y as i32));
                if let Some(at) = at.or(p.at).and_then(|at| win32::to_client(self.hwnd?, at)) {
                    self.land(at, true, cx);
                }
                cx.update_global::<Memory, _>(|m, _| m.tag(tag)).unwrap_or_else(|e| e)
            }
            Err(e) => hands::explain(&e, 0, 1),
        };
        self.task_note(note);
        self.t0 = Instant::now();
        self.at(1.8, Cmd::HideCursor);
        cx.notify();
    }
}

// ------------------------------------------------------------------ showing it

impl Overlay {
    /// The tab says what the current step is.
    fn show_step(&mut self, cx: &mut Context<Self>) {
        if let Some(step) = self.task.as_ref().and_then(|t| t.steps.get(t.done.len())) {
            self.hud = working(hands::label(step));
            cx.notify();
        }
    }

    /// Ocellus jumps straight to a place and clicks. Our cursor flies after
    /// it, so you can see where that was.
    pub(super) fn follow_pointer(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        let acting = self.task.as_ref().filter(|t| t.stage == Stage::Act);
        let step = acting.and_then(|t| t.steps.get(t.done.len()));
        let (slides, presses) = (step.is_some_and(hands::slides), step.is_some_and(hands::presses));
        let places = step.is_some_and(hands::points);
        let moved = self.pointer.track(at, slides);
        let Some(t) = &mut self.task else { return };
        if !moved || !places || self.pointer.by_hand {
            return;
        }
        if !t.landed {
            t.landed = true;
            self.land(at, presses, cx);
        } else if slides {
            self.cursor_move = None;
            self.cursor_pos = Some(self.on_stage(at));
            cx.notify();
        }
    }

    /// What was pointed out has been found once the mouse gets there.
    pub(super) fn wipe(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        let (now, at) = (Instant::now(), self.on_stage(at));
        for i in self.inks.iter_mut().filter(|i| i.until.is_some() && i.gone.is_none()) {
            if i.touched(at, now) {
                i.gone = Some(now);
                cx.notify();
            }
        }
    }

    /// From physical pixels in the window to where the cursor is drawn.
    fn on_stage(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x / self.scale - self.stage.0, y / self.scale - self.stage.1)
    }

    fn land(&mut self, at: (f32, f32), press: bool, cx: &mut Context<Self>) {
        let (now, to) = (Instant::now(), self.on_stage(at));
        if self.cursor_pos.is_none() {
            let (x, y) = self.hud_bottom_center();
            self.cursor_pos = Some((x - self.stage.0, y - self.stage.1));
            self.cursor_shown_at = now;
        }
        self.schedule.clear();
        self.t0 = now;
        self.apply(Cmd::CursorTo(to, 0.2), now, cx);
        if press {
            self.at(0.2, Cmd::Click);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_mouse_wipes_a_circle_away() {
        let born = Instant::now();
        let at = |secs: f32| born + Duration::from_secs_f32(secs);
        let ink = |kind| Ink {
            kind,
            color: white(),
            width: 4.5,
            born,
            dur: 0.6,
            dashed: false,
            seed: 0.,
            recolored: None,
            until: None,
            gone: None,
            mouse: None,
        };
        let circle = || ink(InkKind::Loop { cx: 100., cy: 100., rx: 60., ry: 30. });
        let mut i = circle();
        assert!(!i.touched((300., 100.), at(0.3)));
        assert!(!i.touched((150., 125.), at(1.))); // in a corner, next to the curve
        assert!(i.touched((140., 100.), at(1.1)));
        // not while it's being drawn, and not for a mouse that was there already
        let mut i = circle();
        for t in [0.2, 0.5, 0.7, 5.] {
            assert!(!i.touched((100., 100.), at(t)));
        }
        assert!(!i.touched((105., 102.), at(5.1)));
        assert!(i.touched((115., 102.), at(5.2)));
        // or it left and came back
        let mut i = circle();
        assert!(!i.touched((100., 100.), at(0.5)));
        assert!(!i.touched((300., 100.), at(1.)));
        assert!(i.touched((101., 100.), at(1.1)));
        let mut b = ink(InkKind::Box { x: 10., y: 10., w: 300., h: 40. });
        assert!(!b.touched((400., 30.), at(1.)));
        assert!(b.touched((200., 30.), at(1.1)));
    }

    #[test]
    fn leaves_out_the_uhs() {
        assert_eq!(command(" Uh, open henium browser and uh search for um... cookies. "), "open henium browser and search for cookies");
        assert_eq!(command("Open the ER page"), "Open the ER page");
        assert_eq!(command("Uh."), "");
    }

    #[test]
    fn leaves_out_what_is_open() {
        let app = |id: &str| json!({"do": "open", "app": id, "id": id, "exe": "", "look": ""});
        let (site, find) = (|a: &str| json!({"do": "open", "site": a}), json!({"do": "click", "what": "the newest one"}));
        let mut e = Early { steps: vec![app("Helium"), site("github.com")], fresh: true, ..Early::default() };
        assert_eq!(e.rest(vec![app("Helium"), site("https://www.github.com/"), find.clone()]), [find.clone()]);
        assert!(e.rest(vec![app("Helium"), site("github.com")]).is_empty());
        // it was something else after all
        let other = vec![app("Zen"), site("github.com"), find.clone()];
        assert_eq!(e.rest(other.clone()), other);
        assert_eq!(e.rest(vec![app("Helium")]).len(), 1);
        assert_eq!(Early::names(&e.steps), "Helium and github.com");
        assert_eq!((e.last(), e.last()), (Some(site("github.com")), None));
    }

    #[test]
    fn tells_a_hand_from_a_jump() {
        let mut p = Pointer::default();
        let rest = |p: &mut Pointer| (0..5).for_each(|_| assert!(!p.track(p.at, false)));
        rest(&mut p);
        // Ocellus: one jump, then still
        assert!(p.track((600., 400.), false));
        rest(&mut p);
        assert!(p.track((610., 20.), false));
        rest(&mut p);
        assert!(!p.by_hand);
        // a drag slides, but that's Ocellus too
        (1..=12).for_each(|i| assert!(p.track((610. + 20. * i as f32, 20.), true)));
        assert!(!p.by_hand);
        rest(&mut p);
        // a hand: on its way for several looks in a row, and it stays a hand
        // while it rests on the stop button
        (1..=6).for_each(|i| assert!(p.track((850. - 15. * i as f32, 20.), false)));
        assert!(p.by_hand);
        rest(&mut p);
        assert!(p.by_hand);
        // until Ocellus jumps away
        assert!(p.track((100., 700.), false));
        assert!(!p.by_hand);
    }
}
