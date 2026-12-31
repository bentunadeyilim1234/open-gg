<p align="center"><img src="docs/banner.svg" alt="OpenGG" width="100%"></p>

<p align="center">
  <a href="https://github.com/bentunadeyilim1234/open-gg/actions/workflows/build.yml"><img src="https://github.com/bentunadeyilim1234/open-gg/actions/workflows/build.yml/badge.svg" alt="build"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%2F11-0078d4" alt="Windows">
</p>

**OpenGG** is an open source, lightweight replacement for SteelSeries GG / Sonar on Windows. It gives you
Sonar's virtual channels (Game, Chat, Media, Aux, Microphone), a parametric equalizer with all your Sonar
presets, ChatMix, AI microphone noise cancelling and your Arctis headset's battery and settings — in a
native Rust app that uses a few megabytes of memory instead of a browser runtime.

> OpenGG is a community project. It is not affiliated with or endorsed by SteelSeries.

## Features

- **Virtual channels** — Game, Chat, Media, Aux and Microphone, each with its own volume, mute, meter and preset.
  Drag an app between columns to route it. Or use **Single EQ** mode: one equalizer for all sound.
- **Equalizer** — 10 bands, peaking / shelf / pass filters, drag points on the curve or type exact values.
  Bass and treble boost, 7.1 virtual surround for games, hold-to-compare A/B, Ctrl+Z undo.
- **Your Sonar presets** — imported from GG on first run; "Restore from SteelSeries GG" brings any preset back.
  Star favorites and switch them from the tray or a hotkey.
- **Microphone** — RNNoise (light) or DeepFilterNet3 (best) noise cancelling, noise gate, compressor,
  studio voice and mic monitoring.
- **Headset** (Arctis Nova 5 / 5X) — battery, sidetone, mic volume and light, volume limiter, auto-off,
  low-battery notification.
- **Hotkeys** — rebind any action (mute mic, effects, next preset per channel, mic monitor, A/B compare,
  show window, switch mode), with optional activation sounds.
- **Small** — the engine runs in the tray as one process (about 25 MB of private memory, AI noise cancelling
  included); the window is a separate process that can be closed to free its memory, or kept warm for instant opening.
  See [OpenGG vs SteelSeries GG](#opengg-vs-steelseries-gg).
- Themes (Dark, Light, Mocha and your own JSON themes), a built-in title bar (or Windows' own, in Settings),
  English and Turkish, update check from GitHub releases with one-click install.

## Screenshots

| | Light | Dark |
|---|---|---|
| **Mixer** | ![Mixer, light theme](docs/screenshots/mixer-light.png) | ![Mixer, dark theme](docs/screenshots/mixer-dark.png) |
| **Equalizer** | ![Equalizer, light theme](docs/screenshots/equalizer-light.png) | ![Equalizer, dark theme](docs/screenshots/equalizer-dark.png) |
| **Microphone** | ![Microphone, light theme](docs/screenshots/microphone-light.png) | ![Microphone, dark theme](docs/screenshots/microphone-dark.png) |
| **Headset** | ![Headset, light theme](docs/screenshots/headset-light.png) | ![Headset, dark theme](docs/screenshots/headset-dark.png) |
| **Settings** | ![Settings, light theme](docs/screenshots/settings-light.png) | ![Settings, dark theme](docs/screenshots/settings-dark.png) |
| **Setup: choosing a driver** | ![Setup: choosing a driver, light theme](docs/screenshots/setup-driver-light.png) | ![Setup: choosing a driver, dark theme](docs/screenshots/setup-driver-dark.png) |

Taken with sample data.

## Status

| Area | Works | Needs work |
|---|---|---|
| Virtual channels (Sonar driver) | Game / Chat / Media / Aux / Mic, per-app routing, ChatMix | — |
| VB-Audio Virtual Cable | Single EQ on "CABLE Input", mic on cable B | Only one channel; no ChatMix or routing |
| Equalizer | 10-band EQ, Sonar-accurate curves, presets, A/B, undo, click-free switching | — |
| Virtual surround | 7.1 HRTF-style downmix for the Game channel | Not tuned per headset |
| Microphone | RNNoise, DeepFilterNet3, gate, compressor, studio voice, monitor | No echo cancellation (AEC) yet |
| Headset | Arctis Nova 5 / 5X: battery, sidetone, mic volume / light, limiter, auto-off | Other Arctis models are not supported yet |
| Driver install | Installs the Sonar driver from GG's files or OpenGG's own copy | Tested on a few machines only |
| Hotkeys and sounds | Rebindable global hotkeys, conflict detection, 5 built-in sounds | — |
| Updates | Daily or on-demand check of GitHub releases, release notes and one-click install and restart in the app | Installs only when you click; a program folder that needs admin rights (Program Files) cannot update itself |
| Platforms | Windows 10 / 11, x64 | No macOS or Linux |

## OpenGG vs SteelSeries GG

Measured on one PC (Intel Core i9-13980HX, 32 threads, Windows 11), SteelSeries GG 2026 with Sonar on against
OpenGG with DeepFilterNet3 noise cancelling, both idle with no sound playing. CPU is the share of one core
over 30 s; memory is private bytes summed over all of the app's processes.

| | SteelSeries GG (Sonar on) | OpenGG |
|---|---|---|
| Install size | 1.3 GB | 53 MB (two exes) |
| Processes, in the tray / window open | 5 / 13 | 1 / 2 |
| Memory, in the tray | 341 MB | 25 MB |
| Memory, window open | 839 MB | 117 MB |
| Threads, in the tray | 220 | 15 |
| Cold start until the window appears | 4.6 s | 0.1–0.2 s |
| CPU of the app's processes, in the tray | 0.8 % | 0.8 % with no app using the mic; 1.4–1.7 % (Single EQ) and 2.9 % (5 channels) while it is used |
| Windows audio engine (`audiodg.exe`) memory | 86 MB | 119 MB with no app using the mic; 274 MB while it is used |

The microphone path only runs while something uses it: an app recording the virtual microphone, mic monitoring,
or the window's meter. Otherwise OpenGG closes the microphone streams and keeps the noise-cancelling model loaded,
so it comes back within about half a second. Most of the `audiodg.exe` memory is the headset's own Windows audio
effects (on this laptop, Realtek effects added through Intel Smart Sound), which load for any app that opens the
headset. `audiodg.exe` CPU varied between runs on the same settings (0.1–13 %, the same with older OpenGG
versions), so it is not compared here. Results on other PCs will differ.

## Install

1. Download the latest `OpenGG-…-windows-x64.zip` from [Releases](https://github.com/bentunadeyilim1234/open-gg/releases)
   and unzip it anywhere.
2. Run `open-gg-engine.exe`. The setup guide opens: language, driver, devices, mode, noise cancelling, look.
3. If SteelSeries GG is running, turn Sonar off in GG (or quit GG); OpenGG waits while Sonar is active.

### Which virtual driver?

| | SteelSeries Sonar driver | VB-Audio Virtual Cable |
|---|---|---|
| Channels | Game, Chat, Media, Aux + Microphone | One (Game); the A+B pack adds the microphone |
| ChatMix and app routing | Yes | No |
| Install | Comes with SteelSeries GG; OpenGG can keep a local copy of it on your PC | Own installer from [vb-audio.com](https://vb-audio.com/Cable/), then restart |
| License | Proprietary SteelSeries software, under SteelSeries' terms | Free (A+B: donationware), under VB-Audio's terms |

You can install both and switch between them in **Settings → Virtual audio driver**; only the affected
audio streams restart.

## Build from source

Requires Rust (stable) and Windows.

```powershell
git clone https://github.com/bentunadeyilim1234/open-gg
cd open-gg
cargo test --workspace --release
cargo build --workspace --release
.\target\release\open-gg-engine.exe
```

Every push to `main` tests and builds a release on GitHub Actions: the version is the workspace version's major.minor
plus the build number (`0.1.<run>`), and the zip is attached to a `v0.1.<run>` release with notes generated
from the commits. The app's update check finds it from there.

For day-to-day work use the `fast` profile: the same optimizations without LTO, so a rebuild after a small
change takes seconds instead of minutes. CI tests and builds pull requests with it; releases use `release`
(thin LTO).

```powershell
cargo build --workspace --profile fast
.\target\fast\open-gg-engine.exe
```

Debug builds (`cargo run`) optimize all dependencies, so audio processing stays fast enough to use.

### Architecture

| Crate | What it does |
|---|---|
| `crates/core` | Shared types: presets, IPC messages, settings, hotkeys, Sonar database import, translations |
| `crates/dsp` | Biquad EQ, surround, gate / compressor, RNNoise and DeepFilterNet denoisers, studio voice |
| `crates/hid` | Arctis Nova 5 base-station protocol (battery, sidetone, mic, light, auto-off) |
| `crates/engine` | `open-gg-engine.exe`: WASAPI capture / render workers, device and driver handling, tray, hotkeys, named-pipe server |
| `crates/ui` | `open-gg.exe`: the egui window, started on demand, talking to the engine over `\\.\pipe\open-gg` |

Settings live in `%APPDATA%\open-gg\state.json` (with a `.bak` and 7 daily backups).

## Privacy

No telemetry and no account. The only network requests are the optional daily update check to the GitHub
releases API, which you can turn off in **About**, and the release download when you click **Update and restart**.

## License

[MIT](LICENSE) © 2026 OpenGG contributors.

OpenGG is built with open source libraries under MIT, Apache-2.0, BSD, Zlib, BSL-1.0, MPL-2.0, Unicode
and OFL-1.1 (fonts) licenses. Every release zip contains `THIRD-PARTY-NOTICES.txt` with their license
texts; `python tools/third_party_notices.py` writes the same file from a checkout.

## Disclaimer

OpenGG is an independent project. It is not affiliated with, endorsed by or sponsored by SteelSeries ApS.
SteelSeries, Arctis, Sonar and GG are trademarks of their respective owners and are used here only to
describe what OpenGG works with.

OpenGG does not include or distribute any SteelSeries software. The optional Sonar driver is SteelSeries'
software: OpenGG only installs it from files SteelSeries GG already put on your computer, and its use stays
subject to SteelSeries' license terms. Arctis headset support was written from publicly documented
protocol facts; no SteelSeries code is used. OpenGG is provided "as is", without warranty of any kind.
