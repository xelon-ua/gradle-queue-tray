#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    gradle_queue_tray::ui::app::run();
    #[cfg(not(windows))]
    eprintln!("gradle-queue-tray is for Windows. On a Mac there is gradle-queue-bar.");
}
