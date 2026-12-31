//! Against a real gradle-queue. Runs when GRADLEQ names its `gradleq`; give it a queue of its own with
//! GRADLEQ_HOME. GRADLEQ_E2E_CANCEL names a job of that queue that the test may cancel.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use gradle_queue_tray::core::gradleq::Gradleq;
use gradle_queue_tray::core::snapshot::Snapshot;
use gradle_queue_tray::core::watch::{Event, Watch};

fn gradleq() -> Option<Gradleq> {
    let path = std::env::var("GRADLEQ").ok()?;
    Some(Gradleq::find(Some(&path)).filter(|found| found.path.to_str() == Some(&path)).expect("GRADLEQ names a file"))
}

fn snapshots(gradleq: Gradleq) -> (Watch, mpsc::Receiver<Snapshot>) {
    let (send, snapshots) = mpsc::channel();
    let watch = Watch::start(
        move || Some(gradleq.clone()),
        1,
        move |event| match event {
            Event::Snapshot(snapshot) => {
                let _ = send.send(*snapshot);
            }
            Event::Ended(connection) => panic!("gradleq watch ended: {connection:?}"),
        },
    );
    (watch, snapshots)
}

#[test]
fn the_lines_of_a_real_gradleq_are_read_and_a_job_is_cancelled() {
    let Some(gradleq) = gradleq() else {
        eprintln!("skipped: GRADLEQ is not set");
        return;
    };
    let (watch, snapshots) = snapshots(gradleq.clone());
    let first = snapshots.recv_timeout(Duration::from_secs(30)).expect("a first line");
    assert!(first.time > 1.6e9 && first.limits.pause_percent > first.limits.start_percent);
    let second = snapshots.recv_timeout(Duration::from_secs(10)).expect("a line every second");
    assert!(second.time > first.time);

    let nobody = gradleq.cancel(999_999).expect_err("no such job");
    assert!(nobody.contains("999999"), "what gradleq said: {nobody}");

    if let Some(job) = std::env::var("GRADLEQ_E2E_CANCEL").ok().and_then(|id| id.parse::<u32>().ok()) {
        assert!(second.jobs.iter().any(|j| j.id == job), "job {job} is in the queue");
        gradleq.cancel(job).expect("cancelled");
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            let snapshot = snapshots.recv_timeout(Duration::from_secs(10)).expect("a line");
            if snapshot.finished.iter().any(|j| j.id == job && j.state == "cancelled") {
                assert!(snapshot.jobs.iter().all(|j| j.id != job));
                break;
            }
            assert!(Instant::now() < until, "job {job} is still not cancelled");
        }
    }
    watch.stop();
}
