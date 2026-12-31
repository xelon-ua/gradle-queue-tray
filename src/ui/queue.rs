//! A window for the settings of the queue: the load to start and to pause at, how many builds, how many workers.

use std::cell::Cell;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::UI::Controls::SetWindowTheme;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::core::config::{self, FIELDS};

use super::canvas::wide;
use super::theme::Theme;

pub const CLASS: &str = "gradle-queue-tray-queue";
const SAVE: usize = IDOK as usize;
const CLOSE: usize = IDCANCEL as usize;
const DEFAULTS: usize = 100;
const FILE: usize = 101;
const ES_AUTOHSCROLL: u32 = 0x0080;
const ES_NUMBER: u32 = 0x2000;
const BS_DEFPUSHBUTTON: u32 = 0x0001;
const HINT: &str = "An empty box leaves the setting to the queue. The queue takes a change at once.";

struct Window {
    path: PathBuf,
    edits: [HWND; 5],
    said: HWND,
    defaults: [u32; 5],
    font: HFONT,
    back: HBRUSH,
    boxes: HBRUSH,
    theme: Theme,
}

thread_local! {
    static OPEN: Cell<HWND> = const { Cell::new(null_mut()) };
}

pub fn register() {
    unsafe {
        let name = wide(CLASS);
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
    }
}

/// Tab, Enter and Escape of the window, which a plain window does not have.
pub fn handles(message: &MSG) -> bool {
    let window = OPEN.with(Cell::get);
    !window.is_null() && unsafe { IsDialogMessageW(window, message) } != 0
}

fn machine() -> [u32; 5] {
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
    let mut memory = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..unsafe { std::mem::zeroed() } };
    unsafe { GlobalMemoryStatusEx(&mut memory) };
    config::defaults(cores, memory.ullTotalPhys >> 30)
}

pub fn open(theme: Theme) {
    let already = OPEN.with(Cell::get);
    if !already.is_null() {
        unsafe { SetForegroundWindow(already) };
        return;
    }
    unsafe {
        let instance = GetModuleHandleW(null());
        let window = CreateWindowExW(
            0,
            wide(CLASS).as_ptr(),
            wide("Gradle queue: settings").as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        let dpi = GetDpiForWindow(window) as i32;
        let px = |n: i32| n * dpi / 96;
        let mut frame = RECT { left: 0, top: 0, right: px(520), bottom: px(284) };
        AdjustWindowRectEx(&mut frame, WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU, 0, 0);
        SetWindowPos(window, null_mut(), 0, 0, frame.right - frame.left, frame.bottom - frame.top, SWP_NOMOVE | SWP_NOZORDER);
        let dark = i32::from(theme.dark);
        DwmSetWindowAttribute(window, 20, (&dark as *const i32).cast(), 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
        let font = CreateFontW(
            -(9 * dpi + 36) / 72,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET as _,
            0,
            0,
            CLEARTYPE_QUALITY as _,
            0,
            wide("Segoe UI").as_ptr(),
        );
        let child = |class: &str, text: &str, style: u32, at: (i32, i32, i32, i32), id: usize| {
            let control = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                px(at.0),
                px(at.1),
                px(at.2),
                px(at.3),
                window,
                id as HMENU,
                instance,
                null(),
            );
            SendMessageW(control, WM_SETFONT, font as WPARAM, 1);
            if theme.dark && class != "STATIC" {
                SetWindowTheme(control, wide("DarkMode_Explorer").as_ptr(), null());
            }
            control
        };
        let path = config::path();
        let defaults = machine();
        let (file, trouble) = match config::read(&path) {
            Ok(file) => (file, None),
            Err(said) => (Default::default(), Some(said)),
        };
        let typed = config::typed(&file);
        let mut edits = [null_mut(); 5];
        for (i, (_, label)) in FIELDS.iter().enumerate() {
            let y = 16 + 34 * i as i32;
            child("STATIC", label, 0, (18, y + 4, 226, 20), 0);
            edits[i] = child("EDIT", &typed[i], WS_TABSTOP | WS_BORDER | ES_NUMBER | ES_AUTOHSCROLL, (250, y, 64, 25), 0);
            let unit = if i < 2 { "% of CPU or memory, " } else { "" };
            child("STATIC", &format!("{unit}default {}", defaults[i]), 0, (324, y + 4, 190, 20), 0);
        }
        let said = child("STATIC", trouble.as_deref().unwrap_or(HINT), 0, (18, 190, 484, 38), 0);
        child("BUTTON", "Open the file", WS_TABSTOP, (18, 240, 110, 28), FILE);
        child("BUTTON", "Defaults", WS_TABSTOP, (256, 240, 78, 28), DEFAULTS);
        child("BUTTON", "Save", WS_TABSTOP | BS_DEFPUSHBUTTON, (342, 240, 78, 28), SAVE);
        child("BUTTON", "Close", WS_TABSTOP, (428, 240, 74, 28), CLOSE);
        let (back, boxes) = if theme.dark { (0x202020, 0x2d2d2d) } else { (GetSysColor(COLOR_BTNFACE), 0xffffff) };
        let state =
            Box::new(Window { path, edits, said, defaults, font, back: CreateSolidBrush(back), boxes: CreateSolidBrush(boxes), theme });
        SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(state) as isize);
        OPEN.with(|open| open.set(window));
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
        SetFocus(edits[0]);
    }
}

unsafe fn say(state: &Window, text: &str) {
    SetWindowTextW(state.said, wide(text).as_ptr());
}

unsafe fn save(state: &Window) {
    let typed: Vec<String> = state
        .edits
        .iter()
        .map(|edit| {
            let mut text = [0u16; 32];
            let length = GetWindowTextW(*edit, text.as_mut_ptr(), text.len() as i32);
            String::from_utf16_lossy(&text[..length as usize])
        })
        .collect();
    let typed = [typed[0].as_str(), typed[1].as_str(), typed[2].as_str(), typed[3].as_str(), typed[4].as_str()];
    let done = config::read(&state.path).and_then(|mut file| {
        config::change(&mut file, &typed, &state.defaults)?;
        config::write(&state.path, &file).map_err(|e| format!("config.json could not be written: {e}"))
    });
    match done {
        Ok(()) => say(state, "Saved. The queue works with these settings from now on."),
        Err(said) => say(state, &said),
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Window;
    match message {
        WM_COMMAND if !state.is_null() => {
            let state = &*state;
            match wparam & 0xffff {
                SAVE => save(state),
                DEFAULTS => {
                    for edit in state.edits {
                        SetWindowTextW(edit, wide("").as_ptr());
                    }
                    say(state, "Every box is empty now: Save leaves these settings to the queue.");
                }
                FILE => {
                    if !state.path.exists() {
                        let _ = config::write(&state.path, &Default::default());
                    }
                    let file = wide(&state.path.to_string_lossy());
                    ShellExecuteW(window, wide("open").as_ptr(), wide("notepad.exe").as_ptr(), file.as_ptr(), null(), SW_SHOWNORMAL);
                }
                CLOSE => {
                    DestroyWindow(window);
                }
                _ => {}
            }
            0
        }
        WM_ERASEBKGND if !state.is_null() => {
            let mut area: RECT = std::mem::zeroed();
            GetClientRect(window, &mut area);
            FillRect(wparam as HDC, &area, (*state).back);
            1
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN if !state.is_null() => {
            let state = &*state;
            let boxed = message == WM_CTLCOLOREDIT;
            let (back, text) = match (state.theme.dark, boxed) {
                (true, true) => (0x2d2d2d, 0xf0f0f0),
                (true, false) => (0x202020, 0xe0e0e0),
                (false, true) => (0xffffff, 0x000000),
                (false, false) => (GetSysColor(COLOR_BTNFACE), 0x000000),
            };
            SetBkColor(wparam as HDC, back);
            SetTextColor(wparam as HDC, text);
            (if boxed { state.boxes } else { state.back }) as LRESULT
        }
        WM_DESTROY => {
            let state = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut Window;
            if !state.is_null() {
                let state = Box::from_raw(state);
                DeleteObject(state.font);
                DeleteObject(state.back);
                DeleteObject(state.boxes);
            }
            OPEN.with(|open| open.set(null_mut()));
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}
