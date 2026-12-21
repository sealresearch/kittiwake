//! Kittiwake: control your Windows PC by talking or typing. A cobalt tab
//! hangs from the top edge of the screen. What you type or say there
//! (`ears.rs`), Ocellus does (`hands.rs`), and the AI you linked plans what
//! takes more than a direct command (`brain.rs`). The icon next to the clock
//! (`tray.rs`) leads to settings and memory, and quits.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod assets;
mod brain;
mod diary;
mod ears;
mod fetch;
mod hands;
mod launcher;
mod memory;
mod mic;
mod mock_app;
mod motion;
mod overlay;
mod prefs;
mod remembered;
mod settings;
mod setup;
mod specs;
mod text_input;
mod theme;
mod tray;
mod widgets;
mod win32;

use gpui::{
    App, AppContext, Bounds, Entity, Global, KeyBinding, QuitMode, TitlebarOptions,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, point, px, size,
};

use crate::{
    assets::Assets, fetch::Install, launcher::Launcher, memory::Memory, overlay::Overlay, prefs::Prefs, remembered::Remembered,
    settings::Settings, setup::Setup, specs::Specs, theme::APP_NAME,
};

#[derive(Default)]
struct OpenWindows {
    setup: Option<WindowHandle<Setup>>,
    settings: Option<WindowHandle<Settings>>,
    memory: Option<WindowHandle<Remembered>>,
    overlay: Option<Entity<Overlay>>,
}

impl Global for OpenWindows {}

fn main() {
    // one Kittiwake at a time: starting it again shows the settings
    if tray::poke_running() {
        return;
    }
    gpui_platform::application()
        .with_assets(Assets::new())
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx: &mut App| {
            text_input::bind_keys(cx);
            cx.bind_keys([KeyBinding::new("ctrl-d", overlay::ToggleVoice, Some("Overlay"))]);
            let known = Prefs::load(Specs::detect(), cx);
            let mut memory = Memory::load();
            memory.refresh();
            cx.set_global(memory);
            cx.set_global(OpenWindows::default());

            // Dev flags for previewing states without clicking through:
            //   --controls (a window with a button for every state and demo)
            //   --setup  --no-setup  --ocellus-ready  --settings  --memory  --menu <id>
            //   --say <command>  --hear <recording.wav>
            //   --dry (find things, touch nothing)
            //   --filmable (stay visible in screen recordings while working)
            //   --demo teach|doit|cursor|tab  --pieces
            //   --hud bar|bar-working|listening|working|task|mini|hidden
            let args: Vec<String> = std::env::args().collect();
            let flag = |name: &str| args.iter().any(|a| a == name);
            let value = |name: &str| args.iter().skip_while(|a| *a != name).nth(1).cloned();
            let controls = flag("--controls");
            let settings = flag("--settings");
            let memory = flag("--memory");
            let pieces = flag("--pieces");
            let demo = value("--demo");
            let hud = value("--hud");
            let say = value("--say");
            let hear = value("--hear");
            let dry = flag("--dry");
            let filmable = flag("--filmable");
            if flag("--ocellus-ready") || hands::installed() {
                cx.global_mut::<Prefs>().ocellus = Install::Ready;
            }
            if ears::installed() {
                cx.global_mut::<Prefs>().cheep = Install::Ready;
            }
            // setup is for the first time, or when something is missing
            let set_up = known && cx.global::<Prefs>().ocellus == Install::Ready;
            let skip_setup = flag("--no-setup") || set_up && !flag("--setup");
            brain::look(cx);
            watch_tray(cx);
            open_overlay(cx, move |overlay, cx| {
                cx.global_mut::<OpenWindows>().overlay = Some(overlay.clone());
                if controls {
                    open_launcher(overlay.clone(), cx);
                }
                if skip_setup {
                    drop_in_overlay(cx);
                } else {
                    open_setup(cx);
                }
                if settings {
                    open_settings(cx);
                }
                if memory {
                    open_memory(cx);
                }
                overlay.update(cx, |o, cx| {
                    o.filmable = filmable;
                    if dry {
                        o.set_dry();
                    }
                    if let Some(text) = say {
                        o.say(text, 1.5, cx);
                    }
                    if let Some(file) = hear {
                        o.hear(file.into(), 1.5, cx);
                    }
                    match hud.as_deref() {
                        Some("bar") => o.set_hud(overlay::Hud::Bar { working: false }, cx),
                        Some("bar-working") => o.set_hud(overlay::Hud::Bar { working: true }, cx),
                        Some("listening") => o.set_hud(overlay::Hud::Listen, cx),
                        Some("working") => o.set_hud(overlay::Hud::Chip { label: "Working".into(), working: true }, cx),
                        Some("task") => o.set_hud(overlay::Hud::Chip { label: "Renaming 24 photos".into(), working: true }, cx),
                        Some("mini") => o.set_hud(overlay::Hud::Mini, cx),
                        Some("hidden") => o.set_hud(overlay::Hud::Hidden, cx),
                        _ => {}
                    }
                    if pieces {
                        o.set_voice_tip(false, cx);
                        o.set_backdrop(true, cx);
                        for s in [overlay::NoteStyle::White, overlay::NoteStyle::Black, overlay::NoteStyle::RedOnBlack] {
                            o.add_note(s, cx);
                        }
                        o.add_ink(overlay::InkKind::Arrow { from: (420., 300.), to: (300., 220.), bend: -30. }, theme::INK_COBALT, cx);
                        o.add_ink(overlay::InkKind::Box { x: 560., y: 180., w: 200., h: 110. }, theme::INK_COBALT, cx);
                        o.show_approval(Overlay::safety_card(), cx);
                    }
                    match demo.as_deref() {
                        Some("teach") => o.play_teach(cx),
                        Some("doit") => o.play_do_it(cx),
                        Some("tab") => o.play_tab(cx),
                        Some("cursor") => {
                            o.set_backdrop(true, cx);
                            o.play_cursor_tour(cx)
                        }
                        _ => {}
                    }
                });
            });
        });
}

/// The icon next to the clock, and what you pick in its menu.
fn watch_tray(cx: &mut App) {
    let tray = tray::Tray::new();
    cx.on_app_quit(|_| {
        tray::remove();
        async {}
    })
    .detach();
    cx.spawn(async move |cx| {
        'watch: loop {
            cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
            for pick in tray.picks() {
                cx.update(|cx| match pick {
                    tray::Pick::Settings => open_settings(cx),
                    tray::Pick::Memory => open_memory(cx),
                    tray::Pick::Quit => cx.quit(),
                });
                if pick == tray::Pick::Quit {
                    break 'watch;
                }
            }
        }
    })
    .detach();
}

fn open_overlay(cx: &mut App, then: impl FnOnce(gpui::Entity<Overlay>, &mut App) + 'static) {
    let Some(display) = cx.primary_display() else {
        eprintln!("no display");
        cx.quit();
        return;
    };
    let b = display.bounds();
    // One pixel short of full height so Windows doesn't treat it as a
    // full-screen app (which would hide the taskbar).
    let bounds = Bounds::new(b.origin, size(b.size.width, b.size.height - px(1.)));
    let task = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id: Some(display.id()),
            window_background: WindowBackgroundAppearance::Transparent,
            inactive_frame_interval: None,
            app_id: Some("kittiwake.overlay".into()),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| Overlay::new(window, cx)),
    );
    cx.spawn(async move |cx| {
        if let Ok(handle) = task.await {
            if let Ok(entity) = handle.entity(cx) {
                cx.update(|cx| then(entity, cx));
            }
        }
    })
    .detach();
}

fn open_launcher(overlay: gpui::Entity<Overlay>, cx: &mut App) {
    let display = cx.primary_display();
    let origin = display
        .map(|d| {
            let v = d.visible_bounds();
            point(v.origin.x + v.size.width - px(420.), v.origin.y + v.size.height - px(740.))
        })
        .unwrap_or(point(px(40.), px(40.)));
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size(px(390.), px(700.))))),
            titlebar: Some(TitlebarOptions {
                title: Some(format!("{APP_NAME} developer controls").into()),
                ..Default::default()
            }),
            app_id: Some("kittiwake.launcher".into()),
            ..Default::default()
        },
        move |window, cx| {
            window.on_window_should_close(cx, |_, cx| {
                cx.quit();
                true
            });
            cx.new(|cx| Launcher::new(overlay, cx))
        },
    )
    .detach();
}

/// Slide the tab in from the top of the screen (once, after setup).
pub fn drop_in_overlay(cx: &mut App) {
    // from now on it starts without setup
    cx.global::<Prefs>().save();
    if let Some(o) = cx.global::<OpenWindows>().overlay.clone() {
        o.update(cx, |o, cx| o.drop_in(cx));
    }
}

pub fn open_setup(cx: &mut App) {
    if let Some(h) = cx.global::<OpenWindows>().setup {
        if h.update(cx, |_, window, _| window.activate_window()).is_ok() {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(setup::WIDTH), px(setup::HEIGHT)), cx);
    let task = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("kittiwake.setup".into()),
            ..Default::default()
        },
        |window, cx| {
            window.on_window_should_close(cx, |_, cx| {
                drop_in_overlay(cx);
                true
            });
            cx.new(|cx| Setup::new(window, cx))
        },
    );
    cx.spawn(async move |cx| {
        if let Ok(h) = task.await {
            cx.update(|cx| cx.global_mut::<OpenWindows>().setup = Some(h));
        }
    })
    .detach();
}

pub fn open_settings(cx: &mut App) {
    if let Some(h) = cx.global::<OpenWindows>().settings {
        if h.update(cx, |_, window, _| window.activate_window()).is_ok() {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(settings::WIDTH), px(settings::HEIGHT)), cx);
    let task = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("kittiwake.settings".into()),
            ..Default::default()
        },
        |window, cx| cx.new(|cx| Settings::new(window, cx)),
    );
    cx.spawn(async move |cx| {
        if let Ok(h) = task.await {
            cx.update(|cx| cx.global_mut::<OpenWindows>().settings = Some(h));
        }
    })
    .detach();
}

pub fn open_memory(cx: &mut App) {
    if let Some(h) = cx.global::<OpenWindows>().memory {
        if h.update(cx, |_, window, _| window.activate_window()).is_ok() {
            return;
        }
    }
    let bounds = Bounds::centered(None, size(px(remembered::WIDTH), px(remembered::HEIGHT)), cx);
    let task = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("kittiwake.memory".into()),
            ..Default::default()
        },
        |_, cx| cx.new(Remembered::new),
    );
    cx.spawn(async move |cx| {
        if let Ok(h) = task.await {
            cx.update(|cx| cx.global_mut::<OpenWindows>().memory = Some(h));
        }
    })
    .detach();
}
