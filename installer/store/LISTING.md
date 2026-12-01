# Microsoft Store submission notes

Everything to paste into Partner Center for WindyLand. The package itself
comes from `.\build-store.ps1` (after `cargo build --release`), output in
`target\store\WindyLand-<version>.msix`. Upload it unsigned; the Store signs it.

## Before the first build
Fill `installer\store\identity.json` from Partner Center > WindyLand >
Product management > Product identity (Package/Identity/Name,
Package/Identity/Publisher, Package/Properties/PublisherDisplayName).

## Pricing and availability
- Price: Free. Markets: all.
- Visibility: Public (or Private / hidden link for a first trial).

## Properties
- Category: Productivity (subcategory none), or Utilities & tools.
- Privacy policy URL: https://github.com/shabab239/WindyLand/blob/main/PRIVACY.md
- Website: https://shabab239.github.io/WindyLand/
- Support contact: https://github.com/shabab239/WindyLand/issues
- System requirements: Windows 10 version 2004 or later, Windows 11 recommended.

## Age ratings
Utility app: no violence, no user-generated content shared with others, no
purchases, no location sharing. It does make network requests (lyrics from
LRCLIB, nothing else in the Store copy).

## Restricted capabilities (the "why do you need this" boxes)
- **runFullTrust**: WindyLand is a classic Win32 desktop app written in Rust.
  It draws an always-on-top overlay window at the screen edge, shows the media
  session, a tray icon and hotkeys, which need a full-trust desktop process.
- **unvirtualizedResources**: removed. The Store denied it (17 Nov 2026), so
  the Store copy runs with normal AppData virtualization. Hermes can't be
  hooked from it (shown as "GitHub version only"); Claude Code and Codex
  hooks work because their files sit outside AppData.

## Store listing (English)

**Product name:** WindyLand

**Short description** (one line):
A Dynamic Island for Windows: music, AI agents, tools and reminders in a small notch.

**Description:**
WindyLand puts a small, living notch at the edge of your screen, like the
Dynamic Island on a phone. Hover it to open, move away and it gets out of
the way.

- Music from Spotify, your browser or any player, with synced lyrics.
- AI agents: see when Hermes, Claude Code or Codex is working, waiting for
  your OK, or done.
- Tools: a color picker for anything on screen, a calculator that answers as
  you type, QR codes, a unit converter (including katha, bigha and maund)
  and world time zones.
- Clipboard history (off until you turn it on): click to paste, search, pin
  and snippets. Optional preview of what you just copied.
- Timer, stopwatch, Pomodoro, to-do reminders, a water reminder and prayer
  times.
- Your Windows notifications, volume, charging, Bluetooth and mic/camera
  in-use dots, right in the notch.
- File shelf and screenshots: drop files on the notch, drag them out later.
- 8 mascots, 4 styles, any screen edge, or a mascot on the taskbar.
- Slims down over maximized windows and hides for full-screen games and
  movies.

Free and open source (MIT). No account, no tracking: everything stays on
your PC. The only network request is for song lyrics (LRCLIB).

**What's new in this version:**
A mascot on your taskbar: it sits in the empty corner, like the weather, and
the panel opens right above it.

**Search terms** (up to 7):
dynamic island, notch, lyrics, clipboard history, pomodoro, color picker, taskbar

**Screenshots** (1366 x 768 or larger; these are 1600 px wide):
docs/images/hero.png, lyrics.png, agents.png, tools.png, clipboard.png,
monitor.png, alerts.png, styles.png

## Notes for certification (optional box)
WindyLand is an always-on-top notch at the top of the screen. Hover the
small black notch at the top centre to open it; right-click it for Settings.
The welcome tour appears on first start. The Store copy does not update
itself; startup uses the package's startup task (Settings > General > Start
with Windows).
