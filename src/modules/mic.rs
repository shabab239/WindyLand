//! Microphone muted indicator. While the default recording device
//! (Windows' default or default-communications one) is muted, from the
//! taskbar, Windows' settings, an app or a headset button, a small red
//! mic-off icon sits beside the notch. The state is read once a second.

use std::sync::atomic::{AtomicU8, Ordering};

use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

use crate::gfx::*;
use crate::modules::{Ctx, Module};
use crate::time::unix_now;

pub const MIC_OFF: &str = "\u{EC54}";
/// Isolated runs (self-test) never read the real microphone: this fake
/// state stands in (1 = on, 2 = muted).
pub static FAKE: AtomicU8 = AtomicU8::new(1);

fn isolated() -> bool {
    crate::modules::agents::ISOLATED.load(Ordering::Relaxed)
}

/// Endpoint volume controls of the default recording devices.
fn endpoints() -> Vec<IAudioEndpointVolume> {
    let mut out = Vec::new();
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return out };
        let mut ids: Vec<String> = Vec::new();
        for role in [eConsole, eCommunications] {
            let Ok(dev) = en.GetDefaultAudioEndpoint(eCapture, role) else { continue };
            let id = dev.GetId().ok().and_then(|p| {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            });
            if let Some(id) = &id {
                if ids.contains(id) {
                    continue;
                }
                ids.push(id.clone());
            }
            if let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                out.push(ep);
            }
        }
    }
    out
}

/// Muted? None when there is no microphone.
pub fn read() -> Option<bool> {
    if isolated() {
        return Some(FAKE.load(Ordering::Relaxed) == 2);
    }
    let eps = endpoints();
    let first = eps.first()?;
    unsafe { first.GetMute().ok().map(|b| b.as_bool()) }
}

#[derive(Default)]
pub struct Mic {
    muted: Option<bool>,
    last: f64,
    /// Cached device controls, looked up again every 10 s (the default
    /// device can change).
    eps: Vec<IAudioEndpointVolume>,
    eps_at: f64,
}

impl Mic {
    pub fn new() -> Mic {
        Mic::default()
    }
}

impl Module for Mic {
    fn title(&self) -> &'static str {
        "Mic"
    }
    fn has_tab(&self) -> bool {
        false
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        let now = unix_now();
        if now - self.last >= 0.9 {
            self.last = now;
            if isolated() {
                self.muted = read();
                return;
            }
            if now - self.eps_at > 10.0 {
                self.eps = endpoints();
                self.eps_at = now;
            }
            self.muted = self.eps.first().and_then(|e| unsafe { e.GetMute().ok().map(|b| b.as_bool()) });
        }
    }

    fn status_icons(&self) -> Vec<(&'static str, Color)> {
        if self.muted == Some(true) {
            vec![(MIC_OFF, col::RED)]
        } else {
            Vec::new()
        }
    }

    fn debug_state(&self) -> String {
        match self.muted {
            Some(m) => format!("microphone {}", if m { "muted" } else { "on" }),
            None => "no microphone".into(),
        }
    }
}
