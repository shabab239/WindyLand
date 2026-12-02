//! Focus mode. While it is on, WindyLand's chatty alerts wait: water
//! reminders, Bluetooth connects, copy previews, network changes, update
//! offers and mirrored Windows notifications. When it ends, one summary
//! says how many waited and the newest of each kind shows. Timers, the
//! Pomodoro, to-do reminders, prayer bells, low battery, mic and agent
//! alerts always get through.
//!
//! It turns on by itself during Pomodoro focus sessions and by hand with
//! the Focus chip in the Pomodoro panel; a small moon beside the notch
//! shows it is on. While Windows' own Do not disturb is on, the same
//! alerts wait too, but quietly: no moon and no summary. Windows turns
//! Do not disturb on by itself for full-screen apps, games and at set
//! hours, so an icon for it would come and go for no visible reason (and
//! float over a full-screen video). Both can be switched off in
//! Settings > More.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use crate::gfx::*;
use crate::modules::{Ctx, Module, Rel, Toast};
use crate::time::unix_now;

/// Turned on by hand (the Pomodoro panel chip).
pub static MANUAL: AtomicBool = AtomicBool::new(false);
/// A Pomodoro focus session is running (set by `pomodoro.rs`).
pub static POMO: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static HELD: Mutex<Vec<Toast>> = Mutex::new(Vec::new());
static RELEASE: Mutex<Vec<Toast>> = Mutex::new(Vec::new());

pub const MOON: &str = "\u{E708}";
pub const COLOR: Color = col::PURPLE;
/// Toast button: turn Focus mode off.
const A_OFF: u32 = 1;

/// Alerts that wait during Focus mode (by toast key).
const HOLD: [&str; 8] = ["water", "water-refill", "bt", "copy", "net", "update", "notif", "example"];

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// This toast should wait until Focus mode ends.
pub fn holds(t: &Toast) -> bool {
    active() && HOLD.contains(&t.key)
}

pub fn hold(t: Toast) {
    let mut h = HELD.lock().unwrap();
    h.push(t);
    let extra = h.len().saturating_sub(50);
    h.drain(..extra);
}

/// Alerts to show now that Focus mode is over (taken once).
pub fn released() -> Vec<Toast> {
    std::mem::take(&mut *RELEASE.lock().unwrap())
}

pub fn held_count() -> usize {
    HELD.lock().unwrap().len()
}

/// Turn the hand-made Focus mode on or off.
pub fn set_manual(on: bool) {
    MANUAL.store(on, Ordering::Relaxed);
}

#[derive(Default)]
pub struct Focus {
    was: bool,
    since: f64,
    /// Why it is on right now ("", "manual", "windows", "pomodoro").
    why: &'static str,
}

impl Focus {
    pub fn new() -> Focus {
        Focus::default()
    }

    fn reason(&self, ctx: &Ctx) -> &'static str {
        let win = ctx.settings.extra.get("focus_windows").map_or(true, |v| v != "0");
        let pomo = ctx.settings.extra.get("focus_pomodoro").map_or(true, |v| v != "0");
        if MANUAL.load(Ordering::Relaxed) {
            "manual"
        } else if pomo && POMO.load(Ordering::Relaxed) {
            "pomodoro"
        } else if win && crate::modules::notifs::quiet() {
            "windows"
        } else {
            ""
        }
    }

    fn update(&mut self, ctx: &mut Ctx) {
        let why = self.reason(ctx);
        let on = !why.is_empty();
        ACTIVE.store(on, Ordering::Relaxed);
        if on && !self.was {
            self.since = unix_now();
            if why == "manual" {
                ctx.toast(
                    Toast::new("focus", MOON, COLOR, "Focus mode on", "Chatty alerts wait until you're done")
                        .action("Turn off", A_OFF)
                        .secs(3.5),
                );
            }
        }
        if !on && self.was {
            let held = std::mem::take(&mut *HELD.lock().unwrap());
            let mins = ((unix_now() - self.since) / 60.0).round() as i64;
            if held.is_empty() {
                if self.why == "manual" {
                    ctx.toast(Toast::new("focus", MOON, COLOR, "Focus mode off", format!("{mins} min, nothing waited")).secs(2.5));
                }
            } else {
                let n = held.len();
                // Windows' own Do not disturb ending needs no summary.
                if self.why != "windows" {
                    ctx.toast(
                        Toast::new("focus", MOON, COLOR, "Focus over", format!("{n} alert{} waited while you focused", if n == 1 { "" } else { "s" }))
                            .right(format!("{mins} min"))
                            .secs(4.0),
                    );
                }
                // The newest of each kind, at most four.
                let mut out: Vec<Toast> = Vec::new();
                for t in held.into_iter().rev() {
                    if !out.iter().any(|o| o.key == t.key) {
                        out.push(t);
                    }
                }
                out.truncate(4);
                out.reverse();
                RELEASE.lock().unwrap().extend(out);
            }
        }
        self.was = on;
        self.why = why;
    }
}

impl Module for Focus {
    fn title(&self) -> &'static str {
        "Focus"
    }
    fn has_tab(&self) -> bool {
        false
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        self.update(ctx);
    }

    fn action(&mut self, id: u32, _rel: Rel, ctx: &mut Ctx) {
        if id == A_OFF {
            set_manual(false);
            self.update(ctx);
        }
    }

    fn tip(&self, id: u32) -> &'static str {
        match id {
            A_OFF => "Turn Focus mode off",
            _ => "",
        }
    }

    fn status_icons(&self) -> Vec<(&'static str, Color)> {
        // Only for a Focus mode you (or your Pomodoro) started. Windows'
        // Do not disturb holds alerts without an icon.
        if active() && self.why != "windows" {
            vec![(MOON, COLOR)]
        } else {
            Vec::new()
        }
    }

    fn debug_state(&self) -> String {
        format!("focus {} ({}), {} waiting", if active() { "on" } else { "off" }, if self.why.is_empty() { "-" } else { self.why }, held_count())
    }
}
