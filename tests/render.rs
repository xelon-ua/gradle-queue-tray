#![cfg(windows)]
//! The panel and the icon, painted without a window. The pictures land in target/screenshots.

use std::path::PathBuf;

use gradle_queue_tray::core::history::History;
use gradle_queue_tray::core::snapshot::{parse, Reading, Snapshot};
use gradle_queue_tray::core::text::Badge;
use gradle_queue_tray::core::watch::Connection;
use gradle_queue_tray::ui::canvas::{Align, Canvas, Font, Rect};
use gradle_queue_tray::ui::paint::{self, Hit, Layout, PanelState, SettingsPage, KEY, WIDTH};
use gradle_queue_tray::ui::theme::Theme;

const HOME: &str = "C:\\Users\\dev";

fn sample() -> Snapshot {
    parse(include_str!("fixtures/watch.jsonl").trim()).unwrap()
}

fn history(now: f64) -> History {
    let mut history = History::default();
    let wave = |t: f64, base: f64| base + 18.0 * (t / 37.0).sin() + 6.0 * (t / 5.0).cos();
    let part = |from: i32, to: i32| -> Vec<Reading> {
        (from..to).step_by(2).map(|s| now - f64::from(s)).rev().map(|t| Reading(t, wave(t, 60.0), wave(t / 3.0, 55.0))).collect()
    };
    history.add(&part(300, 560), now, 11.0);
    history.add(&part(0, 240), now, 11.0);
    history
}

struct Scene {
    connection: Connection,
    snapshot: Option<Snapshot>,
    theme: Theme,
    asking: Option<u32>,
    settings: Option<SettingsPage>,
    cancelling: Vec<u32>,
    errors: Vec<(u32, String)>,
    dpi: u32,
    max_height: i32,
}

impl Scene {
    fn live() -> Scene {
        Scene {
            connection: Connection::Live,
            snapshot: Some(sample()),
            theme: Theme::LIGHT,
            asking: None,
            settings: None,
            cancelling: vec![],
            errors: vec![],
            dpi: 96,
            max_height: 1000,
        }
    }

    fn trouble(connection: Connection) -> Scene {
        Scene { connection, snapshot: None, ..Scene::live() }
    }

    fn paint(&self, name: &str, hover: Option<(i32, i32)>) -> (Canvas, Layout) {
        let now = 1767000100.5;
        let history = if self.snapshot.is_some() { history(now) } else { History::default() };
        let mut canvas = Canvas::new(WIDTH * self.dpi as i32 / 96, 1400 * self.dpi as i32 / 96, self.dpi);
        let state = PanelState {
            connection: &self.connection,
            snapshot: self.snapshot.as_ref(),
            history: &history,
            now,
            home: HOME,
            interval: 2,
            asking: self.asking,
            cancelling: &self.cancelling,
            errors: &self.errors,
            theme: self.theme,
            max_height: self.max_height * self.dpi as i32 / 96,
            settings: self.settings.as_ref(),
        };
        let layout = paint::panel(&mut canvas, &state, hover);
        canvas.save(&shots().join(format!("{name}.png")), layout.height).unwrap();
        (canvas, layout)
    }
}

fn shots() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("screenshots")
}

/// Whether anything was drawn in the colour of ink on the row at `y`.
fn has(canvas: &Canvas, color: u32, layout: &Layout) -> bool {
    (0..layout.height).any(|y| (0..canvas.width).any(|x| canvas.pixel(x, y) == color))
}

#[test]
fn the_queue_with_its_jobs() {
    let scene = Scene::live();
    let (canvas, layout) = scene.paint("panel-light", None);
    assert!(layout.height > 500 && layout.height <= 1000, "{}", layout.height);
    assert_eq!(layout.hidden, 0);
    for id in [41, 42, 43, 44, 45] {
        assert!(layout.rect(&Hit::Output(id)).is_some(), "job {id} opens its output");
        assert!(layout.rect(&Hit::Cancel(id)).is_some(), "job {id} can be cancelled");
    }
    for id in [40, 39, 38] {
        assert!(layout.rect(&Hit::Output(id)).is_some());
        assert!(layout.rect(&Hit::Cancel(id)).is_none(), "a finished job is not cancelled");
    }
    for seconds in paint::INTERVALS {
        assert!(layout.rect(&Hit::Interval(seconds)).is_some());
    }
    assert!(layout.rect(&Hit::Quit).is_some());
    for color in [scene.theme.cpu, scene.theme.memory, scene.theme.good, scene.theme.warning, scene.theme.critical] {
        assert!(has(&canvas, color, &layout), "{color:06x} is in the picture");
    }
    assert_eq!(canvas.pixel(1, 1), scene.theme.background);

    // The cross lies on its row, and wins the click.
    let cross = layout.rect(&Hit::Cancel(41)).unwrap();
    assert_eq!(layout.hit((cross.x + 2, cross.y + 2)), Some(&Hit::Cancel(41)));
    let row = layout.rect(&Hit::Output(41)).unwrap();
    assert_eq!(layout.hit((row.x + 30, row.y + 30)), Some(&Hit::Output(41)));
}

#[test]
fn the_dark_look_and_a_bigger_scale() {
    let dark = Scene { theme: Theme::DARK, ..Scene::live() };
    let (canvas, layout) = dark.paint("panel-dark", None);
    assert_eq!(canvas.pixel(1, 1), Theme::DARK.background);
    assert!(has(&canvas, Theme::DARK.cpu, &layout));

    let big = Scene { dpi: 144, ..Scene::live() };
    let (canvas, big_layout) = big.paint("panel-150", None);
    assert_eq!(canvas.width, 660);
    let (_, small) = Scene::live().paint("panel-light", None);
    let ratio = f64::from(big_layout.height) / f64::from(small.height);
    assert!((1.4..1.6).contains(&ratio), "the panel grows with the scale: {ratio}");
}

#[test]
fn cancelling_asks_first_and_tells_what_went_wrong() {
    let scene = Scene { asking: Some(42), cancelling: vec![41], errors: vec![(44, "job 44 is not in the queue".into())], ..Scene::live() };
    let (_, layout) = scene.paint("panel-cancel", None);
    let confirm = layout.rect(&Hit::Confirm(42)).expect("a button that says what it does");
    let keep = layout.rect(&Hit::Keep).expect("a way back");
    assert!(keep.right() <= confirm.x, "the way back is left of it");
    assert!(layout.rect(&Hit::Cancel(42)).is_none(), "no second cross while it asks");
    assert!(layout.rect(&Hit::Cancel(41)).is_none(), "nor on a job that is being cancelled");
    assert!(layout.height > Scene::live().paint("panel-light", None).1.height);
}

#[test]
fn what_is_under_the_mouse_is_lit() {
    let scene = Scene::live();
    let (plain, layout) = scene.paint("panel-light", None);
    let row = layout.rect(&Hit::Output(44)).unwrap();
    let point = (row.x + 5, row.y + 3);
    let (lit, _) = scene.paint("panel-hover", Some(point));
    assert_eq!(plain.pixel(point.0, point.1), scene.theme.background);
    assert_eq!(lit.pixel(point.0, point.1), scene.theme.hover);
}

#[test]
fn a_queue_with_nothing_in_it() {
    let mut scene = Scene::live();
    let snapshot = scene.snapshot.as_mut().unwrap();
    snapshot.jobs.clear();
    snapshot.finished.clear();
    snapshot.on_battery = true;
    let (_, layout) = scene.paint("panel-empty", None);
    assert!(layout.hits.iter().all(|(_, hit)| !matches!(hit, Hit::Output(_) | Hit::Cancel(_))));
    assert!(layout.height < 320, "{}", layout.height);
}

#[test]
fn more_jobs_than_the_screen_is_high() {
    let mut scene = Scene { max_height: 600, ..Scene::live() };
    let snapshot = scene.snapshot.as_mut().unwrap();
    let job = snapshot.jobs[3].clone();
    for id in 50..70 {
        snapshot.jobs.push(gradle_queue_tray::core::snapshot::Job { id, ..job.clone() });
    }
    let (_, layout) = scene.paint("panel-many", None);
    assert!(layout.height <= 600, "{}", layout.height);
    assert!(layout.hidden > 15 && layout.hidden < 25, "{}", layout.hidden);
    assert!(layout.rect(&Hit::Quit).is_some(), "the footer stays");
    assert!(layout.rect(&Hit::Output(40)).is_none(), "finished jobs give way");
}

#[test]
fn a_question_in_the_last_row_that_fits_still_leaves_the_footer() {
    let job = sample().jobs[3].clone();
    for asked in 50..60 {
        let mut scene = Scene { max_height: 600, asking: Some(asked), errors: vec![(asked, "x ".repeat(120))], ..Scene::live() };
        let snapshot = scene.snapshot.as_mut().unwrap();
        snapshot.jobs = (50..70).map(|id| gradle_queue_tray::core::snapshot::Job { id, ..job.clone() }).collect();
        let (_, layout) = scene.paint("panel-question", None);
        assert!(layout.height <= 600, "asking job {asked}: {}", layout.height);
        assert!(layout.rect(&Hit::Quit).is_some_and(|quit| quit.bottom() <= 600));
    }
}

#[test]
fn when_there_is_no_queue_to_read() {
    let (_, starting) = Scene::trouble(Connection::Starting).paint("panel-starting", None);
    assert!(starting.rect(&Hit::Choose).is_none());

    let (_, missing) = Scene::trouble(Connection::NotFound).paint("panel-not-found", None);
    assert!(missing.rect(&Hit::Choose).is_some() && missing.rect(&Hit::Install).is_some());

    let (_, old) = Scene::trouble(Connection::TooOld).paint("panel-too-old", None);
    assert!(old.rect(&Hit::Choose).is_some() && old.rect(&Hit::Install).is_none());

    let (_, new) = Scene::trouble(Connection::TooNew).paint("panel-too-new", None);
    assert!(new.rect(&Hit::Choose).is_none());

    let why = "config.json is not valid JSON: Expecting ',' delimiter: line 4 column 3 (char 61), and so on for a long time";
    let (_, failed) = Scene::trouble(Connection::Failed(why.into())).paint("panel-failed", None);
    assert!(failed.height > new.height - 30);
    for layout in [starting, missing, old, new, failed] {
        assert!(layout.rect(&Hit::Quit).is_some() && layout.rect(&Hit::Interval(5)).is_some());
    }
}

#[test]
fn the_icon_tells_the_state_of_the_queue() {
    let cases = [
        ("idle", Badge::default(), 0x5f6368),
        ("running", Badge { running: 2, ..Badge::default() }, 0x1e8e3e),
        ("paused", Badge { running: 1, paused: 1, queued: 3, trouble: false }, 0xe37400),
        ("queued", Badge { running: 2, queued: 2, ..Badge::default() }, 0x257de0),
        ("many", Badge { running: 12, ..Badge::default() }, 0x1e8e3e),
        ("trouble", Badge { trouble: true, ..Badge::default() }, 0xd93025),
    ];
    let mut inks = Vec::new();
    for (name, badge, color) in cases {
        for size in [16, 32] {
            let canvas = paint::badge(size, &badge);
            canvas.save(&shots().join(format!("icon-{name}-{size}.png")), size).unwrap();
            assert_eq!(canvas.pixel(size / 2, 1), color, "{name} at {size}");
            assert_eq!(canvas.pixel(0, 0), KEY, "the corner is round");
            let ink = canvas.pixels().iter().filter(|p| **p & 0xff_ffff == 0xffffff).count();
            assert!(ink > 3, "{name} at {size} has a sign");
            if size == 32 {
                inks.push(canvas.pixels().iter().map(|p| p & 0xff_ffff).collect::<Vec<_>>());
            }
        }
    }
    assert_ne!(inks[0], inks[1], "0 and 2 are not the same picture");
}

#[test]
fn a_png_that_others_can_read() {
    let canvas = paint::badge(16, &Badge::default());
    let png = canvas.png(16);
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
}

/// The picture of the README: where the icon is, and what it tells.
#[test]
fn the_icon_in_its_place_for_the_readme() {
    let (bar, text, back) = (0x1c1c1c, 0xf0f0f0, 0xffffff);
    let mut canvas = Canvas::new(760, 190, 96);
    canvas.fill(Rect::new(0, 0, 760, 190), back);
    let place = |canvas: &mut Canvas, badge: &Badge, size: i32, x: i32, y: i32, behind: u32| {
        let mut icon = paint::badge(size, badge);
        for pixel in icon.pixels_mut() {
            if *pixel & 0xff_ffff == KEY {
                *pixel = behind;
            }
        }
        canvas.put(&icon, x, y);
    };
    // The corner of a taskbar.
    canvas.round(Rect::new(20, 68, 250, 48), 6, bar, bar);
    canvas.line(&[(44, 96), (50, 90), (56, 96)], text, 1);
    place(&mut canvas, &Badge { running: 2, ..Badge::default() }, 24, 76, 80, bar);
    canvas.text("ENG", Rect::new(116, 68, 40, 48), Font::Body, text, Align::Left);
    canvas.text("13:22", Rect::new(170, 72, 84, 20), Font::Body, text, Align::Right);
    canvas.text("31.12.2026", Rect::new(170, 92, 84, 20), Font::Body, text, Align::Right);
    canvas.text("click: the panel · right click: the menu", Rect::new(20, 122, 250, 20), Font::Small, 0x5f5f5f, Align::Center);

    let rows = [
        (Badge { running: 2, ..Badge::default() }, "green: so many builds run, and none waits"),
        (Badge { running: 1, paused: 1, ..Badge::default() }, "orange: so many builds are paused, the computer is busy"),
        (Badge { running: 2, queued: 3, ..Badge::default() }, "blue: so many builds wait for their turn"),
        (Badge::default(), "grey: the queue is empty"),
        (Badge { trouble: true, ..Badge::default() }, "red: the queue cannot be read"),
    ];
    for (i, (badge, what)) in rows.iter().enumerate() {
        let y = 14 + 34 * i as i32;
        place(&mut canvas, badge, 24, 310, y, back);
        canvas.text(what, Rect::new(348, y, 400, 24), Font::Body, 0x1b1b1b, Align::Left);
    }
    canvas.save(&shots().join("readme-icon.png"), 190).unwrap();
    assert_eq!(canvas.pixel(88, 82), 0x1e8e3e, "the icon is on the taskbar");
}

#[test]
fn the_settings_take_the_place_of_the_queue() {
    let page = |said: Option<&str>| Some(SettingsPage { defaults: [70, 90, 1, 5, 10], said: said.map(str::to_string) });
    let scene = Scene { theme: Theme::DARK, settings: page(None), ..Scene::live() };
    let (_, layout) = scene.paint("settings", None);
    let hits: Vec<&Hit> = layout.hits.iter().map(|(_, hit)| hit).collect();
    assert_eq!(hits, [&Hit::Back, &Hit::File, &Hit::Save, &Hit::Defaults], "no job, no interval and no Quit on this page");
    assert_eq!(layout.boxes.len(), 5);
    assert!(layout.boxes.windows(2).all(|pair| pair[0].bottom() < pair[1].y && pair[0].x == pair[1].x), "one box under the other");

    let refused = Scene { settings: page(Some("Builds pause above 90%, so they have to start below it, not at 95%.")), ..Scene::live() };
    let (_, with_reason) = refused.paint("settings-refused", None);
    assert!(
        with_reason.height > 0
            && with_reason.boxes == Scene { settings: page(None), ..Scene::live() }.paint("settings-light", None).1.boxes
    );
}
