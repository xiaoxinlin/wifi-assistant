//! The system tray icon on Windows: a hidden window that owns the icon,
//! a menu, balloon notifications, and the bridge to the Flutter window.
//!
//! Everything here runs on one dedicated thread with its own message loop,
//! because `Shell_NotifyIconW` delivers its clicks as window messages, and
//! that loop must not be the Flutter UI thread's or a tokio worker's.

use std::sync::mpsc::{self, Sender, TryRecvError};
use std::sync::Mutex;
use std::thread::JoinHandle;

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, ERROR_CLASS_ALREADY_EXISTS, HMODULE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD,
    NIM_DELETE, NIM_MODIFY, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICONDATAW,
    NOTIFY_ICON_DATA_FLAGS,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Message the shell sends the tray window when the icon is used.
const TRAY_MESSAGE: u32 = WM_APP + 1;
/// Menu command ids.
const CMD_SHOW: usize = 1;
const CMD_QUIT: usize = 3;
const CLASS_NAME: PCWSTR = w!("WiFiAssistantTray");
/// How often the tray thread wakes up to look at its command queue.
const TICK: std::time::Duration = std::time::Duration::from_millis(40);

/// What the user did on the tray.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    /// The icon was clicked, or "Open" chosen.
    Show,
    /// "Quit" was chosen.
    Quit,
}

/// A request for the tray thread.
enum Command {
    Tooltip(String),
    Balloon {
        title: String,
        body: String,
        warning: bool,
    },
    Remove,
}

/// A running tray icon. Dropping it removes the icon and stops the thread.
pub struct Tray {
    sender: Option<Sender<Command>>,
    thread: Option<JoinHandle<()>>,
}

/// The window of the tray thread, as a plain address: `HWND` is a raw
/// pointer, which cannot sit in a static on its own.
static WINDOW: Mutex<Option<usize>> = Mutex::new(None);

/// What to call when the user acts on the tray; set once by [`Tray::new`].
type ActionCallback = Box<dyn Fn(TrayAction) + Send>;
static ON_ACTION: Mutex<Option<ActionCallback>> = Mutex::new(None);

/// What the tray thread reports while starting up.
const STARTING: i8 = 0;
const READY: i8 = 1;
const FAILED: i8 = -1;

/// The Flutter window of this process: the top-level window that is ours
/// and is not the tray's own. Hidden counts, so a window parked in the tray
/// is still found.
pub(crate) fn main_window() -> Option<HWND> {
    unsafe {
        struct Finder {
            found: Option<HWND>,
        }
        unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let finder = &mut *(lparam.0 as *mut Finder);
            if finder.found.is_some() {
                return BOOL(0);
            }
            let mut owner = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner != GetCurrentProcessId() || GetWindow(hwnd, GW_OWNER).is_ok() {
                return BOOL(1);
            }
            let mut class = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..len]);
            // The Flutter view is a child; only its top-level parent matters.
            if class == "WiFiAssistantTray" || class == "FLUTTERVIEW" {
                return BOOL(1);
            }
            let mut title = [0u16; 64];
            let len = GetWindowTextW(hwnd, &mut title) as usize;
            if len == 0 {
                return BOOL(1);
            }
            finder.found = Some(hwnd);
            BOOL(0)
        }
        let mut finder = Finder { found: None };
        let _ = EnumWindows(Some(visit), LPARAM(&mut finder as *mut Finder as isize));
        finder.found
    }
}

/// Brings the Flutter window back and to the front.
pub fn show_main_window() -> bool {
    let Some(hwnd) = main_window() else {
        return false;
    };
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

/// Hides the Flutter window; the app keeps running in the tray.
pub fn hide_main_window() -> bool {
    let Some(hwnd) = main_window() else {
        return false;
    };
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
    true
}

/// Whether the Flutter window is on screen.
pub fn main_window_visible() -> bool {
    main_window().is_some_and(|hwnd| unsafe { IsWindowVisible(hwnd).as_bool() })
}

/// Asks the Flutter window to close for real.
pub fn close_main_window() {
    if let Some(hwnd) = main_window() {
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Copies `text` into a fixed-size Win32 buffer, cut to fit.
fn wide(text: &str, buf: &mut [u16]) {
    let encoded: Vec<u16> = text.encode_utf16().take(buf.len() - 1).collect();
    buf[..encoded.len()].copy_from_slice(&encoded);
    buf[encoded.len()] = 0;
}

impl Tray {
    /// Creates the icon. `on_action` runs on the tray thread: hand the work
    /// on, do not block.
    pub fn new(
        tooltip: &str,
        on_action: impl Fn(TrayAction) + Send + 'static,
    ) -> Result<Self, String> {
        *ON_ACTION.lock().unwrap() = Some(Box::new(on_action));
        let (sender, receiver) = mpsc::channel::<Command>();
        let state = std::sync::Arc::new(std::sync::atomic::AtomicI8::new(STARTING));
        let signal = std::sync::Arc::clone(&state);
        let tooltip = tooltip.to_owned();
        let thread = std::thread::Builder::new()
            .name("tray".to_owned())
            .spawn(move || {
                run(&tooltip, receiver, &signal);
            })
            .map_err(|e| format!("无法启动托盘线程：{e}"))?;
        // Wait for the icon to be in place, so a caller's first balloon is
        // not sent to a thread that has not started yet (it would just be
        // queued, but the icon must exist before the shell shows anything).
        for _ in 0..100 {
            if state.load(std::sync::atomic::Ordering::SeqCst) != 0 {
                break;
            }
            std::thread::sleep(TICK);
        }
        if state.load(std::sync::atomic::Ordering::SeqCst) != READY {
            let _ = thread.join();
            *ON_ACTION.lock().unwrap() = None;
            return Err("无法创建托盘图标".to_owned());
        }
        Ok(Self {
            sender: Some(sender),
            thread: Some(thread),
        })
    }

    /// Changes the hover text.
    pub fn set_tooltip(&self, text: &str) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(Command::Tooltip(text.to_owned()));
        }
    }

    /// Shows a balloon next to the icon.
    pub fn balloon(&self, title: &str, body: &str, warning: bool) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(Command::Balloon {
                title: title.to_owned(),
                body: body.to_owned(),
                warning,
            });
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if let Some(sender) = self.sender.take() {
            let _ = sender.send(Command::Remove);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        *ON_ACTION.lock().unwrap() = None;
    }
}

/// The application's own icon as the runner embeds it (`IDI_APP_ICON` in
/// `windows/runner/Runner.rc`), else the generic one.
unsafe fn app_icon(instance: HMODULE) -> HICON {
    const IDI_APP_ICON: PCWSTR = PCWSTR(101 as *const u16);
    LoadIconW(Some(instance.into()), IDI_APP_ICON)
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .unwrap_or_default()
}

unsafe fn icon_data(hwnd: HWND, flags: NOTIFY_ICON_DATA_FLAGS, icon: HICON) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: flags,
        uCallbackMessage: TRAY_MESSAGE,
        hIcon: icon,
        ..Default::default()
    }
}

/// The thread body: window, icon, then a loop that serves window messages
/// and the command queue by turns.
fn run(tooltip: &str, receiver: mpsc::Receiver<Command>, state: &std::sync::atomic::AtomicI8) {
    // A failure is reported here; success is reported by `serve` the moment
    // the icon exists, since `serve` then stays in its message loop.
    if unsafe { serve(tooltip, receiver, state) }.is_err() {
        state.store(FAILED, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Creates the window and the icon, pumps messages until asked to stop, then
/// takes both down again.
unsafe fn serve(
    tooltip: &str,
    receiver: mpsc::Receiver<Command>,
    state: &std::sync::atomic::AtomicI8,
) -> Result<(), String> {
    let instance = GetModuleHandleW(None).map_err(|e| format!("取不到模块句柄：{e}"))?;
    let class = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(window_proc),
        hInstance: instance.into(),
        lpszClassName: CLASS_NAME,
        ..Default::default()
    };
    // A tray made earlier in this process may have left the class behind.
    if RegisterClassExW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
        return Err("注册托盘窗口类失败".to_owned());
    }
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        CLASS_NAME,
        w!("WiFi 助手"),
        WS_OVERLAPPED,
        0,
        0,
        0,
        0,
        None,
        None,
        Some(instance.into()),
        None,
    )
    .map_err(|e| format!("创建托盘窗口失败：{e}"))?;
    *WINDOW.lock().unwrap() = Some(hwnd.0 as usize);
    let icon = app_icon(instance);

    let mut data = icon_data(hwnd, NIF_MESSAGE | NIF_ICON | NIF_TIP, icon);
    wide(tooltip, &mut data.szTip);
    if !Shell_NotifyIconW(NIM_ADD, &data).as_bool() {
        let _ = DestroyWindow(hwnd);
        let _ = UnregisterClassW(CLASS_NAME, Some(instance.into()));
        *WINDOW.lock().unwrap() = None;
        return Err("系统拒绝了托盘图标".to_owned());
    }
    state.store(READY, std::sync::atomic::Ordering::SeqCst);

    loop {
        match receiver.try_recv() {
            Ok(Command::Tooltip(text)) => {
                let mut data = icon_data(hwnd, NIF_TIP, icon);
                wide(&text, &mut data.szTip);
                let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
            }
            Ok(Command::Balloon {
                title,
                body,
                warning,
            }) => {
                let mut data = icon_data(hwnd, NIF_INFO, icon);
                wide(&title, &mut data.szInfoTitle);
                wide(&body, &mut data.szInfo);
                data.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
                let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
            }
            Ok(Command::Remove) | Err(TryRecvError::Disconnected) => break,
            Err(TryRecvError::Empty) => {}
        }
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        std::thread::sleep(TICK);
    }

    let _ = Shell_NotifyIconW(
        NIM_DELETE,
        &icon_data(hwnd, NOTIFY_ICON_DATA_FLAGS(0), icon),
    );
    let _ = DestroyWindow(hwnd);
    let _ = UnregisterClassW(CLASS_NAME, Some(instance.into()));
    *WINDOW.lock().unwrap() = None;
    Ok(())
}

/// Hands an action to the callback.
fn act(action: TrayAction) {
    let guard = ON_ACTION.lock().unwrap();
    if let Some(on_action) = guard.as_ref() {
        on_action(action);
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        TRAY_MESSAGE => {
            // With the old (non-NotifyIconVersion 4) interface the event is
            // the low word of lParam.
            match (lparam.0 & 0xFFFF) as u32 {
                WM_LBUTTONUP | NIN_SELECT | NIN_BALLOONUSERCLICK => act(TrayAction::Show),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                CMD_SHOW => act(TrayAction::Show),
                CMD_QUIT => act(TrayAction::Quit),
                _ => {}
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let _ = AppendMenuW(menu, MF_STRING, CMD_SHOW, w!("打开 WiFi 助手"));
    let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT, w!("退出"));
    let mut point = POINT::default();
    let _ = GetCursorPos(&mut point);
    // Required, or the menu stays open when the user clicks elsewhere.
    let _ = SetForegroundWindow(hwnd);
    // The choice comes back as WM_COMMAND to `hwnd`.
    let _ = TrackPopupMenu(
        menu,
        TPM_LEFTALIGN | TPM_RIGHTBUTTON,
        point.x,
        point.y,
        None,
        hwnd,
        None,
    );
    let _ = DestroyMenu(menu);
}
