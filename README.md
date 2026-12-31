# gradle-queue-tray

The queue of [gradle-queue](https://github.com/xelon-ua/gradle-queue) next to the clock of Windows. gradle-queue
lets the Gradle builds of several coding agents take turns on one computer; this app shows what builds, what
waits and why. On a Mac the same is [gradle-queue-bar](https://github.com/xelon-ua/gradle-queue-bar).

![The panel: load, budget and jobs](docs/panel.png)

![The icon next to the clock, and what its colours mean](docs/icon.png)

- **Icon:** the state that matters most, and how many builds are in it: paused ones before waiting ones before
  running ones. Its tooltip counts all three. A click opens the panel, a right click has the menu.
- **Load:** CPU and memory of the last 10 minutes against the limits at which builds start and are paused.
- **Budget:** how many builds may run side by side, and why that changed last.
- **Jobs:** directory, command, agent, time, and what a job waits for. The last 5 finished ones with how they
  ended, their duration and pauses.
- **Output:** click a job. The window follows the build live.
- **Cancel:** the ✕ of a job; it asks once more.
- **Settings:** a page of the panel with the load at which builds start and are paused, how many builds run
  side by side and how many Gradle workers one build gets. **Save** goes back to the queue, which takes the
  change at once.

![The settings of the queue](docs/settings.png)

The app watches, and changes nothing but these settings. Quit it or kill it, and no build notices.

## Install

It needs Windows 10 or newer and gradle-queue with the `gradleq watch` command,
[set up for Windows](https://github.com/xelon-ua/gradle-queue#windows). The app is one file and needs nothing
else.

```powershell
git clone https://github.com/xelon-ua/gradle-queue-tray.git
cd gradle-queue-tray
.\install.ps1
```

This downloads the app of the [latest release](https://github.com/xelon-ua/gradle-queue-tray/releases/latest),
puts it into `%LOCALAPPDATA%\Programs\gradle-queue-tray`, adds it to the Start menu and starts it.
`.\install.ps1 -Startup` also starts it after every sign-in. `.\install.ps1 -Build` builds it from the
checkout instead, which needs [Rust](https://rustup.rs).

Or without the script: download `gradle-queue-tray.exe` from the release and start it from where you keep it.
It is not signed, so Windows asks once whether to run a file from the internet.

Windows puts a new icon among the hidden ones, behind the arrow next to the clock. Drag it out to the taskbar to
keep it in sight.

**Update:** `git pull; .\install.ps1`. **Remove:** `.\install.ps1 -Uninstall`.

## Good to know

- **Refresh** sets how often the app looks at the queue: 1 to 30 seconds, 2 at first. A longer interval
  costs less.
- The chart fills up while the app runs: the queue itself remembers less than a minute.
- `gradleq` is looked for in `%USERPROFILE%\.local\bin`, on `PATH` and in `%LOCALAPPDATA%\gradle-queue\bin`.
  When it is somewhere else, the app asks for it. `GRADLEQ` in the environment of the app names one outright.
- A queue in another place than `%USERPROFILE%\.gradle-queue` needs `GRADLEQ_HOME` in the environment of the
  app: `setx GRADLEQ_HOME C:\path`, then start the app again.
- **Settings** writes the `config.json` of the queue: the five settings it shows, and every other one in the
  file stays as it is. A box with the default takes the setting out of the file, so the queue goes on working
  it out. What the queue would refuse is not written, and the page says why. **Open the file** is for the
  settings the page does not show.
- The app is one file of about 0.5 MB and holds a few megabytes of memory. While its panel is closed it only
  reads a line of `gradleq watch` every few seconds.

How it works inside, and why: [docs/design.md](docs/design.md).

## Develop

```powershell
cargo test                 # all tests; they use a script in the place of gradleq
$env:GRADLEQ = "..\gradle-queue\bin\gradleq"; $env:GRADLEQ_HOME = "$env:TEMP\queue"
cargo test --test e2e      # the app's reading and cancelling against a real queue of its own
cargo test --test render   # every state of the panel and the icon as a picture, in target\screenshots
cargo build --release      # target\release\gradle-queue-tray.exe
```

## License

[MIT](LICENSE)
