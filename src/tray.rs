//! The icon next to the clock: the way to settings, memory and quitting.
//! Left-click opens settings, right-click shows a menu. Its window lives on a
//! thread of its own, like the shortcut's, and hands what you pick to the app.

use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Settings,
    Memory,
    Quit,
}

pub struct Tray {
    picks: Receiver<Pick>,
}

impl Tray {
    pub fn new() -> Self {
        let (tx, picks): (Sender<Pick>, _) = channel();
        #[cfg(target_os = "windows")]
        std::thread::spawn(move || imp::run(tx));
        #[cfg(not(target_os = "windows"))]
        drop(tx);
        Self { picks }
    }

    pub fn picks(&self) -> Vec<Pick> {
        self.picks.try_iter().collect()
    }
}

/// When Kittiwake already runs, ask it to show its settings. True if it did.
#[cfg(target_os = "windows")]
pub fn poke_running() -> bool {
    imp::poke_running()
}

#[cfg(not(target_os = "windows"))]
pub fn poke_running() -> bool {
    false
}

/// Take the icon away, or it stays until the mouse passes over it.
pub fn remove() {
    #[cfg(target_os = "windows")]
    imp::remove();
}

#[cfg(target_os = "windows")]
mod imp {
    use std::{
        cell::{Cell, RefCell},
        sync::{
            atomic::{AtomicIsize, Ordering::Relaxed},
            mpsc::Sender,
        },
    };

    use windows::{
        Win32::{
            Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::{
                Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW},
                WindowsAndMessaging::*,
            },
        },
        core::{PCWSTR, w},
    };

    use super::Pick;

    const CLASS: PCWSTR = w!("KittiwakeTray");
    const TITLE: PCWSTR = w!("Kittiwake");
    /// What Windows sends when something happens to the icon.
    const ICON_EVENT: u32 = WM_APP + 1;
    /// What a second Kittiwake sends when it finds this one running.
    const POKE: u32 = WM_APP + 2;
    const SETTINGS: usize = 1;
    const MEMORY: usize = 2;
    const QUIT: usize = 3;

    static WINDOW: AtomicIsize = AtomicIsize::new(0);

    thread_local! {
        static PICKS: RefCell<Option<Sender<Pick>>> = const { RefCell::new(None) };
        static ICON: Cell<Option<NOTIFYICONDATAW>> = const { Cell::new(None) };
        /// Sent to every window when Explorer starts again: the icon is gone then.
        static EXPLORER_BACK: Cell<u32> = const { Cell::new(0) };
    }

    fn send(p: Pick) {
        PICKS.with(|t| {
            if let Some(t) = &*t.borrow() {
                let _ = t.send(p);
            }
        });
    }

    fn tip(text: &str) -> [u16; 128] {
        let mut a = [0u16; 128];
        for (i, c) in text.encode_utf16().take(127).enumerate() {
            a[i] = c;
        }
        a
    }

    pub fn run(tx: Sender<Pick>) {
        PICKS.with(|t| *t.borrow_mut() = Some(tx));
        unsafe {
            let Ok(module) = GetModuleHandleW(None) else { return };
            let instance: HINSTANCE = module.into();
            let class = WNDCLASSW { lpfnWndProc: Some(event), hInstance: instance, lpszClassName: CLASS, ..Default::default() };
            if RegisterClassW(&class) == 0 {
                return;
            }
            // A hidden top-level window, not a message-only one: a second
            // Kittiwake can find it, and it hears when Explorer restarts.
            let Ok(hwnd) = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                CLASS,
                TITLE,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            ) else {
                return;
            };
            WINDOW.store(hwnd.0 as isize, Relaxed);
            EXPLORER_BACK.with(|m| m.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
            add(hwnd, instance);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }

    unsafe fn add(hwnd: HWND, instance: HINSTANCE) {
        unsafe {
            let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
            // resource 1 is the app's icon, see build.rs
            let icon = LoadImageW(Some(instance), PCWSTR(1 as _), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR)
                .map(|h| HICON(h.0))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or(HICON(std::ptr::null_mut()));
            let data = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: ICON_EVENT,
                hIcon: icon,
                szTip: tip("Kittiwake"),
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_ADD, &data);
            ICON.with(|i| i.set(Some(data)));
        }
    }

    fn take_icon_away() {
        if let Some(d) = ICON.with(|i| i.take()) {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &d);
            }
        }
    }

    unsafe extern "system" fn event(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                ICON_EVENT => match lp.0 as u32 {
                    WM_LBUTTONUP => send(Pick::Settings),
                    WM_RBUTTONUP => menu(hwnd),
                    _ => {}
                },
                POKE => send(Pick::Settings),
                WM_CLOSE => {
                    take_icon_away();
                    let _ = DestroyWindow(hwnd);
                }
                WM_DESTROY => PostQuitMessage(0),
                m if m != 0 && m == EXPLORER_BACK.with(|b| b.get()) => {
                    if let Ok(module) = GetModuleHandleW(None) {
                        add(hwnd, module.into());
                    }
                }
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
    }

    unsafe fn menu(hwnd: HWND) {
        unsafe {
            let Ok(m) = CreatePopupMenu() else { return };
            let _ = AppendMenuW(m, MF_STRING, SETTINGS, w!("Settings"));
            let _ = AppendMenuW(m, MF_STRING, MEMORY, w!("Memory"));
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(m, MF_STRING, QUIT, w!("Quit Kittiwake"));
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            // without this the menu stays open when you click somewhere else
            let _ = SetForegroundWindow(hwnd);
            let picked = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, None, hwnd, None);
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(m);
            match picked.0 as usize {
                SETTINGS => send(Pick::Settings),
                MEMORY => send(Pick::Memory),
                QUIT => {
                    take_icon_away();
                    send(Pick::Quit);
                }
                _ => {}
            }
        }
    }

    pub fn poke_running() -> bool {
        unsafe {
            match FindWindowW(CLASS, TITLE) {
                Ok(h) if !h.is_invalid() => PostMessageW(Some(h), POKE, WPARAM(0), LPARAM(0)).is_ok(),
                _ => false,
            }
        }
    }

    pub fn remove() {
        let w = WINDOW.load(Relaxed);
        if w != 0 {
            // waits until the tray's thread has taken the icon away
            unsafe {
                let _ = SendMessageW(HWND(w as *mut _), WM_CLOSE, None, None);
            }
        }
    }
}
