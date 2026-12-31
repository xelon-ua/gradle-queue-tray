//! A window with the output of a job, which grows while the job runs.

use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::SetWindowTheme;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::core::logtail::{LogTail, LIMIT};

use super::canvas::wide;
use super::theme::Theme;

pub const CLASS: &str = "gradle-queue-tray-output";
/// How many characters the window keeps; the oldest go first.
const KEPT: usize = 4 * LIMIT as usize;
const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_SETLIMITTEXT: u32 = 0x00C5;
const EM_LINESCROLL: u32 = 0x00B6;
const EM_SETMARGINS: u32 = 0x00D3;
const EM_GETFIRSTVISIBLELINE: u32 = 0x00CE;
const ES_MULTILINE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_NOHIDESEL: u32 = 0x0100;
const ES_READONLY: u32 = 0x0800;

struct Output {
    job: u32,
    edit: HWND,
    tail: LogTail,
    font: HFONT,
    brush: HBRUSH,
    theme: Theme,
    /// Read from the log and not shown yet.
    pending: String,
    shown: usize,
    told_skipped: bool,
    done: bool,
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

pub fn open(job: u32, title: &str, path: PathBuf, theme: Theme) -> HWND {
    unsafe {
        let window = CreateWindowExW(
            0,
            wide(CLASS).as_ptr(),
            wide(title).as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        let dpi = GetDpiForWindow(window) as i32;
        SetWindowPos(window, null_mut(), 0, 0, 900 * dpi / 96, 600 * dpi / 96, SWP_NOMOVE | SWP_NOZORDER);
        let dark = i32::from(theme.dark);
        DwmSetWindowAttribute(window, 20, (&dark as *const i32).cast(), 4); // DWMWA_USE_IMMERSIVE_DARK_MODE
        let edit = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY | ES_NOHIDESEL,
            0,
            0,
            0,
            0,
            window,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if theme.dark {
            SetWindowTheme(edit, wide("DarkMode_Explorer").as_ptr(), null());
        }
        let font = CreateFontW(
            -(10 * dpi + 36) / 72,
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
            FIXED_PITCH as _,
            wide("Consolas").as_ptr(),
        );
        SendMessageW(edit, WM_SETFONT, font as WPARAM, 1);
        SendMessageW(edit, EM_SETLIMITTEXT, 0x7fff_fffe, 0);
        let margin = (8 * dpi / 96) as LPARAM;
        SendMessageW(edit, EM_SETMARGINS, 3, margin << 16 | margin);
        let (background, _) = colors(theme);
        let output = Box::new(Output {
            job,
            edit,
            tail: LogTail::new(path),
            font,
            brush: CreateSolidBrush(background),
            theme,
            pending: String::new(),
            shown: 0,
            told_skipped: false,
            done: false,
        });
        SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(output) as isize);
        fit(window);
        SetTimer(window, 1, 500, None);
        read(window);
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
        window
    }
}

/// The colours of the text box, as GDI wants them.
fn colors(theme: Theme) -> (u32, u32) {
    if theme.dark {
        (0x1e1e1e, 0xd4d4d4)
    } else {
        (0xffffff, 0x000000)
    }
}

unsafe fn fit(window: HWND) {
    let output = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Output;
    if output.is_null() {
        return;
    }
    let mut area: RECT = std::mem::zeroed();
    GetClientRect(window, &mut area);
    MoveWindow((*output).edit, 0, 0, area.right, area.bottom, 1);
}

/// Show what is new in the log.
unsafe fn read(window: HWND) {
    let output = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Output;
    if output.is_null() {
        return;
    }
    // The references end before a message is sent: its answer may come back into this window.
    let edit = {
        let output = &mut *output;
        if !output.done {
            let running = super::app::is_unfinished(output.job);
            match output.tail.read(!running) {
                Ok(text) => output.pending.push_str(&text.replace('\n', "\r\n")),
                Err(_) => {
                    output.done = true;
                    if output.shown == 0 && output.pending.is_empty() {
                        output.pending.push_str("The output of this job is not there any more.");
                    }
                }
            }
            output.done |= !running;
            if output.tail.skipped && !output.told_skipped {
                output.told_skipped = true;
                output.pending.insert_str(0, "[the output is long: this is its end]\r\n");
            }
        }
        output.edit
    };
    // Adding text moves the selection away: who selects, to copy, keeps the text still until then.
    let (mut from, mut to) = (0u32, 0u32);
    SendMessageW(edit, EM_GETSEL, &mut from as *mut u32 as WPARAM, &mut to as *mut u32 as LPARAM);
    let selecting = from != to || GetCapture() == edit;
    let (text, drop, first_text) = {
        let output = &mut *output;
        if selecting && output.pending.len() < KEPT {
            return;
        }
        if output.done {
            KillTimer(window, 1);
        }
        let text = std::mem::take(&mut output.pending);
        if text.is_empty() {
            return;
        }
        let added = text.encode_utf16().count();
        output.shown += added;
        let drop = if output.shown > KEPT { output.shown - KEPT / 2 } else { 0 };
        output.shown -= drop;
        (text, drop, output.shown == added)
    };

    // Somebody who reads further up is left where they are.
    let mut bar = SCROLLINFO { cbSize: std::mem::size_of::<SCROLLINFO>() as u32, fMask: SIF_ALL, ..std::mem::zeroed() };
    let follows = first_text || GetScrollInfo(edit, SB_VERT, &mut bar) == 0 || bar.nPos + bar.nPage as i32 >= bar.nMax;
    let first = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
    SendMessageW(edit, WM_SETREDRAW, 0, 0);
    if drop > 0 {
        SendMessageW(edit, EM_SETSEL, 0, drop as LPARAM);
        SendMessageW(edit, EM_REPLACESEL, 0, wide("").as_ptr() as LPARAM);
    }
    let end = GetWindowTextLengthW(edit);
    SendMessageW(edit, EM_SETSEL, end as WPARAM, end as LPARAM);
    SendMessageW(edit, EM_REPLACESEL, 0, wide(&text).as_ptr() as LPARAM);
    SendMessageW(edit, WM_SETREDRAW, 1, 0);
    if follows || drop > 0 {
        SendMessageW(edit, WM_VSCROLL, SB_BOTTOM as WPARAM, 0);
    } else {
        let now = SendMessageW(edit, EM_GETFIRSTVISIBLELINE, 0, 0);
        SendMessageW(edit, EM_LINESCROLL, 0, first - now);
    }
    InvalidateRect(edit, null(), 1);
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_SIZE => {
            fit(window);
            0
        }
        WM_TIMER => {
            read(window);
            0
        }
        WM_SETFOCUS => {
            let output = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Output;
            if !output.is_null() {
                SetFocus((*output).edit);
            }
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let output = GetWindowLongPtrW(window, GWLP_USERDATA) as *const Output;
            if output.is_null() {
                return DefWindowProcW(window, message, wparam, lparam);
            }
            let (background, text) = colors((*output).theme);
            SetBkColor(wparam as HDC, background);
            SetTextColor(wparam as HDC, text);
            (*output).brush as LRESULT
        }
        WM_DESTROY => {
            let output = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut Output;
            if !output.is_null() {
                let output = Box::from_raw(output);
                DeleteObject(output.font);
                DeleteObject(output.brush);
                super::app::output_closed(output.job);
            }
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}
