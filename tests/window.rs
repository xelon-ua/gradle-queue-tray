//! The window for the settings of the queue, as a real window on a home of its own.

use std::fs;
use std::ptr::{null, null_mut};

use gradle_queue_tray::ui::canvas::wide;
use gradle_queue_tray::ui::queue;
use gradle_queue_tray::ui::theme::Theme;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

unsafe fn children(window: HWND, class: &str) -> Vec<HWND> {
    let (mut found, mut last) = (Vec::new(), null_mut());
    loop {
        last = FindWindowExW(window, last, wide(class).as_ptr(), null());
        if last.is_null() {
            return found;
        }
        found.push(last);
    }
}

unsafe fn text(window: HWND) -> String {
    let mut text = [0u16; 300];
    let length = GetWindowTextW(window, text.as_mut_ptr(), text.len() as i32);
    String::from_utf16_lossy(&text[..length as usize])
}

#[test]
fn the_window_shows_the_settings_and_saves_what_is_typed() {
    let home = std::env::temp_dir().join(format!("gradle-queue-tray-window-{}", std::process::id()));
    fs::create_dir_all(&home).unwrap();
    fs::write(home.join("config.json"), r#"{"budget_max": 3, "silent_minutes": 40}"#).unwrap();
    std::env::set_var("GRADLEQ_HOME", &home);
    unsafe {
        queue::register();
        queue::open(Theme::of(true));
        let window = FindWindowW(wide(queue::CLASS).as_ptr(), null());
        assert!(!window.is_null(), "the window is there");
        let boxes = children(window, "EDIT");
        assert_eq!(boxes.iter().map(|edit| text(*edit)).collect::<Vec<_>>(), ["", "", "", "3", ""]);
        let said = *children(window, "STATIC").last().unwrap();

        SetWindowTextW(boxes[0], wide("95").as_ptr());
        SendMessageW(window, WM_COMMAND, IDOK as usize, 0);
        assert_eq!(text(said), "Builds pause above 90%, so they have to start below it, not at 95%.");
        assert!(fs::read_to_string(home.join("config.json")).unwrap().contains("\"budget_max\": 3,"), "nothing is written");

        SetWindowTextW(boxes[0], wide("60").as_ptr());
        SetWindowTextW(boxes[2], wide("2").as_ptr());
        SendMessageW(window, WM_COMMAND, IDOK as usize, 0);
        assert_eq!(text(said), "Saved. The queue works with these settings from now on.");
        let written: serde_json::Value = serde_json::from_str(&fs::read_to_string(home.join("config.json")).unwrap()).unwrap();
        assert_eq!(written, serde_json::json!({"budget_max": 3, "budget_min": 2, "silent_minutes": 40, "start_percent": 60}));

        SendMessageW(window, WM_COMMAND, IDCANCEL as usize, 0);
        assert!(FindWindowW(wide(queue::CLASS).as_ptr(), null()).is_null(), "Close closes it");
    }
    let _ = fs::remove_dir_all(&home);
}
