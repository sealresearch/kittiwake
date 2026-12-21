//! Thin Win32 helpers the overlay needs and GPUI doesn't expose:
//! click-through toggling, cursor position, window placement, and what it
//! takes to let Ocellus work on the apps behind Kittiwake's own windows.

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[cfg(target_os = "windows")]
use windows::{
    Win32::{
        Foundation::{CloseHandle, COLORREF, HANDLE, HWND, LPARAM, POINT, RECT},
        Graphics::Gdi::{
            ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
            MonitorFromWindow, ScreenToClient,
        },
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
            },
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
            },
        },
        UI::WindowsAndMessaging::*,
    },
    core::BOOL,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hwnd(pub isize);

pub fn hwnd(window: &Window) -> Option<Hwnd> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(Hwnd(h.hwnd.get())),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn h(w: Hwnd) -> HWND {
    HWND(w.0 as *mut _)
}

/// Turn a transparent GPUI pop-up into a layered overlay that ignores the mouse.
/// Per-pixel alpha from DirectComposition keeps working (verified on Win 11).
#[cfg(target_os = "windows")]
pub fn make_overlay(w: Hwnd) {
    unsafe {
        let ex = GetWindowLongPtrW(h(w), GWL_EXSTYLE);
        let ex = ex | (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize;
        SetWindowLongPtrW(h(w), GWL_EXSTYLE, ex);
        let _ = SetLayeredWindowAttributes(h(w), COLORREF(0), 255, LWA_ALPHA);
        let _ = SetWindowPos(
            h(w),
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// `true` → mouse events fall through to whatever is underneath.
#[cfg(target_os = "windows")]
pub fn set_click_through(w: Hwnd, through: bool) {
    unsafe {
        let ex = GetWindowLongPtrW(h(w), GWL_EXSTYLE);
        let flag = WS_EX_TRANSPARENT.0 as isize;
        let next = if through { ex | flag } else { ex & !flag };
        if next != ex {
            SetWindowLongPtrW(h(w), GWL_EXSTYLE, next);
        }
    }
}

/// Cursor position in the window's client area, in physical pixels.
#[cfg(target_os = "windows")]
pub fn cursor_in_client(w: Hwnd) -> Option<(f32, f32)> {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        if !ScreenToClient(h(w), &mut p).as_bool() {
            return None;
        }
        Some((p.x as f32, p.y as f32))
    }
}

/// A place on the desktop, in the window's client area, in physical pixels.
#[cfg(target_os = "windows")]
pub fn to_client(w: Hwnd, (x, y): (i32, i32)) -> Option<(f32, f32)> {
    let mut p = POINT { x, y };
    unsafe { ScreenToClient(h(w), &mut p) }.as_bool().then_some((p.x as f32, p.y as f32))
}

/// Keep a window out of screenshots, and so out of what Ocellus reads: it
/// should see the apps underneath, not our tab and notes.
#[cfg(target_os = "windows")]
pub fn hide_from_capture(w: Hwnd, hide: bool) {
    unsafe {
        let _ = SetWindowDisplayAffinity(h(w), if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
    }
}

#[cfg(target_os = "windows")]
fn ours(w: HWND) -> bool {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(w, Some(&mut p)) };
    p == std::process::id()
}

/// The window in front, unless it's one of ours.
#[cfg(target_os = "windows")]
pub fn front_app() -> Option<Hwnd> {
    let w = unsafe { GetForegroundWindow() };
    (!w.is_invalid() && !ours(w)).then_some(Hwnd(w.0 as isize))
}

/// Fold our other windows (setup, settings, the controls) into the taskbar
/// and put this app back in front, so a command lands where you were working.
#[cfg(target_os = "windows")]
pub fn step_aside(overlay: Hwnd, app: Option<Hwnd>) {
    unsafe extern "system" fn each(w: HWND, overlay: LPARAM) -> BOOL {
        unsafe {
            if w.0 as isize != overlay.0 && ours(w) && IsWindowVisible(w).as_bool() && !IsIconic(w).as_bool() {
                let _ = ShowWindow(w, SW_SHOWMINNOACTIVE);
            }
        }
        true.into()
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(overlay.0));
        if let Some(a) = app.map(h).filter(|a| IsWindow(Some(*a)).as_bool()) {
            let _ = SetForegroundWindow(a);
        }
    }
}

/// Which screen the overlay is on, counted the way Ocellus counts them.
#[cfg(target_os = "windows")]
pub fn primary_screen() -> Option<usize> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, all: LPARAM) -> BOOL {
        unsafe {
            let mut i = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let primary = GetMonitorInfoW(m, &mut i).as_bool() && i.dwFlags & MONITORINFOF_PRIMARY != 0;
            (*(all.0 as *mut Vec<bool>)).push(primary);
        }
        true.into()
    }
    let mut all: Vec<bool> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut all as *mut _ as isize));
    }
    all.iter().position(|p| *p)
}

/// VALORANT's anti-cheat may take a program that reads the screen and moves
/// the mouse for a cheat, so Kittiwake does neither while the game is open.
#[cfg(target_os = "windows")]
pub fn guarded_game() -> bool {
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(all, &mut e).is_ok();
        let mut found = false;
        while more && !found {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            found = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase().starts_with("valorant");
            more = Process32NextW(all, &mut e).is_ok();
        }
        let _ = CloseHandle(all);
        found
    }
}

/// The apps in the Start menu: name, what Windows starts it by, its program.
/// Takes a moment, so not on the thread that draws.
#[cfg(target_os = "windows")]
pub fn apps() -> Vec<crate::memory::AppEntry> {
    use windows::Win32::{
        Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath},
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, IBindCtx},
        UI::Shell::{BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY},
    };
    use windows::core::{Interface, PWSTR};
    let text = |p: windows::core::Result<PWSTR>| {
        let Ok(p) = p else { return String::new() };
        let s = unsafe { p.to_string() }.unwrap_or_default();
        unsafe { CoTaskMemFree(Some(p.0 as *const _)) };
        s
    };
    let all = || -> windows::core::Result<Vec<crate::memory::AppEntry>> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            let items: IEnumShellItems = folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)?;
            let mut l = Vec::new();
            loop {
                let mut one = [None];
                if items.Next(&mut one, None).is_err() {
                    break;
                }
                let Some(item) = one[0].take() else { break };
                let more: IShellItem2 = item.cast()?;
                let a = crate::memory::AppEntry {
                    name: text(item.GetDisplayName(SIGDN_NORMALDISPLAY)),
                    id: text(more.GetString(&PKEY_AppUserModel_ID)),
                    exe: text(more.GetString(&PKEY_Link_TargetParsingPath)),
                };
                if !a.name.is_empty() && !a.id.is_empty() {
                    l.push(a);
                }
            }
            Ok(l)
        }
    };
    all().unwrap_or_default()
}

/// Is this mouse button or key down right now?
#[cfg(target_os = "windows")]
fn down(key: u16) -> bool {
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(key as i32) as u16 & 0x8000 != 0 }
}
/// The program that opens links.
#[cfg(target_os = "windows")]
pub fn default_browser() -> Option<String> {
    use windows::{
        Win32::UI::Shell::{ASSOCF_NONE, ASSOCSTR_EXECUTABLE, AssocQueryStringW},
        core::{PWSTR, w},
    };
    let (mut to, mut n) = ([0u16; 1024], 1024);
    let end = unsafe { AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, w!("https"), w!("open"), Some(PWSTR(to.as_mut_ptr())), &mut n) };
    (end.is_ok() && n > 1).then(|| String::from_utf16_lossy(&to[..n as usize - 1]))
}

#[cfg(target_os = "windows")]
pub fn mouse_down() -> bool {
    down(1)
}
#[cfg(target_os = "windows")]
pub fn escape_down() -> bool {
    down(27)
}

/// Where the mouse is on the desktop.
#[cfg(target_os = "windows")]
pub fn cursor() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok().map(|_| (p.x, p.y))
}

/// Above everything else, also above the taskbar.
#[cfg(target_os = "windows")]
pub fn raise(w: Hwnd) {
    unsafe {
        let _ = SetWindowPos(h(w), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Holds a helper process: when this is dropped, or Kittiwake ends in any
/// way, Windows ends the helper too.
#[cfg(target_os = "windows")]
pub struct Leash(HANDLE);

#[cfg(target_os = "windows")]
impl Drop for Leash {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(target_os = "windows")]
pub fn leash(child: &std::process::Child) -> Option<Leash> {
    use std::os::windows::io::AsRawHandle;
    unsafe {
        let job = Leash(CreateJobObjectW(None, None).ok()?);
        let mut i = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of_val(&i) as u32;
        SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &i as *const _ as *const _, size).ok()?;
        AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())).ok()?;
        Some(job)
    }
}

/// The name of the key in Windows' safe for passwords (Credential Manager).
#[cfg(target_os = "windows")]
const SECRET: windows::core::PCWSTR = windows::core::w!("Kittiwake API key");

#[cfg(target_os = "windows")]
pub fn secret() -> Option<String> {
    use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
    unsafe {
        let mut c: *mut CREDENTIALW = std::ptr::null_mut();
        CredReadW(SECRET, CRED_TYPE_GENERIC, None, &mut c).ok()?;
        let b = std::slice::from_raw_parts((*c).CredentialBlob, (*c).CredentialBlobSize as usize).to_vec();
        CredFree(c as *const _);
        String::from_utf8(b).ok().filter(|s| !s.is_empty())
    }
}

#[cfg(target_os = "windows")]
pub fn keep_secret(s: &str) -> bool {
    use windows::Win32::Security::Credentials::{CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredWriteW};
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: windows::core::PWSTR(SECRET.0 as *mut _),
        CredentialBlobSize: s.len() as u32,
        CredentialBlob: s.as_ptr() as *mut _,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0) }.is_ok()
}

#[cfg(all(test, target_os = "windows"))]
pub fn drop_secret() -> bool {
    use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
    unsafe { CredDeleteW(SECRET, CRED_TYPE_GENERIC, None) }.is_ok()
}

/// "Friday 2026-12-18, 21:34", for the AI.
#[cfg(target_os = "windows")]
pub fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    format!("{} {}-{:02}-{:02}, {:02}:{:02}", DAYS[t.wDayOfWeek as usize % 7], t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// Bring one of our windows to the front, so it gets the keyboard.
#[cfg(target_os = "windows")]
pub fn to_front(w: Hwnd) {
    unsafe {
        let _ = SetForegroundWindow(h(w));
    }
}

/// The shortcut that works everywhere. Windows tells the thread that asked for
/// it, so it has one of its own.
pub struct Hotkey {
    /// Which of `prefs::SHORTCUTS`.
    want: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    /// Another program has that one already.
    taken: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pressed: std::sync::mpsc::Receiver<()>,
}

impl Hotkey {
    pub fn new(which: usize) -> Self {
        let (want, taken) = (std::sync::Arc::new(which.into()), std::sync::Arc::new(false.into()));
        let (tx, pressed) = std::sync::mpsc::channel();
        #[cfg(target_os = "windows")]
        {
            let (w, t) = (std::sync::Arc::clone(&want), std::sync::Arc::clone(&taken));
            std::thread::spawn(move || hotkey(&w, &t, tx));
        }
        #[cfg(not(target_os = "windows"))]
        drop(tx);
        Self { want, taken, pressed }
    }
    pub fn set(&self, which: usize) {
        self.want.store(which, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn taken(&self) -> bool {
        self.taken.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn pressed(&self) -> bool {
        self.pressed.try_iter().count() > 0
    }
}

#[cfg(target_os = "windows")]
fn hotkey(want: &std::sync::atomic::AtomicUsize, taken: &std::sync::atomic::AtomicBool, tx: std::sync::mpsc::Sender<()>) {
    use std::sync::atomic::Ordering::Relaxed;
    use windows::Win32::UI::{
        Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey, VK_SPACE},
        Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState},
    };
    // in the order of `prefs::SHORTCUTS`
    let keys = [MOD_CONTROL, MOD_CONTROL | MOD_SHIFT, MOD_ALT, MOD_CONTROL | MOD_ALT];
    unsafe {
        let mut has = None;
        SetTimer(None, 0, 400, None);
        let mut m = MSG::default();
        loop {
            // a game keeps its keys
            let playing = guarded_game() || SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN);
            let next = (!playing).then(|| want.load(Relaxed) % keys.len());
            if next != has {
                if has.is_some() {
                    let _ = UnregisterHotKey(None, 1);
                }
                let got = next.is_some_and(|k| RegisterHotKey(None, 1, keys[k] | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok());
                taken.store(next.is_some() && !got, Relaxed);
                has = next.filter(|_| got);
            }
            if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                return;
            }
            if m.message == WM_HOTKEY && tx.send(()).is_err() {
                return;
            }
        }
    }
}

/// How far the client area's top edge sits above its monitor's top edge, in
/// physical pixels. GPUI's frameless windows can extend the client area a
/// few pixels past the requested bounds; the overlay uses this to keep the
/// tab flush with the real top of the screen.
#[cfg(target_os = "windows")]
pub fn client_overhang_top(w: Hwnd) -> Option<i32> {
    unsafe {
        let mut p = POINT::default();
        if !ClientToScreen(h(w), &mut p).as_bool() {
            return None;
        }
        let monitor = MonitorFromWindow(h(w), MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        Some((info.rcMonitor.top - p.y).max(0))
    }
}

#[cfg(not(target_os = "windows"))]
pub fn make_overlay(_: Hwnd) {}
#[cfg(not(target_os = "windows"))]
pub fn client_overhang_top(_: Hwnd) -> Option<i32> {
    Some(0)
}
#[cfg(not(target_os = "windows"))]
pub fn set_click_through(_: Hwnd, _: bool) {}
#[cfg(not(target_os = "windows"))]
pub fn cursor_in_client(_: Hwnd) -> Option<(f32, f32)> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn to_client(_: Hwnd, _: (i32, i32)) -> Option<(f32, f32)> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn hide_from_capture(_: Hwnd, _: bool) {}
#[cfg(not(target_os = "windows"))]
pub fn front_app() -> Option<Hwnd> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn step_aside(_: Hwnd, _: Option<Hwnd>) {}
#[cfg(not(target_os = "windows"))]
pub fn primary_screen() -> Option<usize> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn guarded_game() -> bool {
    false
}
#[cfg(not(target_os = "windows"))]
pub fn apps() -> Vec<crate::memory::AppEntry> {
    Vec::new()
}
#[cfg(not(target_os = "windows"))]
pub fn default_browser() -> Option<String> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn mouse_down() -> bool {
    false
}
#[cfg(not(target_os = "windows"))]
pub fn escape_down() -> bool {
    false
}
#[cfg(not(target_os = "windows"))]
pub fn cursor() -> Option<(i32, i32)> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn raise(_: Hwnd) {}
#[cfg(not(target_os = "windows"))]
pub struct Leash;
#[cfg(not(target_os = "windows"))]
pub fn leash(_: &std::process::Child) -> Option<Leash> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn secret() -> Option<String> {
    None
}
#[cfg(not(target_os = "windows"))]
pub fn keep_secret(_: &str) -> bool {
    false
}
#[cfg(not(target_os = "windows"))]
pub fn now() -> String {
    String::new()
}
#[cfg(not(target_os = "windows"))]
pub fn to_front(_: Hwnd) {}
