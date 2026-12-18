//! One subclass on Daymark's top-level WinUI window. Windows sends close
//! requests and notification callbacks here, on the owning UI thread. The
//! WinUI component owns the decision to exit and its saved preference.
use crate::{app::Message, platform::wide};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_reactor::LocalSender;
use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    w,
};

const HOOK: usize = 0x444D;
const TRAY: u32 = WM_APP + 0x144;
const OPEN: usize = 1;
const EXIT: usize = 2;
const IDENTIFIER: *const u16 = w!("Daymark.Windows.Restore.63986c74-7c4c-46de-b2a8-a9f35cf16c71");

struct Window {
    hwnd: HWND,
    sender: LocalSender<Message>,
    restore: u32,
    explorer: u32,
    sample: bool,
    hidden: Cell<bool>,
    leaving: Cell<bool>,
}
thread_local! {
    static MAIN: RefCell<Option<Rc<Window>>> = const { RefCell::new(None) };
}
fn window() -> Option<Rc<Window>> {
    MAIN.with(|w| w.borrow().clone())
}
pub fn title(sample: bool) -> &'static str {
    if sample {
        "Daymark · Sample calendar"
    } else {
        "Daymark"
    }
}

/// A second launch activates the window for this profile, including when
/// Explorer has placed its icon in overflow. Never exchange calendar data.
pub fn activate_existing(sample: bool) -> bool {
    // SAFETY: both strings are terminated. The registration and property
    // identify only the public, parameterless "show window" command.
    unsafe {
        let command = RegisterWindowMessageW(IDENTIFIER);
        if command == 0 {
            return false;
        }
        let name = wide(title(sample));
        let mut hwnd = null_mut();
        loop {
            hwnd = FindWindowExW(null_mut(), hwnd, null(), name.as_ptr());
            if hwnd.is_null() {
                return false;
            }
            if !GetPropW(hwnd, IDENTIFIER).is_null() {
                let mut process = 0;
                GetWindowThreadProcessId(hwnd, &mut process);
                if process > 0 {
                    AllowSetForegroundWindow(process);
                }
                return PostMessageW(hwnd, command, 0, 0) != 0;
            }
        }
    }
}

pub fn install(hwnd: HWND, sender: LocalSender<Message>, sample: bool) -> bool {
    if hwnd.is_null() || window().is_some() {
        return false;
    }
    // SAFETY: this is called through run_window on the owning thread.
    // The subclass stores no pointers in its user data. WM_NCDESTROY
    // removes the registration and drops the last thread-local reference.
    unsafe {
        let restore = RegisterWindowMessageW(IDENTIFIER);
        if restore == 0 || SetWindowSubclass(hwnd, Some(dispatch), HOOK, 0) == 0 {
            return false;
        }
        SetPropW(hwnd, IDENTIFIER, hwnd);
        MAIN.with(|w| {
            *w.borrow_mut() = Some(Rc::new(Window {
                hwnd,
                sender,
                restore,
                explorer: RegisterWindowMessageW(w!("TaskbarCreated")),
                sample,
                hidden: Cell::new(false),
                leaving: Cell::new(false),
            }))
        });
        let icon = icon();
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
        true
    }
}
fn icon() -> HICON {
    // SAFETY: resource 1 is the embedded Daymark icon. LoadIconW returns
    // shared handles owned by Windows.
    unsafe {
        let value = LoadIconW(GetModuleHandleW(null()), std::ptr::without_provenance(1));
        if value.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            value
        }
    }
}
fn copy_text(dest: &mut [u16], text: &str) {
    for (target, unit) in dest.iter_mut().zip(text.encode_utf16()) {
        *target = unit
    }
}
impl Window {
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            ..Default::default()
        }
    }
    fn install_icon(&self) -> bool {
        let mut data = self.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = icon();
        copy_text(&mut data.szTip, title(self.sample));
        // SAFETY: all data and the shared icon outlive the synchronous call.
        unsafe { Shell_NotifyIconW(NIM_ADD, &data) != 0 }
    }
    fn remove_icon(&self) {
        if self.hidden.replace(false) {
            // SAFETY: same HWND and icon ID as installation.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &self.data());
            }
        }
    }
    fn show(&self, reminders: bool) {
        self.remove_icon();
        // SAFETY: the subclass is active on this window's thread.
        unsafe {
            ShowWindow(
                self.hwnd,
                if IsIconic(self.hwnd) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            SetForegroundWindow(self.hwnd);
        }
        let _ = self.sender.send(Message::Restored(reminders));
    }
    fn menu(&self) {
        // SAFETY: TrackPopupMenu uses this thread's temporary menu. No
        // RefCell borrow is held across its nested message loop.
        let command = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                self.show(false);
                return;
            }
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            AppendMenuW(menu, MF_STRING, OPEN, w!("Open Daymark"));
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            AppendMenuW(menu, MF_STRING, EXIT, w!("Quit Daymark"));
            SetForegroundWindow(self.hwnd);
            let result = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_NONOTIFY | TPM_RETURNCMD,
                point.x,
                point.y,
                0,
                self.hwnd,
                null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            result as usize
        };
        if command == OPEN {
            self.show(false)
        }
        if command == EXIT {
            let _ = self.sender.send(Message::Quit);
        }
    }
}
pub fn hide() -> bool {
    let Some(win) = window() else { return false };
    if win.hidden.get() {
        return true;
    }
    if !win.install_icon() {
        return false;
    }
    win.hidden.set(true);
    // SAFETY: hide only after the tray icon was accepted. Restore is
    // always available through the icon or a second launch.
    unsafe {
        ShowWindow(win.hwnd, SW_HIDE);
    }
    true
}
pub fn hidden() -> bool {
    window().is_some_and(|w| w.hidden.get())
}
pub fn show() {
    if let Some(w) = window() {
        w.show(false)
    }
}
pub fn allow_exit(allow: bool) {
    if let Some(win) = window() {
        win.leaving.set(allow);
    }
}
pub fn reminder() {
    let Some(win) = window().filter(|w| w.hidden.get()) else {
        return;
    };
    let mut data = win.data();
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
    copy_text(&mut data.szInfoTitle, title(win.sample));
    copy_text(
        &mut data.szInfo,
        "You have a calendar reminder. Open Daymark to see details.",
    );
    // SAFETY: modify only our current notification icon. Windows chooses
    // whether to show a banner. No private event text is sent to the shell.
    unsafe {
        Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

// Isolated benchmarks count message categories only. WinUI receives every
// message, with its original arguments. No process names, other windows,
// request parameters or assistive technology data are retained.
#[derive(Default)]
struct WindowSample {
    requests: [u32; 4],
    active: Option<std::time::Instant>,
    foreground: std::time::Duration,
}
thread_local! {
    static SAMPLE:RefCell<Option<WindowSample>>=const{RefCell::new(None)};
}
pub fn begin_sample() {
    let Some(win) = window() else { return };
    // SAFETY: compare the foreground handle to our own without retaining it.
    let focused = unsafe { GetForegroundWindow() } == win.hwnd;
    SAMPLE.with(|c| {
        *c.borrow_mut() = Some(WindowSample {
            active: focused.then(std::time::Instant::now),
            ..Default::default()
        })
    });
}
pub fn end_sample() -> serde_json::Value {
    let reading = SAMPLE.with(|c| c.borrow_mut().take()).unwrap_or_default();
    let [uia, accessible, class, other] = reading.requests;
    let active = reading.foreground
        + reading
            .active
            .map_or(std::time::Duration::ZERO, |s| s.elapsed());
    serde_json::json!({"uia":uia,"accessible":accessible,"class":class,"other":other,"foreground_ms":active.as_millis()})
}
fn count_request(msg: u32, wp: WPARAM, lp: LPARAM) {
    SAMPLE.with(|v| {
        let mut current = v.borrow_mut();
        let Some(reading) = current.as_mut() else {
            return;
        };
        if msg == WM_ACTIVATE {
            if let Some(t) = reading.active.take() {
                reading.foreground += t.elapsed();
            }
            if wp & 0xffff != WA_INACTIVE as usize {
                reading.active = Some(std::time::Instant::now());
            }
        } else {
            let index = match lp as i32 {
                -25 => 0, // UiaRootObjectId
                OBJID_CLIENT => 1,
                OBJID_QUERYCLASSNAMEIDX => 2,
                _ => 3,
            };
            reading.requests[index] = reading.requests[index].saturating_add(1);
        }
    });
}
/// Only used to compare a foreground and inactive window in a disposable
/// benchmark. This keeps the calendar visible without stealing focus back.
pub fn show_inactive() -> bool {
    let Some(win) = window().filter(|w| w.hidden.get()) else {
        return false;
    };
    // SAFETY: this is our own live HWND on its owning thread.
    unsafe {
        ShowWindow(win.hwnd, SW_SHOWNOACTIVATE);
    }
    win.remove_icon();
    true
}

unsafe extern "system" fn dispatch(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if let Some(w) = window().filter(|w| w.hwnd == hwnd) {
        match msg {
            WM_GETOBJECT | WM_ACTIVATE => count_request(msg, wp, lp),
            WM_TIMECHANGE => {
                let _ = w.sender.send(Message::Tick);
            }
            WM_POWERBROADCAST if wp == PBT_APMRESUMEAUTOMATIC as usize => {
                let _ = w.sender.send(Message::Tick);
            }
            WM_CLOSE if !w.leaving.get() => {
                if w.sender.send(Message::Close) {
                    return 0;
                }
            }
            WM_NCDESTROY => {
                w.remove_icon();
                // SAFETY: remove our subclass and property exactly once.
                unsafe {
                    RemovePropW(hwnd, IDENTIFIER);
                    RemoveWindowSubclass(hwnd, Some(dispatch), HOOK);
                }
                MAIN.with(|entry| entry.borrow_mut().take());
            }
            TRAY if wp == 1 && w.hidden.get() => {
                match lp as u32 {
                    WM_LBUTTONUP | NIN_SELECT => w.show(false),
                    NIN_BALLOONUSERCLICK => w.show(true),
                    WM_RBUTTONUP | WM_CONTEXTMENU => w.menu(),
                    _ => {}
                }
                return 0;
            }
            m if m == w.restore => {
                w.show(false);
                return 0;
            }
            m if m != 0 && m == w.explorer && w.hidden.get() => {
                if !w.install_icon() {
                    w.show(false)
                }
                return 0;
            }
            _ => {}
        }
    }
    // SAFETY: forward all unrelated messages with their original arguments.
    unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
}
