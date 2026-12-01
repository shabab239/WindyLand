<p align="center"><img src="docs/images/hero.png" alt="WindyLand" width="100%"></p>

<p align="center"><a href="https://apps.microsoft.com/detail/9N03MB5MX4D8"><b>Get it from Microsoft Store</b></a> · <a href="https://shabab239.github.io/WindyLand/"><b>Download for Windows</b></a> · <a href="https://shabab239.github.io/WindyLand/">Website</a> · <a href="docs/USER_GUIDE.md">User guide</a></p>

# WindyLand

A living notch for Windows 10 and 11, like the Dynamic Island. Music with
synced lyrics, your Windows notifications, a timer, Pomodoro, to-do
reminders, a water reminder, a file shelf, clipboard history and mic and
camera in-use dots, all in a small pill at the edge of your screen. Hover to
open, move away to close. Free and open source.


## Features

| | |
|---|---|
| <img src="docs/images/lyrics.png" alt="Synced lyrics"> | <img src="docs/images/notifications.png" alt="Windows notifications"> |
| **Now playing + synced lyrics** from any media app, with a visualizer in the cover's colours | **Windows notifications** in the notch, with the app's icon |
| <img src="docs/images/timer.png" alt="Timer"> | <img src="docs/images/pomodoro.png" alt="Pomodoro"> |
| **Timer and stopwatch** with presets, alerts and laps | **Pomodoro** focus sessions |
| <img src="docs/images/todo.png" alt="To-do"> | <img src="docs/images/water.png" alt="Water reminder"> |
| **To-do** with timed reminders | **Water reminder** with an hourly chart |
| <img src="docs/images/shelf.png" alt="File shelf"> | <img src="docs/images/clipboard.png" alt="Clipboard history"> |
| **File shelf**: drop in many files, drag them all out or share them | **Clipboard history**: text, files or images, pin to keep |
| <img src="docs/images/tools.png" alt="Tools"> | <img src="docs/images/prayer.png" alt="Prayer times"> |
| **Tools**: color picker, calculator, QR codes, unit and time-zone converter | **Prayer times** worked out on your PC, with reminders |
| <img src="docs/images/agents.png" alt="AI agents"> | <img src="docs/images/monitor.png" alt="System monitor"> |
| **AI agents**: Hermes, Claude Code and Codex working, waiting for you, done | **System monitor**: CPU, memory, network, also on the closed notch |
| <img src="docs/images/notes.png" alt="Notes"> | <img src="docs/images/settings-more.png" alt="Focus mode and earbuds battery"> |
| **Notes** that save by themselves | **Focus mode, mic muted icon, earbuds battery on the notch** |

<img src="docs/images/styles.png" alt="Notch styles">

<img src="docs/images/alerts.png" alt="Alerts">

Battery, network, Caps Lock, keyboard language, volume and Bluetooth alerts are
built in, and a dot shows while any app uses your microphone or camera.

**Prayer times** are calculated on your PC (no internet), for 16 Bangladesh
cities or any latitude and longitude, with Karachi, MWL, ISNA, Egypt or Makkah
methods, Shafi or Hanafi Asr, per-prayer minute nudges and optional reminders.
Hide any panel you don't use in Settings > Panels, and roll the mouse wheel on
the open notch to switch panels.

<img src="docs/images/settings.png" alt="Settings">

| | |
|---|---|
| <img src="docs/images/mascot.png" alt="Mascots"> | <img src="docs/images/positions.png" alt="Any edge"> |
| **Mascots** that follow your mouse when nothing's on | **Any edge** of any screen |

Your data stays on your PC. The only network requests are to
[LRCLIB](https://lrclib.net) for lyrics and to GitHub to check for updates.
Notifications, clipboard history and the mic and camera dots are read
locally, and notifications and clipboard history are off until you turn them
on. See the [privacy policy](PRIVACY.md).

## Install

**Microsoft Store (easiest):** [get WindyLand from the Store](https://apps.microsoft.com/detail/9N03MB5MX4D8).
It installs with no Windows warning, isn't blocked by Smart App Control, and
the Store keeps it updated. The Store version can show Claude Code and Codex
in the AI agents tab, but not Hermes (Windows keeps Store apps out of
Hermes' settings folder); use the GitHub installer for Hermes.

**GitHub installer:** download `WindyLandSetup-<version>.exe` from the
[website](https://shabab239.github.io/WindyLand/) or
[Releases](https://github.com/shabab239/WindyLand/releases) and run it. It
installs per user, no admin rights needed. A short welcome tour lets you pick
the look, and later versions install with one click from the notch.

**Quick start:** hover the notch to open it, right-click it for settings,
right-click and drag to move it. See the **[User guide](docs/USER_GUIDE.md)**.

**"Smart App Control blocked an app"?** Use the Store version. GitHub releases aren't code signed, and
Windows 11's Smart App Control blocks unsigned apps with no way to allow just
one. The only way to install on such a PC is to turn Smart App Control off in
Windows Security > App & browser control. Note that on many
Windows versions it can't be turned back on without resetting Windows. The
blue "Windows protected your PC" screen is different: click **More info** >
**Run anyway**.

## Build

Needs Rust (stable, GNU or MSVC toolchain).

```powershell
cargo build --release                       # target\release\windyland.exe
.\target\release\windyland.exe --selftest   # headless checks
.\build.ps1                                 # build + icon + self-test + installer (Inno Setup 6)
python docs\tools\make_images.py shots      # regenerate the screenshots (Pillow, numpy)
```

Releases are built by GitHub Actions from the version tag
(`.github/workflows/release.yml`).

## Adding a feature

Each feature is one file in `src/modules/` implementing the `Module` trait.
Copy `src/modules/example.rs` and register it in `modules::all()`.
Mascots live in `src/mascot.rs`: add a variant to `store::Mascot` and a draw
function.

## Credits

WindyLand was inspired by [Nusa](https://rama2555.github.io/nusa/), a
living notch for Windows by rama2555. WindyLand is written from scratch and shares no
code with Nusa.

## License

[MIT](LICENSE)
