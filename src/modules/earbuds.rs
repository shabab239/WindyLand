//! Bluetooth battery. Windows keeps the battery level that earbuds,
//! headsets (hands-free profile) and Bluetooth LE mice and keyboards report
//! as a device property; this reads it every 10 s on a worker thread (no
//! pairing, no permission prompts, nothing leaves the PC).
//!
//! - Connected earbuds / headset: their battery shows on the closed notch
//!   (Settings > More > "Earbuds battery on notch", on by default).
//! - Any connected Bluetooth device: an alert at 20% and again at 10%.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use windows::core::*;
use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::app::WM_APP_WAKE;
use crate::gfx::*;
use crate::modules::{Ctx, Module, Rel, Toast};
use crate::ui::Ui;

/// `--render-docs` / self-test: a made-up pair of earbuds.
pub const A_DEMO: u32 = 990;

#[derive(Clone, Debug, PartialEq)]
pub struct Dev {
    pub name: String,
    /// Earbuds / headset (classic Bluetooth audio); false for LE mice etc.
    pub audio: bool,
    pub battery: u8,
}

/// Self-test: replace what the watcher found.
pub static TEST_DEVS: Mutex<Option<Vec<Dev>>> = Mutex::new(None);
/// Latest battery by device name (for the "Connected" toast in system.rs).
static LEVELS: Mutex<BTreeMap<String, u8>> = Mutex::new(BTreeMap::new());

pub fn battery_of(name: &str) -> Option<u8> {
    LEVELS.lock().unwrap().get(name).copied()
}

/// DEVPKEY_Bluetooth_Battery {104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2.
const BATTERY_KEY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5), pid: 2 };

/// Battery level by Bluetooth address (12 hex digits, upper case), from
/// every present BTHENUM (classic) and BTHLE device node. bool = classic.
fn battery_by_address() -> BTreeMap<String, (u8, bool)> {
    let mut out = BTreeMap::new();
    for (enumerator, classic) in [("BTHENUM", true), ("BTHLE", false)] {
        unsafe {
            let filter = HSTRING::from(enumerator);
            let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
            let mut len = 0u32;
            if CM_Get_Device_ID_List_SizeW(&mut len, &filter, flags) != CR_SUCCESS || len == 0 {
                continue;
            }
            let mut buf = vec![0u16; len as usize];
            if CM_Get_Device_ID_ListW(&filter, &mut buf, flags) != CR_SUCCESS {
                continue;
            }
            for id in buf.split(|&c| c == 0).filter(|s| !s.is_empty()) {
                let sid = String::from_utf16_lossy(id);
                let mut wid: Vec<u16> = id.to_vec();
                wid.push(0);
                let mut dn = 0u32;
                if CM_Locate_DevNodeW(&mut dn, PCWSTR(wid.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
                    continue;
                }
                let mut ty = DEVPROPTYPE(0);
                let mut val = [0u8; 4];
                let mut size = val.len() as u32;
                if CM_Get_DevNode_PropertyW(dn, &BATTERY_KEY, &mut ty, Some(val.as_mut_ptr()), &mut size, 0) != CR_SUCCESS || size < 1 {
                    continue;
                }
                if let Some(addr) = address_of(&sid) {
                    let level = val[0].min(100);
                    out.entry(addr).or_insert((level, classic));
                }
            }
        }
    }
    out
}

/// The Bluetooth address inside a device instance id: the 12 hex digits
/// after the last '&' (`...&840F2AFEBA23_C00000000`, `...&0&C34A02E381A9`).
pub fn address_of(instance: &str) -> Option<String> {
    let tail = instance.rsplit('&').next()?;
    let hex: String = tail.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    (hex.len() == 12).then(|| hex.to_ascii_uppercase())
}

/// The address at the end of a WinRT Bluetooth device id
/// (`Bluetooth#Bluetooth00:1a:..-84:0f:2a:fe:ba:23`).
pub fn address_of_winrt(id: &str) -> Option<String> {
    let tail = id.rsplit('-').next()?;
    let hex: String = tail.chars().filter(|c| *c != ':').collect();
    (hex.len() == 12 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| hex.to_ascii_uppercase())
}

/// Connected Bluetooth devices: (name, address).
fn connected() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let selectors = [
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected),
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected),
    ];
    for sel in selectors.into_iter().flatten() {
        let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&sel) else { continue };
        let Ok(list) = op.get() else { continue };
        let n = list.Size().unwrap_or(0);
        for i in 0..n {
            let Ok(d) = list.GetAt(i) else { continue };
            let (Ok(name), Ok(id)) = (d.Name(), d.Id()) else { continue };
            if let Some(a) = address_of_winrt(&id.to_string()) {
                out.push((name.to_string(), a));
            }
        }
    }
    out
}

pub fn scan() -> Vec<Dev> {
    let levels = battery_by_address();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (name, addr) in connected() {
        if !seen.insert(addr.clone()) {
            continue;
        }
        if let Some(&(battery, classic)) = levels.get(&addr) {
            out.push(Dev { name, audio: classic, battery });
        }
    }
    out
}

fn spawn_watcher(shared: Arc<Mutex<Option<Vec<Dev>>>>, hwnd: isize) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        loop {
            let devs = scan();
            let changed = shared.lock().unwrap().as_ref() != Some(&devs);
            if changed {
                *shared.lock().unwrap() = Some(devs);
                let _ = PostMessageW(HWND(hwnd as *mut _), WM_APP_WAKE, WPARAM(0), LPARAM(0));
            }
            std::thread::sleep(std::time::Duration::from_secs(10));
        }
    });
}

pub struct Earbuds {
    hwnd: isize,
    started: bool,
    shared: Arc<Mutex<Option<Vec<Dev>>>>,
    devs: Vec<Dev>,
    /// Lowest alert already given per device (20 or 10).
    warned: BTreeMap<String, u8>,
    live_on: bool,
    demo: bool,
}

impl Earbuds {
    pub fn new(hwnd: HWND) -> Earbuds {
        Earbuds { hwnd: hwnd.0 as isize, started: false, shared: Arc::default(), devs: Vec::new(), warned: BTreeMap::new(), live_on: true, demo: false }
    }

    /// The earbuds / headset shown on the notch.
    fn buds(&self) -> Option<&Dev> {
        self.devs.iter().filter(|d| d.audio).min_by_key(|d| d.battery)
    }
}

/// "OnePlus Bullets Wireless Z2 ANC" -> "OnePlus Bullets" (fits a wing).
pub fn short_name(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    let mut out = String::new();
    for w in words {
        if out.len() + w.len() > 14 && !out.is_empty() {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

pub fn level_color(b: u8) -> Color {
    if b <= 15 {
        col::RED
    } else if b <= 30 {
        col::YELLOW
    } else {
        col::GREEN
    }
}

impl Module for Earbuds {
    fn title(&self) -> &'static str {
        "Earbuds"
    }
    fn has_tab(&self) -> bool {
        false
    }

    fn tick(&mut self, ctx: &mut Ctx) {
        self.live_on = ctx.settings.extra.get("bt_battery_live").map_or(true, |v| v != "0");
        let isolated = crate::modules::agents::ISOLATED.load(Ordering::Relaxed);
        if !self.started && !isolated {
            self.started = true;
            spawn_watcher(self.shared.clone(), self.hwnd);
        }
        let test = TEST_DEVS.lock().unwrap().clone();
        let found = match test {
            Some(t) => Some(t),
            None if self.demo => None,
            None => self.shared.lock().unwrap().clone(),
        };
        let Some(devs) = found else { return };
        {
            let mut lv = LEVELS.lock().unwrap();
            lv.clear();
            for d in &devs {
                lv.insert(d.name.clone(), d.battery);
            }
        }
        for d in &devs {
            let warned = self.warned.get(&d.name).copied().unwrap_or(101);
            if d.battery >= 30 {
                self.warned.remove(&d.name);
                continue;
            }
            for lvl in [20u8, 10] {
                if d.battery <= lvl && warned > lvl {
                    self.warned.insert(d.name.clone(), lvl);
                    let g = if d.audio { glyph::HEADPHONE } else { glyph::BLUETOOTH };
                    ctx.toast(
                        Toast::new("bt-battery", g, col::RED, d.name.clone(), if lvl == 10 { "Battery very low, charge it soon" } else { "Battery low" })
                            .right(format!("{}%", d.battery))
                            .progress(d.battery as f32 / 100.0)
                            .secs(4.0)
                            .chime(),
                    );
                }
            }
        }
        self.devs = devs;
    }

    fn action(&mut self, id: u32, _rel: Rel, _ctx: &mut Ctx) {
        if id == A_DEMO {
            self.demo = true;
            self.devs = vec![Dev { name: "Monsoon Buds".into(), audio: true, battery: 72 }];
        }
    }

    fn live(&self) -> Option<u8> {
        (self.live_on && self.buds().is_some()).then_some(4)
    }

    fn live_color(&self) -> Color {
        self.buds().map_or(col::GREEN, |d| level_color(d.battery))
    }

    fn draw_live(&mut self, ui: &mut Ui, left: Rect, right: Rect) {
        let Some(d) = self.buds().cloned() else { return };
        let size = (left.h * 0.46).clamp(9.0, 12.0);
        let mut l = left;
        ui.icon(glyph::HEADPHONE, l.cut_left(left.h, 2.0), (left.h * 0.5).min(13.0), col::TEXT);
        if left.h >= 22.0 {
            ui.text(&short_name(&d.name), l, size, col::DIM, Weight::Regular, Align::Left);
        }
        // Battery: a small bar, then the number.
        let c = level_color(d.battery);
        let mut r = right;
        let num = r.cut_right(ui.measure("100%", size, Weight::Semi) + 2.0, 4.0);
        ui.text(&format!("{}%", d.battery), num, size, c, Weight::Semi, Align::Right);
        let bar = Rect::new(r.r() - 18.0, r.cy() - 4.0, 16.0, 8.0);
        if bar.x > r.x {
            ui.stroke_rr(bar, 2.0, col::TEXT.with_a(0.6), 1.0);
            let f = d.battery as f32 / 100.0;
            ui.fill_rr(Rect::new(bar.x + 2.0, bar.y + 2.0, ((bar.w - 4.0) * f).max(1.0), bar.h - 4.0), 1.0, c);
            ui.fill_rect(Rect::new(bar.r(), bar.cy() - 1.5, 1.5, 3.0), col::TEXT.with_a(0.6));
        }
    }

    fn debug_state(&self) -> String {
        if self.devs.is_empty() {
            return "no connected Bluetooth device reports a battery".into();
        }
        self.devs.iter().map(|d| format!("{} {}%{}", d.name, d.battery, if d.audio { " (audio)" } else { "" })).collect::<Vec<_>>().join(", ")
    }
}
