//! What the panel and the icon look like: a picture as a function of the state of the queue. The same
//! code paints the window, the icon and the pictures of the tests.

use crate::core::config::FIELDS;
use crate::core::history::{History, SPAN};
use crate::core::snapshot::{Job, Snapshot};
use crate::core::text::{self, Badge, Shown};
use crate::core::watch::Connection;

use super::canvas::{Align, Canvas, Font, Rect};
use super::theme::Theme;

/// The width of the panel at 96 dots per inch.
pub const WIDTH: i32 = 440;
/// The seconds between two lines of `gradleq watch` that can be chosen.
pub const INTERVALS: [u32; 5] = [1, 2, 5, 10, 30];
/// How many finished jobs are shown.
pub const FINISHED: usize = 5;
pub const INSTALL: &str = "https://github.com/xelon-ua/gradle-queue#install";

pub struct PanelState<'a> {
    pub connection: &'a Connection,
    pub snapshot: Option<&'a Snapshot>,
    pub history: &'a History,
    /// Seconds since 1970, by the clock the snapshots are made with.
    pub now: f64,
    pub home: &'a str,
    pub interval: u32,
    /// The job whose cancelling waits for a yes.
    pub asking: Option<u32>,
    pub cancelling: &'a [u32],
    /// What `gradleq cancel` said about a job.
    pub errors: &'a [(u32, String)],
    pub theme: Theme,
    /// The panel is no higher than this many pixels; jobs that do not fit are counted.
    pub max_height: i32,
    /// The page with the settings of the queue is open instead of the queue.
    pub settings: Option<&'a SettingsPage>,
}

pub struct SettingsPage {
    /// What the queue takes for a setting the file does not name.
    pub defaults: [u32; 5],
    /// Why the settings were not read or not saved.
    pub said: Option<String>,
}

/// What a click does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hit {
    /// Show the output of a job.
    Output(u32),
    /// Ask whether to cancel.
    Cancel(u32),
    Confirm(u32),
    Keep,
    Interval(u32),
    Quit,
    Settings,
    /// Leave the settings as they are.
    Back,
    Save,
    /// Empty every box.
    Defaults,
    /// Open the file of the settings in an editor.
    File,
    Choose,
    Install,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Layout {
    pub height: i32,
    /// Later ones lie on top of earlier ones.
    pub hits: Vec<(Rect, Hit)>,
    /// Unfinished jobs that did not fit.
    pub hidden: usize,
    /// Where the boxes of the settings are, in the order of `config::FIELDS`.
    pub boxes: Vec<Rect>,
}

impl Layout {
    pub fn hit(&self, point: (i32, i32)) -> Option<&Hit> {
        self.hits.iter().rev().find(|(rect, _)| rect.contains(point)).map(|(_, hit)| hit)
    }

    pub fn rect(&self, hit: &Hit) -> Option<Rect> {
        self.hits.iter().find(|(_, h)| h == hit).map(|(rect, _)| *rect)
    }
}

enum Button {
    Plain,
    Selected,
    Danger,
}

struct Painter<'a> {
    canvas: &'a mut Canvas,
    theme: Theme,
    hover: Option<(i32, i32)>,
    layout: Layout,
    y: i32,
}

impl Painter<'_> {
    fn px(&self, length: i32) -> i32 {
        self.canvas.px(length)
    }

    fn left(&self) -> i32 {
        self.px(16)
    }

    fn inner(&self) -> i32 {
        self.canvas.width - 2 * self.px(16)
    }

    fn hovered(&self, rect: Rect) -> bool {
        self.hover.is_some_and(|point| rect.contains(point))
    }

    fn line(&mut self, text: &str, font: Font, color: u32, align: Align) {
        let height = self.px(20);
        let rect = Rect::new(self.left(), self.y, self.inner(), height);
        self.canvas.text(text, rect, font, color, align);
        self.y += height;
    }

    fn wrapped(&mut self, text: &str, font: Font, color: u32) {
        let height = self.canvas.measure_wrapped(text, font, self.inner());
        let rect = Rect::new(self.left(), self.y, self.inner(), height);
        self.canvas.text_wrapped(text, rect, font, color);
        self.y += height;
    }

    fn separator(&mut self) {
        let width = self.canvas.width;
        self.canvas.fill(Rect::new(0, self.y, width, 1), self.theme.border);
        self.y += 1;
    }

    fn button(&mut self, rect: Rect, label: &str, kind: Button, hit: Hit) {
        let t = self.theme;
        let hovered = self.hovered(rect);
        let (fill, border, text) = match kind {
            Button::Plain => (if hovered { t.hover } else { t.raised }, t.border, t.text),
            Button::Selected => (t.accent, t.accent, if t.dark { 0x000000 } else { 0xffffff }),
            Button::Danger => (if hovered { 0xa50e0e } else { 0xc5221f }, 0xc5221f, 0xffffff),
        };
        let radius = self.px(4);
        self.canvas.round(rect, radius, fill, border);
        self.canvas.text(label, rect, Font::Body, text, Align::Center);
        self.layout.hits.push((rect, hit));
    }

    /// Buttons from the right edge to the left, as wide as their words.
    fn buttons(&mut self, buttons: Vec<(&str, Button, Hit)>) {
        let (height, gap, pad) = (self.px(26), self.px(8), self.px(12));
        let mut right = self.left() + self.inner();
        for (label, kind, hit) in buttons {
            let width = self.canvas.measure(label, Font::Body).0 + 2 * pad;
            self.button(Rect::new(right - width, self.y, width, height), label, kind, hit);
            right -= width + gap;
        }
        self.y += height;
    }

    fn state_color(&self, job: &Job) -> u32 {
        let t = self.theme;
        match text::state(job) {
            "running" | "serving" | "succeeded" => t.good,
            "paused" => t.warning,
            "lost" | "failed" => t.critical,
            _ => t.secondary,
        }
    }

    fn job(&mut self, job: &Job, state: &PanelState) {
        let t = self.theme;
        let (left, inner, line) = (self.left(), self.inner(), self.px(20));
        let top = self.y;
        let note = text::note(job);
        let lines = if note.is_empty() { 2 } else { 3 };
        let row = Rect::new(0, top, self.canvas.width, lines * line + self.px(10));
        let asking = state.asking == Some(job.id);
        if self.hovered(row) && !asking {
            self.canvas.fill(row, t.hover);
        }
        self.layout.hits.push((row, Hit::Output(job.id)));
        self.y += self.px(5);

        let name = text::state(job).to_string();
        let since = if job.is_finished() {
            job.started.zip(job.finished).map(|(started, finished)| finished - started)
        } else {
            Some(state.now - job.started.unwrap_or(job.created))
        };
        let width = self.canvas.measure(&name, Font::Strong).0;
        let color = self.state_color(job);
        self.canvas.text(&name, Rect::new(left, self.y, width, line), Font::Strong, color, Align::Left);
        let mut rest = format!("job {}", job.id);
        if let Some(since) = since {
            rest = format!("{rest} · {}", text::duration(since));
        }
        if let Some(owner) = job.owner.as_deref().filter(|owner| !owner.is_empty()) {
            rest = format!("{rest} · {owner}");
        }
        let gap = self.px(8);
        self.canvas.text(
            &rest,
            Rect::new(left + width + gap, self.y, inner - width - gap - self.px(90), line),
            Font::Body,
            t.secondary,
            Align::Left,
        );
        if state.cancelling.contains(&job.id) {
            self.canvas.text("Cancelling", Rect::new(left, self.y, inner, line), Font::Body, t.secondary, Align::Right);
        } else if !job.is_finished() && !asking {
            let size = self.px(22);
            let cross = Rect::new(left + inner - size, self.y - self.px(1), size, size);
            if self.hovered(cross) {
                let radius = self.px(4);
                self.canvas.round(cross, radius, t.raised, t.border);
            }
            let color = if self.hovered(cross) { t.critical } else { t.secondary };
            // Drawn, because the sign of a font comes out as a coloured emoji on some systems.
            let (cx, cy, arm) = (cross.x + cross.w / 2, cross.y + cross.h / 2, self.px(4));
            let width = self.px(1).max(1);
            self.canvas.line(&[(cx - arm, cy - arm), (cx + arm + 1, cy + arm + 1)], color, width);
            self.canvas.line(&[(cx - arm, cy + arm), (cx + arm + 1, cy - arm - 1)], color, width);
            self.layout.hits.push((cross, Hit::Cancel(job.id)));
        }
        self.y += line;

        let path = text::path(&job.dir, state.home);
        let width = self.canvas.measure(&path, Font::Body).0.min(inner * 3 / 5);
        self.canvas.text(&path, Rect::new(left, self.y, width, line), Font::Body, t.text, Align::Left);
        let command = text::command(job);
        self.canvas.text(&command, Rect::new(left + width + gap, self.y, inner - width - gap, line), Font::Body, t.secondary, Align::Left);
        self.y += line;
        if !note.is_empty() {
            self.line(&note, Font::Small, t.secondary, Align::Left);
        }
        self.y += self.px(5);

        if asking {
            let label = format!("Cancel job {}", job.id);
            self.buttons(vec![(&label, Button::Danger, Hit::Confirm(job.id)), ("Keep", Button::Plain, Hit::Keep)]);
            self.y += self.px(8);
        }
        if let Some((_, error)) = state.errors.iter().find(|(id, _)| *id == job.id) {
            self.wrapped(&format!("Could not cancel: {error}"), Font::Body, t.critical);
            self.y += self.px(6);
        }
    }

    fn graph(&mut self, snapshot: &Snapshot, state: &PanelState) {
        let t = self.theme;
        let rect = Rect::new(self.left(), self.y, self.inner(), self.px(64));
        let radius = self.px(4);
        self.canvas.round(rect, radius, t.raised, t.border);
        let y = |percent: f64| rect.bottom() - 2 - (percent.clamp(0.0, 100.0) / 100.0 * f64::from(rect.h - 4)).round() as i32;
        let x = |time: f64| {
            rect.x + 1 + ((time - (state.now - SPAN)) / SPAN * f64::from(rect.w - 2)).round().clamp(0.0, f64::from(rect.w - 2)) as i32
        };
        for limit in [snapshot.limits.start_percent, snapshot.limits.pause_percent] {
            self.canvas.line(&[(rect.x + 1, y(limit)), (rect.right() - 1, y(limit))], t.border, 1);
        }
        let width = self.px(2).max(1);
        for stretch in state.history.stretches() {
            for (value, color) in [(1, t.memory), (0, t.cpu)] {
                let mut points: Vec<(i32, i32)> =
                    stretch.iter().map(|r| (x(r.time()), y(if value == 0 { r.cpu() } else { r.mem() }))).collect();
                if points.len() == 1 {
                    points.push((points[0].0 + width, points[0].1));
                }
                self.canvas.line(&points, color, width);
            }
        }
        self.y += rect.h + self.px(4);

        let load = snapshot.load.map(|l| (l.cpu, l.mem)).or_else(|| state.history.nearest(state.now).map(|r| (r.cpu(), r.mem())));
        let line = self.px(20);
        let mut left = self.left();
        for (name, value, color) in [("CPU", load.map(|l| l.0), t.cpu), ("Memory", load.map(|l| l.1), t.memory)] {
            let label = format!("{name} {}", value.map(text::percent).unwrap_or_else(|| "–".to_string()));
            let width = self.canvas.measure(&label, Font::Strong).0;
            self.canvas.text(&label, Rect::new(left, self.y, width, line), Font::Strong, color, Align::Left);
            left += width + self.px(14);
        }
        let limits = format!(
            "starts at {}, pauses above {}",
            text::percent(snapshot.limits.start_percent),
            text::percent(snapshot.limits.pause_percent)
        );
        let rest = Rect::new(left, self.y, self.left() + self.inner() - left, line);
        self.canvas.text(&limits, rest, Font::Small, t.secondary, Align::Right);
        self.y += line;
    }

    fn queue(&mut self, snapshot: &Snapshot, state: &PanelState, footer: i32) {
        let t = self.theme;
        self.y += self.px(12);
        let running = snapshot.jobs.iter().filter(|j| j.state == "running").count();
        let top = self.y;
        self.line(&format!("{running} of {} builds running", snapshot.limits.budget), Font::Strong, t.text, Align::Left);
        if snapshot.on_battery {
            let line = self.px(20);
            self.canvas.text("on battery", Rect::new(self.left(), top, self.inner(), line), Font::Body, t.warning, Align::Right);
        }
        self.line(&format!("Budget {}: {}", snapshot.budget.budget, snapshot.budget.why), Font::Body, t.secondary, Align::Left);
        self.y += self.px(6);
        self.graph(snapshot, state);
        self.y += self.px(8);
        self.separator();

        if snapshot.jobs.is_empty() {
            self.y += self.px(14);
            self.line("No builds in the queue", Font::Body, t.secondary, Align::Center);
            self.y += self.px(14);
        }
        // A row of three lines, and the line that counts what did not fit.
        let (row, more) = (self.px(70), self.px(30));
        let limit = state.max_height - footer - more;
        for (i, job) in snapshot.jobs.iter().enumerate() {
            let question = if state.asking == Some(job.id) { self.px(34) } else { 0 };
            let error = state.errors.iter().find(|(id, _)| *id == job.id).map_or(0, |(_, error)| {
                self.canvas.measure_wrapped(&format!("Could not cancel: {error}"), Font::Body, self.inner()) + self.px(6)
            });
            if self.y + row + question + error > limit && i > 0 {
                self.layout.hidden = snapshot.jobs.len() - i;
                self.y += self.px(5);
                self.line(&format!("and {} more", self.layout.hidden), Font::Body, t.secondary, Align::Center);
                self.y += self.px(5);
                break;
            }
            self.job(job, state);
        }
        let room = usize::try_from((limit - self.y - self.px(34)) / row.max(1)).unwrap_or(0);
        let finished: Vec<&Job> = snapshot.finished.iter().take(FINISHED.min(room)).collect();
        if !finished.is_empty() && self.layout.hidden == 0 {
            self.separator();
            self.y += self.px(8);
            self.line("Finished", Font::Strong, t.secondary, Align::Left);
            for job in finished {
                self.job(job, state);
            }
        }
    }

    fn trouble(&mut self, connection: &Connection) {
        let t = self.theme;
        let (title, detail, buttons): (&str, String, Vec<(&str, Button, Hit)>) = match connection {
            Connection::NotFound => (
                "gradleq was not found",
                "The app looked in %USERPROFILE%\\.local\\bin, on PATH and in %LOCALAPPDATA%\\gradle-queue\\bin.".to_string(),
                vec![("Choose gradleq…", Button::Plain, Hit::Choose), ("Install gradle-queue", Button::Plain, Hit::Install)],
            ),
            Connection::TooOld => (
                "This gradleq is too old",
                "It has no watch command. Update it: git -C %LOCALAPPDATA%\\gradle-queue pull".to_string(),
                vec![("Choose gradleq…", Button::Plain, Hit::Choose)],
            ),
            Connection::TooNew => {
                ("This gradleq is newer than the app", "Update gradle-queue-tray: git pull, then .\\install.ps1".to_string(), vec![])
            }
            Connection::Failed(why) => ("No connection to the queue", why.clone(), vec![]),
            Connection::Starting | Connection::Live => ("Reading the queue", String::new(), vec![]),
        };
        self.y += self.px(18);
        if detail.is_empty() {
            self.line(title, Font::Body, t.secondary, Align::Center);
        } else {
            self.line(title, Font::Strong, t.text, Align::Left);
            self.y += self.px(2);
            self.wrapped(&detail, Font::Body, t.secondary);
        }
        if !buttons.is_empty() {
            self.y += self.px(10);
            self.buttons(buttons);
        }
        self.y += self.px(18);
    }

    fn settings(&mut self, page: &SettingsPage) {
        let t = self.theme;
        let (row, gap) = (self.px(26), self.px(8));
        self.y += self.px(12);
        let back = "‹ Queue";
        let width = self.canvas.measure(back, Font::Body).0 + 2 * self.px(12);
        self.button(Rect::new(self.left(), self.y, width, row), back, Button::Plain, Hit::Back);
        let title = Rect::new(self.left() + width + self.px(12), self.y, self.inner() - width - self.px(12), row);
        self.canvas.text("Settings of the queue", title, Font::Strong, t.text, Align::Left);
        self.y += row + self.px(12);
        self.separator();
        self.y += self.px(8);

        let (value, default) = (self.px(64), self.px(72));
        let right = self.left() + self.inner();
        let head = self.px(18);
        self.canvas.text("Default", Rect::new(right - default, self.y, default, head), Font::Small, t.secondary, Align::Right);
        self.y += head + self.px(2);
        for (i, (_, label)) in FIELDS.iter().enumerate() {
            let area = Rect::new(right - default - gap - value, self.y, value, row);
            self.canvas.text(label, Rect::new(self.left(), self.y, area.x - self.left() - gap, row), Font::Body, t.text, Align::Left);
            self.canvas.round(area, self.px(3), t.raised, t.border);
            self.layout.boxes.push(area);
            let unit = if i < 2 { " %" } else { "" };
            let text = format!("{}{unit}", page.defaults[i]);
            self.canvas.text(&text, Rect::new(right - default, self.y, default, row), Font::Body, t.secondary, Align::Right);
            self.y += row + gap;
        }
        self.y += self.px(2);
        match &page.said {
            Some(said) => self.wrapped(said, Font::Body, t.warning),
            None => self.wrapped("The queue takes a change at once.", Font::Small, t.secondary),
        }
        self.y += self.px(12);
        let file = "Open the file";
        let width = self.canvas.measure(file, Font::Body).0 + 2 * self.px(12);
        self.button(Rect::new(self.left(), self.y, width, row), file, Button::Plain, Hit::File);
        self.buttons(vec![("Save", Button::Selected, Hit::Save), ("Defaults", Button::Plain, Hit::Defaults)]);
        self.y += self.px(12);
    }

    fn footer(&mut self, state: &PanelState) {
        let t = self.theme;
        self.separator();
        self.y += self.px(9);
        let (height, width) = (self.px(26), self.px(40));
        let label = "Refresh";
        let label_width = self.canvas.measure(label, Font::Body).0;
        self.canvas.text(label, Rect::new(self.left(), self.y, label_width, height), Font::Body, t.secondary, Align::Left);
        let mut left = self.left() + label_width + self.px(10);
        for seconds in INTERVALS {
            let kind = if seconds == state.interval { Button::Selected } else { Button::Plain };
            self.button(Rect::new(left, self.y, width, height), &format!("{seconds} s"), kind, Hit::Interval(seconds));
            left += width + self.px(4);
        }
        self.buttons(vec![("Quit", Button::Plain, Hit::Quit), ("Settings", Button::Plain, Hit::Settings)]);
        self.y += self.px(9);
    }
}

/// The height of the footer in pixels.
fn footer_height(canvas: &Canvas) -> i32 {
    1 + canvas.px(9 + 26 + 9)
}

/// Paint the panel from the top of the canvas down. The layout tells how high it got and where a click
/// does what; `hover` is where the mouse is.
pub fn panel(canvas: &mut Canvas, state: &PanelState, hover: Option<(i32, i32)>) -> Layout {
    let all = Rect::new(0, 0, canvas.width, canvas.height);
    canvas.fill(all, state.theme.background);
    let footer = footer_height(canvas);
    let mut p = Painter { canvas, theme: state.theme, hover, layout: Layout::default(), y: 0 };
    match (state.settings, state.connection, state.snapshot) {
        (Some(page), ..) => p.settings(page),
        (None, Connection::Live, Some(snapshot)) => {
            p.queue(snapshot, state, footer);
            p.footer(state);
        }
        (None, connection, _) => {
            p.trouble(connection);
            p.footer(state);
        }
    }
    p.layout.height = p.y;
    p.layout
}

/// The icon next to the clock: how many builds run, on a colour that tells the state of the queue.
/// What is not icon is left in `KEY`.
pub fn badge(size: i32, badge: &Badge) -> Canvas {
    let mut canvas = Canvas::new(size, size, 96);
    let all = Rect::new(0, 0, size, size);
    canvas.fill(all, KEY);
    let (color, count) = match badge.shown() {
        Shown::Trouble => (0xd93025, None),
        Shown::Paused(count) => (0xe37400, Some(count)),
        Shown::Queued(count) => (0x257de0, Some(count)),
        Shown::Running(count) => (0x1e8e3e, Some(count)),
        Shown::Idle => (0x5f6368, Some(0)),
    };
    let label = match count {
        None => "!".to_string(),
        Some(10..) => "9+".to_string(),
        Some(count) => count.to_string(),
    };
    canvas.round(all, (size / 5).max(2), color, color);
    canvas.text(&label, all, Font::Icon, 0xffffff, Align::Center);
    canvas
}

/// A colour no icon has.
pub const KEY: u32 = 0xff00ff;
