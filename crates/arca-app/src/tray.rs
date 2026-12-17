//! Notification-area icon for the opt-in tray mode.
//!
//! GPUI has no tray API, so this module owns a small Win32 message window on a
//! dedicated thread. The window only reports menu choices; every decision stays
//! in the shell, which polls the channel on the GPUI thread.
#![allow(unsafe_code)]

use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;

/// A choice made through the notification-area icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    /// Bring the main window back.
    Open,
    /// End the application.
    Quit,
}

/// The words the menu and the tooltip use, in the user's language.
///
/// The tray lives on its own thread and cannot read the shell, so the labels are
/// handed over once, when the icon is created.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels {
    pub open: &'static str,
    pub quit: &'static str,
    pub tooltip: &'static str,
}

impl Labels {
    /// Labels for `language`, taken from the same table the window uses.
    pub fn for_language(language: arca_core::Language) -> Self {
        Self {
            open: crate::i18n::tr(language, "Open Arca"),
            quit: crate::i18n::tr(language, "Quit Arca"),
            tooltip: crate::i18n::tr(language, "Arca — application store"),
        }
    }
}

/// Encodes a label for `AppendMenuW`, which takes UTF-16 and needs a NUL.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

static ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether closing the main window should hide it instead of quitting.
pub fn active() -> bool {
    ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Hides the main window and keeps the process alive behind the tray icon.
pub fn hide_main_window() -> bool {
    platform::show_main_window(false)
}

/// Brings the hidden main window back.
pub fn show_main_window() {
    platform::show_main_window(true);
    ACTIVE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Handle to a running tray icon. Dropping it removes the icon and joins the
/// thread that owns the hidden window.
#[derive(Debug)]
pub struct Tray {
    window: isize,
    thread: Option<JoinHandle<()>>,
}

impl Tray {
    /// Creates the icon and returns the channel its menu reports through.
    pub fn start(
        receiver_owner: &mut Option<Receiver<TrayCommand>>,
        labels: Labels,
    ) -> std::io::Result<Self> {
        let (sender, receiver) = channel();
        *receiver_owner = Some(receiver);
        platform::start(sender, labels)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        ACTIVE.store(false, std::sync::atomic::Ordering::Relaxed);
        platform::stop(self.window);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    use std::sync::mpsc::{Sender, channel};
    use std::sync::{LazyLock, Mutex};
    use std::thread;

    use super::Labels;
    use super::Tray;
    use super::TrayCommand;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, EnumWindows, GetMessageW, GetWindowRect, GetWindowTextW,
        GetWindowThreadProcessId, IDI_APPLICATION, IsWindowVisible, LoadIconW, MF_STRING,
        PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOW, SetForegroundWindow,
        ShowWindow, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY,
        WM_LBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_OVERLAPPED,
    };
    use windows::core::w;

    const TRAY_CALLBACK: u32 = WM_APP + 1;
    const COMMAND_OPEN: usize = 1;
    const COMMAND_QUIT: usize = 2;
    const WINDOW_TITLE: windows::core::PCWSTR = w!("Arca notification area");

    static SENDER: LazyLock<Mutex<Option<Sender<TrayCommand>>>> =
        LazyLock::new(|| Mutex::new(None));

    /// The words for the menu, handed over once by `start`. The window procedure
    /// reads them under the same lock that keeps their buffers alive while the
    /// menu is being built.
    static LABELS: LazyLock<Mutex<Labels>> =
        LazyLock::new(|| Mutex::new(Labels::for_language(arca_core::Language::En)));

    fn notify(command: TrayCommand) {
        if let Ok(guard) = SENDER.lock()
            && let Some(sender) = guard.as_ref()
        {
            let _ = sender.send(command);
        }
    }

    unsafe extern "system" fn window_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match message {
            TRAY_CALLBACK => {
                let event = (lparam.0 as u32) & 0xffff;
                if event == WM_LBUTTONUP {
                    notify(TrayCommand::Open);
                } else if event == WM_RBUTTONUP {
                    // SAFETY: the menu is created and destroyed inside this
                    // handler, and the window handle came from CreateWindowEx.
                    unsafe {
                        let menu = CreatePopupMenu().unwrap_or_default();
                        // The guard must outlive both AppendMenuW calls: they
                        // borrow the UTF-16 buffers it owns.
                        let labels = LABELS
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .clone();
                        let open = super::wide(labels.open);
                        let quit = super::wide(labels.quit);
                        let _ = AppendMenuW(
                            menu,
                            MF_STRING,
                            COMMAND_OPEN,
                            windows::core::PCWSTR(open.as_ptr()),
                        );
                        let _ = AppendMenuW(
                            menu,
                            MF_STRING,
                            COMMAND_QUIT,
                            windows::core::PCWSTR(quit.as_ptr()),
                        );
                        let _ = SetForegroundWindow(window);
                        let _ =
                            TrackPopupMenu(menu, Default::default(), 0, 0, Some(0), window, None);
                        let _ = DestroyMenu(menu);
                    }
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                match wparam.0 & 0xffff {
                    COMMAND_OPEN => notify(TrayCommand::Open),
                    COMMAND_QUIT => notify(TrayCommand::Quit),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                // SAFETY: destroying this window ends the thread's message loop.
                unsafe {
                    let _ = DestroyWindow(window);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                // SAFETY: pairs with GetMessageW below.
                unsafe { PostQuitMessage(0) };
                LRESULT(0)
            }
            _ => {
                // SAFETY: default handling for every message this window does
                // not own.
                unsafe { DefWindowProcW(window, message, wparam, lparam) }
            }
        }
    }

    pub(super) fn start(sender: Sender<TrayCommand>, labels: Labels) -> std::io::Result<Tray> {
        *LABELS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = labels;
        // A poisoned lock only means another thread panicked while holding it;
        // the sender slot itself is still a plain `Option<Sender>`, so the tray
        // can be handed over rather than taking the process down with it.
        match SENDER.lock() {
            Ok(mut slot) => *slot = Some(sender),
            Err(poisoned) => *poisoned.into_inner() = Some(sender),
        }
        let (ready_sender, ready_receiver) = channel::<std::io::Result<isize>>();
        let thread = thread::Builder::new()
            .name("arca-tray".to_owned())
            .spawn(move || run(ready_sender))
            .map_err(std::io::Error::other)?;
        let window = ready_receiver.recv().map_err(std::io::Error::other)??;
        super::ACTIVE.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(Tray {
            window,
            thread: Some(thread),
        })
    }

    unsafe fn create_window() -> windows::core::Result<HWND> {
        // SAFETY: the caller owns the message loop for this window.
        unsafe {
            let instance = GetModuleHandleW(None)?;
            let class = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                hInstance: instance.into(),
                lpszClassName: w!("ArcaTrayWindow"),
                ..Default::default()
            };
            let _ = RegisterClassW(&class);
            CreateWindowExW(
                Default::default(),
                w!("ArcaTrayWindow"),
                WINDOW_TITLE,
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
        }
    }

    fn run(ready: Sender<std::io::Result<isize>>) {
        // SAFETY: every call below is a documented Win32 call on this thread's
        // own window; the class name is static for the process lifetime.
        let window = match unsafe { create_window() } {
            Ok(window) => window,
            Err(error) => {
                let _ = ready.send(Err(std::io::Error::other(error)));
                return;
            }
        };
        let _ = ready.send(Ok(window.0 as isize));
        // SAFETY: the icon data is fully initialized and refers to this window.
        unsafe {
            let mut data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: window,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: TRAY_CALLBACK,
                hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
                ..Default::default()
            };
            let tooltip = LABELS
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .tooltip;
            for (index, unit) in tooltip.encode_utf16().take(127).enumerate() {
                data.szTip[index] = unit;
            }
            let _ = Shell_NotifyIconW(NIM_ADD, &data);
        }
        // SAFETY: standard message loop for the window created above.
        unsafe {
            let mut message = Default::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    pub(super) fn show_main_window(show: bool) -> bool {
        // SAFETY: enumerating windows and toggling visibility of a window this
        // process owns are documented, side-effect-free Win32 calls.
        unsafe {
            let mut windows = Vec::new();
            let _ = EnumWindows(
                Some(collect_window),
                LPARAM(&mut windows as *mut _ as isize),
            );
            if windows.len() == 1 {
                let command = if show { SW_SHOW } else { SW_HIDE };
                let _ = ShowWindow(windows[0], command);
                if show {
                    let _ = SetForegroundWindow(windows[0]);
                }
                return true;
            }
        }
        false
    }

    unsafe extern "system" fn collect_window(window: HWND, lparam: LPARAM) -> windows::core::BOOL {
        // SAFETY: the pointer comes from show_main_window above.
        unsafe {
            let found = &mut *(lparam.0 as *mut Vec<(HWND, i32)>);
            let mut pid = 0;
            let _ = GetWindowThreadProcessId(window, Some(&mut pid));
            if pid == std::process::id() && IsWindowVisible(window).as_bool() {
                let mut title = [0u16; 64];
                let length = GetWindowTextW(window, &mut title);
                let mut rect = Default::default();
                if length > 0 && GetWindowRect(window, &mut rect).is_ok() {
                    found.push((window, (rect.right - rect.left) * (rect.bottom - rect.top)));
                }
            }
        }
        true.into()
    }

    pub(super) fn stop(window: isize) {
        // SAFETY: the handle belongs to the thread that is still running its
        // message loop until WM_CLOSE destroys it.
        unsafe {
            let data = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: HWND(window as *mut c_void),
                uID: 1,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &data);
            let _ = PostMessageW(
                Some(HWND(window as *mut c_void)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        if let Ok(mut guard) = SENDER.lock() {
            *guard = None;
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use std::sync::mpsc::Sender;

    use super::Tray;
    use super::TrayCommand;

    pub(super) fn start(
        _sender: Sender<TrayCommand>,
        _labels: super::Labels,
    ) -> std::io::Result<Tray> {
        Err(std::io::Error::other(
            "the notification area is only implemented on Windows",
        ))
    }

    pub(super) fn stop(_window: isize) {}

    pub(super) fn show_main_window(_show: bool) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::Labels;

    #[test]
    fn the_menu_speaks_the_language_the_icon_was_started_in() {
        let english = Labels::for_language(arca_core::Language::En);
        assert_eq!(english.open, "Open Arca");
        assert_eq!(english.quit, "Quit Arca");
        assert_eq!(english.tooltip, "Arca — application store");

        let chinese = Labels::for_language(arca_core::Language::ZhCn);
        assert_eq!(chinese.open, "打开 Arca");
        assert_eq!(chinese.quit, "退出 Arca");
        assert_eq!(chinese.tooltip, "Arca — 应用商店");
    }

    #[test]
    fn a_label_is_encoded_as_nul_terminated_utf16() {
        let encoded = super::wide("退出 Arca");
        assert_eq!(encoded.last(), Some(&0));
        assert_eq!(
            encoded.len(),
            "退出 Arca".encode_utf16().count() + 1,
            "one NUL past the text, nothing else"
        );
    }
}
