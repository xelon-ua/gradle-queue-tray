use std::fs;
use std::path::PathBuf;

use gradle_queue_tray::core::config;
use gradle_queue_tray::core::history::History;
use gradle_queue_tray::core::logtail::{plain, Gone, LogTail};
use gradle_queue_tray::core::snapshot::{may_grow, parse, Job, ParseError, Reading, Snapshot};
use gradle_queue_tray::core::text::{self, Badge, Shown};
use gradle_queue_tray::core::watch::Connection;

fn sample() -> Snapshot {
    parse(include_str!("fixtures/watch.jsonl").trim()).unwrap()
}

fn job(snapshot: &Snapshot, id: u32) -> &Job {
    snapshot.jobs.iter().chain(&snapshot.finished).find(|j| j.id == id).unwrap()
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gradle-queue-tray-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_line_of_gradleq_watch_is_read() {
    let s = sample();
    assert_eq!((s.jobs.len(), s.finished.len(), s.readings.len()), (5, 3, 3));
    assert_eq!(s.load.unwrap().cpu, 64.2);
    assert_eq!((s.limits.budget, s.budget.budget, s.limits.pause_percent), (3, 3, 90.0));
    assert_eq!(s.readings[2], Reading(1767000100.5, 67.5, 58.5));
    assert_eq!(job(&s, 42).pauses, 1);
    assert_eq!((job(&s, 41).owner.as_deref(), job(&s, 44).owner.as_deref()), (Some("claude"), None));
    assert!(job(&s, 45).lost && !job(&s, 40).lost);
    assert!(job(&s, 41).output.ends_with("000041\\output.log"));
}

#[test]
fn a_field_that_was_added_later_does_no_harm_and_another_version_is_told_apart() {
    let line = include_str!("fixtures/watch.jsonl").trim();
    assert!(parse(&line.replacen("{", "{\"new\": [1, 2], ", 1)).is_ok());
    assert_eq!(parse(&line.replacen("\"version\": 1", "\"version\": 2", 1)), Err(ParseError::UnknownVersion(2)));
    assert!(matches!(parse("Traceback (most recent call last):"), Err(ParseError::Bad(_))));
    assert!(matches!(parse("{\"version\": 1}"), Err(ParseError::Bad(_))));
    assert!(parse(&line.replacen("{\"cpu\": 64.2, \"mem\": 58.0}", "null", 1)).unwrap().load.is_none());
}

#[test]
fn times_paths_and_states_read_like_gradleq_status() {
    assert_eq!(
        [0.0, 59.9, 60.0, 61.0, 3599.0, 3600.0, 7325.0].map(text::duration),
        ["0s", "59s", "1m00s", "1m01s", "59m59s", "1h00m", "2h02m"]
    );
    let home = "C:\\Users\\dev";
    assert_eq!(text::path("C:\\Users\\dev\\work\\shop", home), "~\\work\\shop");
    assert_eq!(text::path(home, home), "~");
    assert_eq!(text::path("C:\\Users\\developer\\x", home), "C:\\Users\\developer\\x");
    assert_eq!(text::path("D:\\ci\\lib", home), "D:\\ci\\lib");
    assert_eq!(text::percent(64.5), "65%");
    let s = sample();
    assert_eq!([41, 42, 43, 44, 45, 40].map(|id| text::state(job(&s, id))), ["running", "paused", "serving", "queued", "lost", "failed"]);
    assert_eq!(text::note(job(&s, 44)), "job 41 is running in this directory");
    assert_eq!(text::note(job(&s, 45)), "its queue process died; cancel it to clean up");
    assert_eq!(text::note(job(&s, 40)), "no output for 10 minutes, paused 2 times");
    assert_eq!(text::note(job(&s, 39)), "exit code 0");
    assert_eq!(text::note(job(&s, 38)), "");
    let cancelled = Job { reason: "cancelled".into(), pauses: 1, ..job(&s, 38).clone() };
    assert_eq!(text::note(&cancelled), "paused once");
    assert_eq!([0, 1, 3].map(text::pauses), ["", "paused once", "paused 3 times"]);
    assert_eq!(text::command(job(&s, 41)), "./gradlew :app:test");
}

#[test]
fn the_badge_counts_the_jobs_and_tells_trouble() {
    let s = sample();
    let badge = Badge::new(&Connection::Live, Some(&s));
    assert_eq!(badge, Badge { running: 3, paused: 1, queued: 1, trouble: false });
    assert_eq!(badge.text(), "Gradle queue: 3 running, 1 paused, 1 queued");
    assert_eq!(Badge::new(&Connection::Starting, None).text(), "Gradle queue: no builds");
    for connection in [Connection::NotFound, Connection::TooOld, Connection::TooNew, Connection::Failed("x".into())] {
        let badge = Badge::new(&connection, Some(&s));
        assert_eq!((badge.trouble, badge.running, badge.text().as_str()), (true, 0, "Gradle queue: no connection"));
    }
}

#[test]
fn the_output_of_a_job_may_grow_until_a_line_of_the_queue_says_it_has_ended() {
    let s = sample();
    assert!(may_grow(Some(&s), 41));
    assert!(!may_grow(Some(&s), 40), "finished");
    assert!(!may_grow(Some(&s), 7), "gone from the queue");
    // While `gradleq watch` is started again nobody knows, and a build that runs must not lose its reader.
    assert!(may_grow(None, 41));
}

#[test]
fn the_history_keeps_ten_minutes_in_stretches() {
    let mut h = History::default();
    let r = |t: f64| Reading(t, t / 100.0, 50.0);
    h.add(&[r(1000.0), r(1002.0), r(1004.0)], 1004.0, 11.0);
    // A restarted watch brings again what the queue has.
    h.add(&[r(1002.0), r(1004.0), r(1006.0)], 1006.0, 11.0);
    assert_eq!(h.stretches().len(), 1);
    assert_eq!(h.stretches()[0].len(), 4);
    // The computer slept.
    h.add(&[r(1100.0), r(1102.0)], 1102.0, 11.0);
    assert_eq!(h.stretches().iter().map(Vec::len).collect::<Vec<_>>(), [4, 2]);
    assert_eq!(h.nearest(1005.2), Some(r(1006.0)));
    assert_eq!(h.nearest(0.0), Some(r(1000.0)));
    h.add(&[r(1603.0)], 1603.0, 11.0);
    assert_eq!(h.stretches().iter().map(|s| s[0].time()).collect::<Vec<_>>(), [1004.0, 1100.0, 1603.0]);
    h.add(&[], 5000.0, 11.0);
    assert!(h.is_empty() && h.nearest(1.0).is_none());
}

#[test]
fn a_log_is_read_as_it_grows() {
    let path = temp("grows").join("output.log");
    fs::write(&path, "> Task :a\nhalf").unwrap();
    let mut tail = LogTail::new(path.clone());
    assert_eq!(tail.read(false).unwrap(), "> Task :a\n");
    assert_eq!(tail.read(false).unwrap(), "");
    fs::write(&path, "> Task :a\nhalf a line\n\u{1b}[32mBUILD SUCCESSFUL\u{1b}[0m in 3s").unwrap();
    assert_eq!(tail.read(false).unwrap(), "half a line\n");
    assert_eq!(tail.read(true).unwrap(), "BUILD SUCCESSFUL in 3s");
    assert!(!tail.skipped);
}

#[test]
fn a_character_that_is_cut_in_two_waits_for_its_other_half() {
    let path = temp("utf8").join("output.log");
    let bytes = "Тест пройшов\n".as_bytes();
    fs::write(&path, &bytes[..5]).unwrap();
    let mut tail = LogTail::new(path.clone());
    assert_eq!(tail.read(false).unwrap(), "");
    fs::write(&path, bytes).unwrap();
    assert_eq!(tail.read(false).unwrap(), "Тест пройшов\n");
}

#[test]
fn only_the_end_of_a_long_log_is_read_from_the_start_of_a_line() {
    let path = temp("long").join("output.log");
    let lines: String = (0..1000).map(|i| format!("line {i:04}\n")).collect();
    fs::write(&path, &lines).unwrap();
    let mut tail = LogTail::with_limit(path.clone(), 95);
    let text = tail.read(false).unwrap();
    assert!(tail.skipped);
    assert_eq!(text.lines().next(), Some("line 0991"));
    assert_eq!(text.lines().count(), 9);
}

#[test]
fn a_log_that_is_gone_or_started_again() {
    let dir = temp("gone");
    let path = dir.join("output.log");
    assert_eq!(LogTail::new(path.clone()).read(false), Err(Gone));
    fs::write(&path, "one\ntwo\n").unwrap();
    let mut tail = LogTail::new(path.clone());
    assert_eq!(tail.read(false).unwrap(), "one\ntwo\n");
    fs::write(&path, "half a line").unwrap();
    assert_eq!(tail.read(false).unwrap(), "");
    // Shorter again: what was kept of the log before is not a part of this one.
    fs::write(&path, "new\n").unwrap();
    assert_eq!(tail.read(false).unwrap(), "new\n");
    fs::remove_file(&path).unwrap();
    assert_eq!(tail.read(false), Err(Gone));
}

#[test]
fn the_colours_and_the_line_ends_of_a_terminal_are_taken_out() {
    assert_eq!(plain("a\r\nb\rc\n"), "a\nb\nc\n");
    assert_eq!(plain("\u{1b}[1;31mFAILED\u{1b}[m \u{1b}]0;title\u{7}x\u{1b}]8;;\u{1b}\\y"), "FAILED xy");
    assert_eq!(plain("plain ü"), "plain ü");
}

#[cfg(windows)]
mod watching {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::mpsc;
    use std::time::Duration;

    use gradle_queue_tray::core::gradleq::Gradleq;
    use gradle_queue_tray::core::watch::{Connection, Event, Watch};

    /// A batch file in the place of gradleq.
    fn script(name: &str, body: &str) -> PathBuf {
        let dir = super::temp(name);
        let fixture = dir.join("watch.jsonl");
        fs::write(&fixture, include_str!("fixtures/watch.jsonl")).unwrap();
        let path = dir.join("gradleq.cmd");
        fs::write(&path, format!("@echo off\r\n{}\r\n", body.replace("FIXTURE", &fixture.display().to_string()))).unwrap();
        path
    }

    fn events(path: PathBuf, count: usize) -> Vec<Event> {
        let (send, events) = mpsc::channel();
        let watch = Watch::start_with(
            move || Gradleq::find(Some(path.to_str().unwrap())),
            1,
            Duration::from_millis(200),
            Duration::from_secs(2),
            move |event| {
                let _ = send.send(event);
            },
        );
        let got = (0..count).map(|_| events.recv_timeout(Duration::from_secs(20)).expect("an event")).collect();
        watch.stop();
        got
    }

    fn ended(event: &Event) -> Connection {
        match event {
            Event::Ended(connection) => connection.clone(),
            Event::Snapshot(_) => panic!("a snapshot"),
        }
    }

    #[test]
    fn its_lines_come_as_snapshots_and_it_is_started_again_when_it_ends() {
        let got = events(script("lines", "type \"FIXTURE\"\r\ntype \"FIXTURE\""), 6);
        assert!(matches!(&got[0], Event::Snapshot(s) if s.jobs.len() == 5));
        assert!(matches!(&got[1], Event::Snapshot(_)));
        assert!(matches!(ended(&got[2]), Connection::Failed(why) if why.contains("ended with")));
        assert!(matches!(&got[3], Event::Snapshot(_)), "started again");
        assert!(matches!(&got[5], Event::Ended(_)));
    }

    #[test]
    fn it_is_asked_for_the_interval() {
        let path = script("args", ">\"%~dp0args\" echo %*\r\ntype \"FIXTURE\"");
        let args = path.with_file_name("args");
        events(path, 1);
        assert_eq!(fs::read_to_string(args).unwrap().trim(), "watch --every 1");
    }

    #[test]
    fn a_gradleq_without_watch_is_too_old() {
        let path =
            script("old", "echo gradleq: error: argument COMMAND: invalid choice: 'watch' (choose from run, submit) 1>&2\r\nexit /b 2");
        assert_eq!(ended(&events(path, 1)[0]), Connection::TooOld);
    }

    #[test]
    fn lines_of_another_version_are_too_new() {
        let path = script("new", "echo {\"version\": 2, \"queue\": []}\r\nping -n 30 127.0.0.1 >nul");
        assert_eq!(ended(&events(path, 1)[0]), Connection::TooNew);
    }

    #[test]
    fn what_is_no_line_of_the_queue_and_what_it_said_before_it_died() {
        let path = script("garbage", "echo Traceback (most recent call last):\r\nping -n 30 127.0.0.1 >nul");
        assert!(matches!(ended(&events(path, 1)[0]), Connection::Failed(why) if why.contains("not a line of the queue")));
        let path = script("said", "echo gradleq: config.json is not valid JSON 1>&2\r\nexit /b 2");
        assert_eq!(ended(&events(path, 1)[0]), Connection::Failed("config.json is not valid JSON".into()));
    }

    #[test]
    fn a_watch_that_says_nothing_is_started_again() {
        let path = script("silent", "type \"FIXTURE\"\r\nping -n 60 127.44.55.66 >nul");
        let got = events(path, 3);
        assert!(matches!(&got[0], Event::Snapshot(_)));
        assert!(matches!(ended(&got[1]), Connection::Failed(why) if why.contains("printed nothing for 2 seconds")));
        assert!(matches!(&got[2], Event::Snapshot(_)));
        // What the stuck gradleq had started ends with it.
        let left = || {
            let listed = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", "(Get-CimInstance Win32_Process -Filter \"Name='PING.EXE'\").CommandLine"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&listed.stdout).matches("127.44.55.66").count()
        };
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while left() > 0 {
            assert!(std::time::Instant::now() < until, "{} ping of a stopped watch still run", left());
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    #[test]
    fn without_a_gradleq_it_is_looked_for_again() {
        let (send, events) = mpsc::channel();
        let watch = Watch::start_with(
            || None,
            1,
            Duration::from_millis(100),
            Duration::from_secs(2),
            move |event| {
                let _ = send.send(event);
            },
        );
        for _ in 0..2 {
            assert_eq!(ended(&events.recv_timeout(Duration::from_secs(5)).unwrap()), Connection::NotFound);
        }
        watch.stop();
    }
}

fn config_file(name: &str, text: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gradle-queue-tray-config-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join("home").join("config.json");
    if let Some(text) = text {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
    }
    path
}

#[test]
fn the_defaults_of_the_queue_come_from_cores_and_memory() {
    assert_eq!(config::defaults(16, 63), [70, 90, 1, 5, 10]);
    assert_eq!(config::defaults(8, 16), [70, 90, 1, 1, 5]);
    assert_eq!(config::defaults(1, 2), [70, 90, 1, 1, 1]);
    assert_eq!(config::defaults(14, 64), [70, 90, 1, 4, 8]);
}

#[test]
fn a_missing_config_has_no_values() {
    let path = config_file("missing", None);
    assert_eq!(config::shown(&config::read(&path).unwrap(), &[70, 90, 1, 5, 10]), ["70", "90", "1", "5", "10"]);
}

#[test]
fn a_changed_config_keeps_what_the_window_does_not_show() {
    let path = config_file("keeps", Some(r#"{"silent_minutes": 40, "budget_max": 3, "keep_processes": ["adb"]}"#));
    let mut file = config::read(&path).unwrap();
    assert_eq!(config::shown(&file, &[70, 90, 1, 5, 10]), ["70", "90", "1", "3", "10"]);
    // A box that holds the default, or nothing, leaves the setting to the queue.
    config::change(&mut file, &["60", "90", " 2 ", "", "6"], &[70, 90, 1, 5, 10]).unwrap();
    config::write(&path, &file).unwrap();
    let written: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        written,
        serde_json::json!({"silent_minutes": 40, "keep_processes": ["adb"], "start_percent": 60, "budget_min": 2, "workers_max": 6})
    );
}

#[test]
fn a_config_is_written_where_there_was_none() {
    let path = config_file("new", None);
    let mut file = config::read(&path).unwrap();
    config::change(&mut file, &["", "", "2", "", ""], &[70, 90, 1, 5, 10]).unwrap();
    config::write(&path, &file).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap().trim(), "{\n  \"budget_min\": 2\n}");
}

#[test]
fn what_the_queue_would_refuse_is_not_written() {
    let defaults = [70, 90, 1, 5, 10];
    let refused = |typed: [&str; 5], file: &str| {
        let mut map = config::read(&config_file("refused", Some(file))).unwrap();
        let before = map.clone();
        let said = config::change(&mut map, &typed, &defaults).unwrap_err();
        assert_eq!(map, before, "a refused change leaves the settings alone");
        said
    };
    assert_eq!(refused(["0", "", "", "", ""], "{}"), "Start a build at or below: a whole number of at least 1, not “0”.");
    assert_eq!(refused(["", "", "two", "", ""], "{}"), "Builds side by side, at least: a whole number of at least 1, not “two”.");
    assert_eq!(refused(["95", "", "", "", ""], "{}"), "Builds pause above 90%, so they have to start below it, not at 95%.");
    assert_eq!(refused(["", "101", "", "", ""], "{}"), "Builds pause above 100% at most, not 101%.");
    assert_eq!(refused(["", "", "6", "", ""], "{}"), "At least 6 builds side by side does not go with at most 5.");
    assert_eq!(
        refused(["", "", "", "2", ""], r#"{"budget_initial": 4}"#),
        "The file sets budget_initial to 4, which is outside 1 to 2. Change it in the file first."
    );
}

#[test]
fn a_config_that_is_not_json_is_told_and_left_alone() {
    let path = config_file("broken", Some("{ budget_min: 2 }"));
    assert!(config::read(&path).unwrap_err().starts_with("config.json is not valid JSON"));
    let path = config_file("list", Some("[1]"));
    assert_eq!(config::read(&path).unwrap_err(), "config.json must hold a JSON object.");
}

#[test]
fn the_icon_shows_the_state_that_matters_most_and_counts_it() {
    let badge = |running, paused, queued| Badge { running, paused, queued, trouble: false };
    assert_eq!(badge(0, 0, 0).shown(), Shown::Idle);
    assert_eq!(badge(3, 0, 0).shown(), Shown::Running(3));
    assert_eq!(badge(2, 0, 2).shown(), Shown::Queued(2));
    assert_eq!(badge(0, 0, 4).shown(), Shown::Queued(4));
    assert_eq!(badge(1, 1, 3).shown(), Shown::Paused(1));
    assert_eq!(Badge { running: 2, trouble: true, ..Badge::default() }.shown(), Shown::Trouble);
}
