# gradle-queue-tray: design

## Why

gradle-queue runs the Gradle builds of several coding agents one after another, or a few side by side when the
computer has room. What it does is visible with `gradleq status` in a terminal, which nobody keeps open.
[gradle-queue-bar](https://github.com/xelon-ua/gradle-queue-bar) shows it in the menu bar of a Mac. This app
does the same next to the clock of Windows, now that gradle-queue runs there.

## Goals

- At a glance: does something build, is something paused, how much waits.
- One click away: load against the limits, the budget and why, every job with what it waits for, its output.
- Cancelling a job, with a question before it.
- Next to nothing in memory and CPU: it runs all day beside builds that need both.
- One file to install, nothing to configure.

## Non-goals

- Submitting builds.
- A signed download or an installer. A release carries the one file, built by CI.
- Sharing code with gradle-queue-bar. Both read the same lines of `gradleq watch`; that is the shared part.
- Scrolling through a very long queue: jobs that do not fit the screen are counted.

## Approaches considered

**A Windows target inside gradle-queue-bar.** Swift on Windows has no AppKit or SwiftUI; the interface would be
written anew anyway, and the repository would carry two toolchains. The author of gradle-queue-bar asked for a
project of its own.

**.NET (WinForms or WPF).** The least code. A tray app then holds 40 to 80 MB, starts a runtime, and either
needs .NET installed or ships 60 MB of it.

**Rust with a GUI framework (egui, Slint, Tauri).** Portable drawing, but a renderer and tens of megabytes for a
panel of text and one chart, and none of them places a panel at a tray icon by itself.

**Rust with plain Win32.** Chosen. One file of half a megabyte, a few megabytes of memory, no runtime. The price
is drawing by hand, which a panel of a dozen lines can pay; it is kept in one function so that tests can look at
it.

## How it works

```
gradleq watch --every 2 ──lines──▶ Watch ──Snapshot──▶ App ──▶ icon, panel, output windows
gradleq cancel JOB      ◀─────────────────────────────┘
output.log of the job   ──LogTail──▶ output window
```

Two halves. `core` knows the queue and nothing of Windows' interface; `ui` is the interface.

### core

- **snapshot.** A line of `gradleq watch` as a struct. Fields the app does not know are ignored, so a newer
  gradleq may add some. A line of another `version` is refused: its fields may mean something else.
- **watch.** A thread that keeps `gradleq watch --every N` running without a window, and hands on its lines.
  When it ends, the app learns why: no gradleq, a gradleq without `watch` (it says `invalid choice`), lines of a
  newer version, or what it printed last. It is started again after 5 seconds, and also when it prints nothing
  for `3 × N + 10` seconds, and then ended with what it had started: `gradleq` is a launcher with Python behind
  it. gradleq is looked for before every start, so installing it while the app runs is enough.
- **history.** The readings of 10 minutes. A line carries the readings since the line before; the first line of
  a restarted `watch` repeats what the queue has, and readings that are not newer are dropped. Readings further
  apart than `3 × N + 5` seconds start a new stretch, so the sleep of the computer shows as a gap, not as a line
  across it.
- **logtail.** The output of a job, read from where the last read ended. Of a long log only the last megabyte.
  Half a line, or half a character, waits for its end. Escape sequences of a terminal are taken out.
- **text.** Durations, paths with `~`, states and notes, worded as in `gradleq status` and gradle-queue-bar.
- **gradleq.** Where it is, and how it is started. The `gradleq` of a checkout is a Python script without an
  extension and goes through `py` or `python`; what `gradleq setup` writes is `gradleq.cmd`.

### ui

- **The icon** is drawn for every change of the counts: the state that matters most (paused, then waiting, then running) as a colour with the number of builds in it, at the size
  Windows asks for. Windows shows the tooltip.
- **The panel** exists only while it is open. A click on the icon creates it above the icon, inside the work
  area of that screen and at its scale; losing the focus or Escape destroys it. Closed, the app holds no window
  but an invisible one for messages.
- **paint.** `panel(canvas, state, hover) -> Layout` draws the whole panel from the state and tells where a
  click does what. The window shows that picture; a test saves it as a PNG and asks the layout. Nothing else in
  the app decides what the panel looks like.
- **The output window** is a read-only text box, so selecting, copying and scrolling are those of Windows. It
  reads the log twice a second while the job is in the queue, and once more to its end afterwards. Who has
  scrolled up is left there, and while something is selected the text stands still, so that it can be copied.
  It keeps the last 4 million characters.
- **Cancelling** runs `gradleq cancel JOB` on a thread. The row says `Cancelling` until the job has left the
  queue, or shows what gradleq said.
- **The settings of the queue** are a page of the panel, with text boxes of Windows on it: start and pause load, the bounds of the budget, the workers of a
  build. It reads and writes the `config.json` of the queue, keeps what it does not show, and checks a change
  the way the queue does, because the queue stops on a file it refuses. The defaults it names are computed as
  the queue computes them, from cores and memory.
- **The app's own settings**, the interval and a chosen gradleq, are in `HKCU\Software\gradle-queue-tray`.
- **One instance.** A second start asks the running one to show its panel, and ends.
- **Colours** follow the light or dark taskbar.

### What it costs

Measured on Windows 11 with a queue of five jobs: the file is 0.5 MB; 2.6 MB of private memory, 11 MB of working
set with the panel closed and 17 MB with it open; under 3 seconds of CPU in 10 minutes with the panel open most
of the time. Each `gradleq watch` is a Python process of about 15 MB that the app keeps beside it.

### Tests

- `tests/core.rs`: the parts of `core`, and `watch` against batch files in the place of gradleq: lines, a
  restart, too old, too new, silence, garbage.
- `tests/render.rs`: every state of the panel and the icon painted off screen: what is clickable and where, the
  colours, the scale, a queue longer than the screen. The pictures are kept for the eye.
- `tests/e2e.rs`: reading and cancelling against a real gradle-queue; CI runs it on Windows.
- The window code itself, the clicks on a real panel, was driven by hand against a real queue. No test covers
  it.
