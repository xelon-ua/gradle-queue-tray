//! What the app remembers, in the registry of the user.

use std::ptr::{null, null_mut};

use windows_sys::Win32::System::Registry::*;

use super::canvas::wide;
use super::paint::INTERVALS;

pub const KEY: &str = "Software\\gradle-queue-tray";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// The seconds between two lines of `gradleq watch`.
    pub interval: u32,
    /// The gradleq the user chose, when the app did not find one.
    pub gradleq: Option<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { interval: 2, gradleq: None }
    }
}

impl Settings {
    pub fn load(key: &str) -> Settings {
        let interval = read(key, "interval").and_then(|v| v.parse().ok()).filter(|v| INTERVALS.contains(v));
        Settings { interval: interval.unwrap_or(2), gradleq: read(key, "gradleq").filter(|path| !path.is_empty()) }
    }

    pub fn save(&self, key: &str) {
        write(key, "interval", &self.interval.to_string());
        write(key, "gradleq", self.gradleq.as_deref().unwrap_or(""));
    }
}

/// Whether the taskbar of the user is dark.
pub fn dark() -> bool {
    let key = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
    let mut light = 1u32;
    let mut size = 4u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide("SystemUsesLightTheme").as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut light as *mut u32).cast(),
            &mut size,
        )
    };
    status == 0 && light == 0
}

fn read(key: &str, name: &str) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buffer) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let length = buffer.iter().position(|c| *c == 0)?;
    (status == 0).then(|| String::from_utf16_lossy(&buffer[..length]))
}

fn write(key: &str, name: &str, value: &str) {
    unsafe {
        let mut handle: HKEY = null_mut();
        let created = RegCreateKeyExW(HKEY_CURRENT_USER, wide(key).as_ptr(), 0, null(), 0, KEY_SET_VALUE, null(), &mut handle, null_mut());
        if created != 0 {
            return;
        }
        let value = wide(value);
        RegSetValueExW(handle, wide(name).as_ptr(), 0, REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32);
        RegCloseKey(handle);
    }
}

/// Forget everything under a key.
pub fn remove(key: &str) {
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr());
        RegDeleteKeyW(HKEY_CURRENT_USER, wide(key).as_ptr());
    }
}
