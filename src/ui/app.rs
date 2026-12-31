//! The app: an icon next to the clock, and the panel that a click on it opens.

use std::cell::RefCell;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OPENFILENAMEW};
use windows_sys::Win32::UI::Controls::SetWindowTheme;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::core::config;
use crate::core::gradleq::{self, Gradleq};
use crate::core::history::History;
use crate::core::snapshot::{may_grow, Job, Snapshot};
use crate::core::text::{self, Badge};
use crate::core::watch::{Connection, Event, Watch};

use super::canvas::{wide, Canvas};
use super::output;
use super::paint::{self, Hit, Layout, PanelState, SettingsPage, INSTALL, KEY, WIDTH};
use super::settings::{self, Settings};
use super::theme::Theme;

const CLASS: &str = "gradle-queue-tray";
const PANEL: &str = "gradle-queue-tray-panel";
const WM_TRAY: u32 = WM_APP + 1;
const WM_NEWS: u32 = WM_APP + 2;
/// Another start of the app asks the running one to show its panel.
const WM_SHOW: u32 = WM_APP + 3;
const WM_HIDE: u32 = WM_APP + 4;
const ICON: u32 = 1;
const MENU_OPEN: usize = 1;
const MENU_QUIT: usize = 2;
const MENU_SETTINGS: usize = 3;
const ES_AUTOHSCROLL: u32 = 0x0080;
const ES_NUMBER: u32 = 0x2000;
const EM_SETMARGINS: u32 = 0x00D3;
const MARGIN: i32 = 12;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

enum News {
    /// From the `gradleq watch` of this generation; an older one has been replaced.
    Watch(u64, Event),
    Cancelled(u32, Result<(), String>),
}

struct App {
    main: HWND,
    panel: HWND,
    settings: Settings,
    settings_key: String,
    connection: Connection,
    snapshot: Option<Snapshot>,
    history: History,
    asking: Option<u32>,
    cancelling: Vec<u32>,
    errors: Vec<(u32, String)>,
    hover: Option<(i32, i32)>,
    tracking: bool,
    layout: Layout,
    dpi: u32,
    max_height: i32,
    work: RECT,
    watch: Option<Watch>,
    generation: u64,
    news: Arc<Mutex<Vec<News>>>,
    badge: Option<Badge>,
    icon: HICON,
    outputs: Vec<(u32, HWND)>,
    /// The page with the settings of the queue, while the panel shows it.
    page: Option<SettingsPage>,
    /// The boxes of that page: children of the panel, gone with it.
    edits: [HWND; 5],
    edit_font: HFONT,
    edit_brush: HBRUSH,
    toggled: Instant,
    taskbar_created: u32,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Look at the app, or change it. Never around a call that sends a message to one of its windows.
fn app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|app| app.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(f)))
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

fn chosen(settings: &Settings) -> Option<String> {
    std::env::var("GRADLEQ").ok().filter(|path| !path.is_empty()).or_else(|| settings.gradleq.clone())
}

impl App {
    fn render(&mut self) -> Canvas {
        let mut canvas = Canvas::new(WIDTH * self.dpi as i32 / 96, self.max_height.max(1), self.dpi);
        let home = gradleq::home().map(|home| home.display().to_string()).unwrap_or_default();
        let state = PanelState {
            connection: &self.connection,
            snapshot: self.snapshot.as_ref(),
            history: &self.history,
            now: now(),
            home: &home,
            interval: self.settings.interval,
            asking: self.asking,
            cancelling: &self.cancelling,
            errors: &self.errors,
            theme: Theme::of(settings::dark()),
            max_height: self.max_height,
            settings: self.page.as_ref(),
        };
        self.layout = paint::panel(&mut canvas, &state, self.hover);
        canvas
    }

    fn job(&self, id: u32) -> Option<&Job> {
        let snapshot = self.snapshot.as_ref()?;
        snapshot.jobs.iter().chain(&snapshot.finished).find(|job| job.id == id)
    }

    fn take(&mut self, news: News) {
        match news {
            News::Watch(generation, _) if generation != self.generation => {}
            News::Watch(_, Event::Snapshot(snapshot)) => {
                let gap = 3.0 * f64::from(self.settings.interval) + 5.0;
                self.history.add(&snapshot.readings, snapshot.time, gap);
                let waits = |id: &u32| snapshot.jobs.iter().any(|job| job.id == *id);
                self.cancelling.retain(waits);
                self.errors.retain(|(id, _)| waits(id));
                self.asking = self.asking.filter(waits);
                self.connection = Connection::Live;
                self.snapshot = Some(*snapshot);
            }
            News::Watch(_, Event::Ended(connection)) => {
                self.connection = connection;
                self.snapshot = None;
                self.asking = None;
            }
            News::Cancelled(id, result) => {
                if let Err(why) = result {
                    self.cancelling.retain(|job| *job != id);
                    self.errors.retain(|(job, _)| *job != id);
                    self.errors.push((id, why));
                }
            }
        }
    }

    fn start_watch(&mut self) {
        self.generation += 1;
        self.connection = Connection::Starting;
        self.snapshot = None;
        let (generation, news, main) = (self.generation, self.news.clone(), self.main as isize);
        let chosen = chosen(&self.settings);
        self.watch = Some(Watch::start(
            move || Gradleq::find(chosen.as_deref()),
            self.settings.interval,
            move |event| {
                news.lock().unwrap().push(News::Watch(generation, event));
                unsafe { PostMessageW(main as HWND, WM_NEWS, 0, 0) };
            },
        ));
    }
}

/// Whether the output of a job may still grow.
pub(super) fn is_unfinished(job: u32) -> bool {
    app(|app| may_grow(app.snapshot.as_ref(), job)).unwrap_or(true)
}

pub(super) fn output_closed(job: u32) {
    app(|app| app.outputs.retain(|(id, _)| *id != job));
}

pub fn run() {
    unsafe {
        let mutex = CreateMutexW(null(), 0, wide("Local\\gradle-queue-tray").as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let running = FindWindowW(wide(CLASS).as_ptr(), null());
            if !running.is_null() {
                let mut process = 0;
                GetWindowThreadProcessId(running, &mut process);
                AllowSetForegroundWindow(process);
                PostMessageW(running, WM_SHOW, 0, 0);
            }
            return;
        }
        let instance = GetModuleHandleW(null());
        let cursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(main_procedure),
            hInstance: instance,
            lpszClassName: wide(CLASS).as_ptr(),
            ..std::mem::zeroed()
        });
        RegisterClassW(&WNDCLASSW {
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(panel_procedure),
            hInstance: instance,
            lpszClassName: wide(PANEL).as_ptr(),
            hCursor: cursor,
            ..std::mem::zeroed()
        });
        output::register();
        let main = CreateWindowExW(
            0,
            wide(CLASS).as_ptr(),
            wide("gradle-queue-tray").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );

        let settings_key = std::env::var("GRADLE_QUEUE_TRAY_SETTINGS").unwrap_or_else(|_| settings::KEY.to_string());
        let mut state = App {
            main,
            panel: null_mut(),
            settings: Settings::load(&settings_key),
            settings_key,
            connection: Connection::Starting,
            snapshot: None,
            history: History::default(),
            asking: None,
            cancelling: Vec::new(),
            errors: Vec::new(),
            hover: None,
            tracking: false,
            layout: Layout::default(),
            dpi: 96,
            max_height: 800,
            work: std::mem::zeroed(),
            watch: None,
            generation: 0,
            news: Arc::new(Mutex::new(Vec::new())),
            badge: None,
            icon: null_mut(),
            outputs: Vec::new(),
            page: None,
            edits: [null_mut(); 5],
            edit_font: null_mut(),
            edit_brush: null_mut(),
            toggled: Instant::now() - Duration::from_secs(1),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        state.start_watch();
        APP.with(|app| *app.borrow_mut() = Some(state));
        show_icon(true);

        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            // Tab, Enter and Escape among the boxes of the settings.
            let panel = app(|app| if app.page.is_some() { app.panel } else { null_mut() }).unwrap_or(null_mut());
            if !panel.is_null() && IsDialogMessageW(panel, &message) != 0 {
                continue;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        // Its `gradleq watch` ends with the thread that reads it.
        APP.with(|app| app.borrow_mut().take());
    }
}

/// An icon out of a picture: what is in the colour of `KEY` is not icon.
fn icon_of(badge: &Badge) -> HICON {
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON).max(16);
        let mut picture = paint::badge(size, badge);
        for pixel in picture.pixels_mut() {
            *pixel = if *pixel & 0xff_ffff == KEY { 0 } else { *pixel | 0xff00_0000 };
        }
        let mask = CreateBitmap(size, size, 1, 1, null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: picture.bitmap() };
        let icon = CreateIconIndirect(&info);
        DeleteObject(mask);
        icon
    }
}

/// Put the icon next to the clock, or bring it up to date.
fn show_icon(add: bool) {
    let Some((main, connection, snapshot, before, old)) =
        app(|app| (app.main, app.connection.clone(), app.snapshot.clone(), app.badge, app.icon))
    else {
        return;
    };
    let badge = Badge::new(&connection, snapshot.as_ref());
    if !add && before == Some(badge) {
        return;
    }
    unsafe {
        let icon = icon_of(&badge);
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = main;
        data.uID = ICON;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = icon;
        for (to, from) in data.szTip.iter_mut().zip(badge.text().encode_utf16().take(127)) {
            *to = from;
        }
        if add {
            Shell_NotifyIconW(NIM_ADD, &data);
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
        } else {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        }
        if !old.is_null() {
            DestroyIcon(old);
        }
        app(|app| {
            app.badge = Some(badge);
            app.icon = icon;
        });
    }
}

/// Where the icon is, or failing that the mouse.
fn anchor(main: HWND) -> RECT {
    unsafe {
        let id = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: main,
            uID: ICON,
            guidItem: std::mem::zeroed(),
        };
        let mut place: RECT = std::mem::zeroed();
        if Shell_NotifyIconGetRect(&id, &mut place) != 0 {
            let mut mouse = POINT { x: 0, y: 0 };
            GetCursorPos(&mut mouse);
            place = RECT { left: mouse.x, top: mouse.y, right: mouse.x, bottom: mouse.y };
        }
        place
    }
}

fn open_panel() {
    let Some(main) = app(|app| app.main) else { return };
    unsafe {
        let icon = anchor(main);
        let monitor =
            MonitorFromPoint(POINT { x: (icon.left + icon.right) / 2, y: (icon.top + icon.bottom) / 2 }, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut dpi_y) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
        let work = info.rcWork;
        let margin = MARGIN * dpi as i32 / 96;
        let Some(height) = app(|app| {
            app.dpi = dpi;
            app.work = work;
            app.max_height = work.bottom - work.top - 2 * margin;
            app.hover = None;
            app.asking = None;
            app.render();
            app.layout.height
        }) else {
            return;
        };
        let width = WIDTH * dpi as i32 / 96;
        let x = ((icon.left + icon.right) / 2 - width / 2).clamp(work.left + margin, (work.right - width - margin).max(work.left + margin));
        let y = (icon.top - height - margin).clamp(work.top + margin, (work.bottom - height - margin).max(work.top + margin));
        let panel = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            wide(PANEL).as_ptr(),
            wide("Gradle queue").as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        let round = 2i32; // DWMWCP_ROUND
        DwmSetWindowAttribute(panel, 33, (&round as *const i32).cast(), 4); // DWMWA_WINDOW_CORNER_PREFERENCE
        app(|app| {
            app.panel = panel;
            app.toggled = Instant::now();
        });
        ShowWindow(panel, SW_SHOW);
        SetForegroundWindow(panel);
        SetTimer(panel, 1, 1000, None);
    }
}

fn close_panel() {
    if let Some(panel) = app(|app| std::mem::replace(&mut app.panel, null_mut())) {
        if !panel.is_null() {
            app(|app| app.toggled = Instant::now());
            unsafe { DestroyWindow(panel) };
        }
    }
}

fn toggle_panel() {
    // A click on the icon first takes the focus from the panel, which closes it: that click is not one to open it.
    let Some((open, fresh)) = app(|app| (!app.panel.is_null(), app.toggled.elapsed() < Duration::from_millis(300))) else { return };
    if fresh {
        return;
    }
    if open {
        close_panel();
    } else {
        open_panel();
    }
}

/// Paint the panel anew, as high as it now has to be, with its lower edge where it was.
fn refresh_panel() {
    let Some((panel, height, work, dpi)) = app(|app| {
        if app.panel.is_null() {
            return None;
        }
        app.render();
        Some((app.panel, app.layout.height, app.work, app.dpi))
    })
    .flatten() else {
        return;
    };
    unsafe {
        let mut place: RECT = std::mem::zeroed();
        GetWindowRect(panel, &mut place);
        if place.bottom - place.top != height {
            let margin = MARGIN * dpi as i32 / 96;
            let y = (place.bottom - height).clamp(work.top + margin, (work.bottom - height - margin).max(work.top + margin));
            SetWindowPos(panel, null_mut(), place.left, y, place.right - place.left, height, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        InvalidateRect(panel, null(), 0);
    }
    place_edits();
}

fn machine() -> [u32; 5] {
    let cores = std::thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
    let mut memory = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..unsafe { std::mem::zeroed() } };
    unsafe { GlobalMemoryStatusEx(&mut memory) };
    config::defaults(cores, memory.ullTotalPhys >> 30)
}

/// GDI wants the colours the other way round.
fn bgr(color: u32) -> u32 {
    (color & 0xff) << 16 | (color & 0xff00) | (color >> 16) & 0xff
}

/// Turn the panel to the settings of the queue, with a box for each.
fn open_settings() {
    let Some((panel, dpi)) = app(|app| (app.panel, app.dpi as i32)) else { return };
    if panel.is_null() || app(|app| app.page.is_some()) == Some(true) {
        return;
    }
    let defaults = machine();
    let (typed, said) = match config::read(&config::path()) {
        Ok(file) => (config::shown(&file, &defaults), None),
        Err(said) => (config::shown(&Default::default(), &defaults), Some(said)),
    };
    let theme = Theme::of(settings::dark());
    unsafe {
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
        let mut edits = [null_mut(); 5];
        for (edit, text) in edits.iter_mut().zip(&typed) {
            *edit = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_TABSTOP | ES_NUMBER | ES_AUTOHSCROLL,
                0,
                0,
                0,
                0,
                panel,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(*edit, WM_SETFONT, font as WPARAM, 0);
            let margin = (4 * dpi / 96) as LPARAM;
            SendMessageW(*edit, EM_SETMARGINS, 3, margin << 16 | margin);
            if theme.dark {
                SetWindowTheme(*edit, wide("DarkMode_Explorer").as_ptr(), null());
            }
        }
        app(|app| {
            app.page = Some(SettingsPage { defaults, said });
            app.edits = edits;
            app.edit_font = font;
            app.edit_brush = CreateSolidBrush(bgr(theme.raised));
            app.asking = None;
        });
        refresh_panel();
        for edit in edits {
            ShowWindow(edit, SW_SHOW);
        }
        SetFocus(edits[0]);
    }
}

/// Back to the queue; what was typed and not saved is dropped.
fn close_settings() {
    let Some((edits, font, brush)) = app(|app| {
        app.page = None;
        (
            std::mem::replace(&mut app.edits, [null_mut(); 5]),
            std::mem::replace(&mut app.edit_font, null_mut()),
            std::mem::replace(&mut app.edit_brush, null_mut()),
        )
    }) else {
        return;
    };
    unsafe {
        for edit in edits {
            if !edit.is_null() {
                DestroyWindow(edit);
            }
        }
        DeleteObject(font);
        DeleteObject(brush);
    }
}

fn save_settings() -> Result<(), String> {
    let (edits, defaults) = app(|app| (app.edits, app.page.as_ref().map(|page| page.defaults))).ok_or("The panel is closed.")?;
    let defaults = defaults.ok_or("The settings are closed.")?;
    let typed = edits.map(|edit| {
        let mut text = [0u16; 32];
        let length = unsafe { GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32) };
        String::from_utf16_lossy(&text[..length as usize])
    });
    let typed = [typed[0].as_str(), typed[1].as_str(), typed[2].as_str(), typed[3].as_str(), typed[4].as_str()];
    let path = config::path();
    let mut file = config::read(&path)?;
    config::change(&mut file, &typed, &defaults)?;
    config::write(&path, &file).map_err(|e| format!("config.json could not be written: {e}"))
}

/// The boxes follow the picture of the panel, which is laid out anew for every look.
fn place_edits() {
    let Some((edits, boxes)) = app(|app| (app.edits, app.layout.boxes.clone())) else { return };
    for (edit, area) in edits.iter().zip(boxes) {
        if !edit.is_null() {
            let inset = (area.h - area.h * 2 / 3) / 2;
            unsafe { MoveWindow(*edit, area.x + 2, area.y + inset, area.w - 4, area.h - 2 * inset, 1) };
        }
    }
}

fn open_output(job: u32) {
    let Some(found) = app(|app| {
        let open = app.outputs.iter().find(|(id, _)| *id == job).map(|(_, window)| *window);
        let home = gradleq::home().map(|home| home.display().to_string()).unwrap_or_default();
        let job = app.job(job)?;
        let title = format!("Job {} · {} · {}", job.id, text::path(&job.dir, &home), text::command(job));
        Some((open, title, PathBuf::from(&job.output)))
    })
    .flatten() else {
        return;
    };
    close_panel();
    match found {
        (Some(window), _, _) => unsafe {
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window);
        },
        (None, title, path) => {
            let window = output::open(job, &title, path, Theme::of(settings::dark()));
            app(|app| app.outputs.push((job, window)));
        }
    }
}

fn cancel(job: u32) {
    let Some((chosen, news, main)) = app(|app| {
        app.asking = None;
        app.errors.retain(|(id, _)| *id != job);
        app.cancelling.push(job);
        (chosen(&app.settings), app.news.clone(), app.main as isize)
    }) else {
        return;
    };
    std::thread::spawn(move || {
        let result = match Gradleq::find(chosen.as_deref()) {
            Some(gradleq) => gradleq.cancel(job),
            None => Err("gradleq was not found".to_string()),
        };
        news.lock().unwrap().push(News::Cancelled(job, result));
        unsafe { PostMessageW(main as HWND, WM_NEWS, 0, 0) };
    });
}

/// Ask the user where gradleq is.
fn choose() {
    close_panel();
    let Some(main) = app(|app| app.main) else { return };
    let mut path = [0u16; 1024];
    let filter: Vec<u16> = "gradleq\0gradleq;gradleq.*\0All files\0*.*\0\0".encode_utf16().collect();
    let title = wide("Choose gradleq");
    let chosen = unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = main;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = path.as_mut_ptr();
        dialog.nMaxFile = path.len() as u32;
        dialog.lpstrTitle = title.as_ptr();
        dialog.Flags = OFN_FILEMUSTEXIST | OFN_HIDEREADONLY;
        GetOpenFileNameW(&mut dialog) != 0
    };
    if chosen {
        let length = path.iter().position(|c| *c == 0).unwrap_or(0);
        app(|app| {
            app.settings.gradleq = Some(String::from_utf16_lossy(&path[..length]));
            app.settings.save(&app.settings_key);
            app.start_watch();
        });
        show_icon(false);
    }
}

fn act(hit: Hit) {
    match hit {
        Hit::Output(job) => open_output(job),
        Hit::Cancel(job) => {
            app(|app| app.asking = Some(job));
        }
        Hit::Keep => {
            app(|app| app.asking = None);
        }
        Hit::Confirm(job) => cancel(job),
        Hit::Interval(seconds) => {
            app(|app| {
                if app.settings.interval != seconds {
                    app.settings.interval = seconds;
                    app.settings.save(&app.settings_key);
                    app.start_watch();
                }
            });
            show_icon(false);
        }
        Hit::Quit => {
            if let Some(main) = app(|app| app.main) {
                unsafe { DestroyWindow(main) };
            }
            return;
        }
        Hit::Choose => choose(),
        Hit::Settings => {
            open_settings();
            return;
        }
        Hit::Back => close_settings(),
        Hit::Defaults => {
            let Some((edits, Some(defaults))) = app(|app| (app.edits, app.page.as_ref().map(|page| page.defaults))) else { return };
            for (edit, default) in edits.iter().zip(defaults) {
                unsafe { SetWindowTextW(*edit, wide(&default.to_string()).as_ptr()) };
            }
        }
        Hit::Save => match save_settings() {
            Ok(()) => close_settings(),
            Err(said) => {
                app(|app| {
                    if let Some(page) = app.page.as_mut() {
                        page.said = Some(said);
                    }
                });
            }
        },
        Hit::File => unsafe {
            let path = config::path();
            if !path.exists() {
                let _ = config::write(&path, &Default::default());
            }
            let file = wide(&path.to_string_lossy());
            ShellExecuteW(null_mut(), wide("open").as_ptr(), wide("notepad.exe").as_ptr(), file.as_ptr(), null(), SW_SHOWNORMAL);
        },
        Hit::Install => unsafe {
            ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(INSTALL).as_ptr(), null(), null(), SW_SHOWNORMAL);
        },
    }
    refresh_panel();
}

fn menu(main: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, MENU_OPEN, wide("Show the queue").as_ptr());
        AppendMenuW(menu, MF_STRING, MENU_SETTINGS, wide("Settings of the queue…").as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, MENU_QUIT, wide("Quit").as_ptr());
        let mut mouse = POINT { x: 0, y: 0 };
        GetCursorPos(&mut mouse);
        // Without this the menu stays when the user clicks somewhere else.
        SetForegroundWindow(main);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, mouse.x, mouse.y, 0, main, null());
        DestroyMenu(menu);
        match chosen as usize {
            MENU_OPEN => open_panel(),
            MENU_SETTINGS => {
                open_panel();
                open_settings();
            }
            MENU_QUIT => {
                DestroyWindow(main);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn main_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_TRAY => {
            match (lparam & 0xffff) as u32 {
                NIN_SELECT | NIN_KEYSELECT => toggle_panel(),
                WM_CONTEXTMENU => {
                    close_panel();
                    menu(window);
                }
                _ => {}
            }
            0
        }
        WM_NEWS => {
            let news = app(|app| std::mem::take(&mut *app.news.lock().unwrap())).unwrap_or_default();
            for one in news {
                app(|app| app.take(one));
            }
            show_icon(false);
            refresh_panel();
            0
        }
        WM_SHOW => {
            if app(|app| app.panel.is_null()) == Some(true) {
                open_panel();
            }
            0
        }
        WM_HIDE => {
            // Only when the focus has really gone: a window of the app's own may have taken it and given it back.
            let panel = app(|app| app.panel).unwrap_or(null_mut());
            if !panel.is_null() && GetForegroundWindow() != panel {
                close_panel();
            }
            0
        }
        WM_DESTROY => {
            close_panel();
            let mut data: NOTIFYICONDATAW = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = window;
            data.uID = ICON;
            Shell_NotifyIconW(NIM_DELETE, &data);
            for (_, output) in app(|app| app.outputs.clone()).unwrap_or_default() {
                DestroyWindow(output);
            }
            PostQuitMessage(0);
            0
        }
        // Explorer has started again, and knows no icon of ours.
        _ if app(|app| app.taskbar_created) == Some(message) => {
            show_icon(true);
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16))
}

unsafe extern "system" fn panel_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = std::mem::zeroed();
            let target = BeginPaint(window, &mut paint);
            if let Some(canvas) = app(|app| app.render()) {
                let mut area: RECT = std::mem::zeroed();
                GetClientRect(window, &mut area);
                canvas.show(target, area.bottom);
            }
            EndPaint(window, &paint);
            0
        }
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            refresh_panel();
            0
        }
        WM_MOUSEMOVE => {
            let track = app(|app| {
                app.hover = Some(point(lparam));
                !std::mem::replace(&mut app.tracking, true)
            });
            if track == Some(true) {
                let mut event = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut event);
            }
            InvalidateRect(window, null(), 0);
            0
        }
        0x02A3 => {
            // WM_MOUSELEAVE
            app(|app| {
                app.hover = None;
                app.tracking = false;
            });
            InvalidateRect(window, null(), 0);
            0
        }
        WM_LBUTTONUP => {
            if let Some(hit) = app(|app| app.layout.hit(point(lparam)).cloned()).flatten() {
                act(hit);
            }
            0
        }
        WM_KEYDOWN if wparam == VK_ESCAPE as usize => {
            close_panel();
            0
        }
        // Enter and Escape among the boxes of the settings.
        WM_COMMAND if lparam == 0 && wparam == IDOK as usize => {
            act(Hit::Save);
            0
        }
        WM_COMMAND if lparam == 0 && wparam == IDCANCEL as usize => {
            act(Hit::Back);
            0
        }
        WM_CTLCOLOREDIT => {
            let theme = Theme::of(settings::dark());
            SetBkColor(wparam as HDC, bgr(theme.raised));
            SetTextColor(wparam as HDC, bgr(theme.text));
            app(|app| app.edit_brush).unwrap_or(null_mut()) as LRESULT
        }
        WM_ACTIVATE if wparam & 0xffff == 0 => {
            if let Some(main) = app(|app| app.main) {
                PostMessageW(main, WM_HIDE, 0, 0);
            }
            0
        }
        WM_DESTROY => {
            app(|app| {
                if app.panel == window {
                    app.panel = null_mut();
                }
                // Its boxes go with the window.
                app.page = None;
                app.edits = [null_mut(); 5];
                DeleteObject(std::mem::replace(&mut app.edit_font, null_mut()));
                DeleteObject(std::mem::replace(&mut app.edit_brush, null_mut()));
                app.tracking = false;
            });
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}
