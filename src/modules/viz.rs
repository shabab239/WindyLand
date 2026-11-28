//! Music visualizer (issue #8): what your speakers play, as frequency bands,
//! drawn in the album cover's colours.
//!
//! A background thread reads the default output device in loopback mode
//! (WASAPI), only while music is playing and the visualizer is on. The sound
//! stays in memory and is reduced to a few band levels at once; nothing is
//! recorded, saved or sent anywhere.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

use crate::gfx::*;
use crate::ui::Ui;

/// Number of frequency bands (log-spaced, 50 Hz to 14 kHz).
pub const BANDS: usize = 24;
/// FFT size: about 43 ms at 48 kHz, 23 Hz per bin.
const N: usize = 2048;
const LO_HZ: f32 = 50.0;
const HI_HZ: f32 = 14_000.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    Bars,
    Wave,
    Pulse,
    Off,
}

impl Style {
    pub const ALL: [Style; 4] = [Style::Bars, Style::Wave, Style::Pulse, Style::Off];
    pub fn key(self) -> &'static str {
        match self {
            Style::Bars => "bars",
            Style::Wave => "wave",
            Style::Pulse => "pulse",
            Style::Off => "off",
        }
    }
    pub fn from_key(k: &str) -> Style {
        Style::ALL.into_iter().find(|s| s.key() == k).unwrap_or(Style::Bars)
    }
    pub fn next(self) -> Style {
        let i = Style::ALL.iter().position(|s| *s == self).unwrap_or(0);
        Style::ALL[(i + 1) % Style::ALL.len()]
    }
}

struct Shared {
    bands: [f32; BANDS],
    /// unix time of the last analysed packet (0 = never)
    at: f64,
    status: String,
}

static SHARED: Mutex<Shared> = Mutex::new(Shared { bands: [0.0; BANDS], at: 0.0, status: String::new() });
static WANT: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
/// Self-test / docs: fixed band levels instead of the real capture.
pub static TEST_BANDS: Mutex<Option<[f32; BANDS]>> = Mutex::new(None);

/// Ask for (or stop) the loopback capture. Cheap to call every tick.
pub fn set_wanted(on: bool) {
    WANT.store(on, Ordering::Relaxed);
    if on && !RUNNING.swap(true, Ordering::AcqRel) {
        let _ = std::thread::Builder::new().name("viz".into()).spawn(capture_thread);
    }
}

/// Current band levels (0..1), or None when there's no fresh audio data.
pub fn bands() -> Option<[f32; BANDS]> {
    if let Some(b) = *TEST_BANDS.lock().unwrap() {
        return Some(b);
    }
    let s = SHARED.lock().unwrap();
    (crate::time::unix_now() - s.at < 0.6).then_some(s.bands)
}

/// One-line state for the self-test report.
pub fn status() -> String {
    SHARED.lock().unwrap().status.clone()
}

// ------------------------------------------------------------- capture

struct Capture {
    client: IAudioClient,
    cap: IAudioCaptureClient,
    channels: usize,
    float: bool,
    bits: u16,
    rate: f32,
}

impl Drop for Capture {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

unsafe fn open() -> windows::core::Result<Capture> {
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let dev = en.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
    let fmt = client.GetMixFormat()?;
    let f = &*fmt;
    // WAVE_FORMAT_IEEE_FLOAT (3), or EXTENSIBLE (0xFFFE) with a float sub-format
    // (the GUID's first field, right after the 24-byte extensible header).
    let sub = if f.wFormatTag == 0xFFFE { *((fmt as *const u8).add(24) as *const u32) } else { 0 };
    let float = f.wFormatTag == 3 || (f.wFormatTag == 0xFFFE && sub == 3);
    let (channels, bits, rate) = (f.nChannels.max(1) as usize, f.wBitsPerSample, f.nSamplesPerSec as f32);
    // 200 ms buffer; we drain it every ~10 ms.
    let r = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, fmt, None);
    CoTaskMemFree(Some(fmt as *const _));
    r?;
    let cap: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    Ok(Capture { client, cap, channels, float, bits, rate })
}

fn capture_thread() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut cap: Option<Capture> = None;
    let mut ring: Vec<f32> = Vec::with_capacity(N * 2);
    let mut smooth = [0.0f32; BANDS];
    let mut last_packet = std::time::Instant::now();
    let mut last_fft = std::time::Instant::now();
    let mut idle_since: Option<std::time::Instant> = None;
    loop {
        if !WANT.load(Ordering::Relaxed) {
            // Let go of the device after a few idle seconds.
            let since = *idle_since.get_or_insert_with(std::time::Instant::now);
            if since.elapsed().as_secs_f32() > 3.0 && cap.is_some() {
                cap = None;
                ring.clear();
                smooth = [0.0; BANDS];
                SHARED.lock().unwrap().status = "idle (released the device)".into();
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
            continue;
        }
        idle_since = None;
        if cap.is_none() {
            match unsafe { open() } {
                Ok(c) => {
                    SHARED.lock().unwrap().status = format!("capturing {} Hz, {} ch, {}-bit {}", c.rate, c.channels, c.bits, if c.float { "float" } else { "pcm" });
                    cap = Some(c);
                }
                Err(e) => {
                    SHARED.lock().unwrap().status = format!("no capture: {e}");
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    continue;
                }
            }
        }
        let c = cap.as_ref().unwrap();
        let mut broken = false;
        loop {
            let n = match unsafe { c.cap.GetNextPacketSize() } {
                Ok(n) => n,
                Err(_) => {
                    broken = true;
                    break;
                }
            };
            if n == 0 {
                break;
            }
            let mut data: *mut u8 = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            if unsafe { c.cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None) }.is_err() {
                broken = true;
                break;
            }
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            for f in 0..frames as usize {
                let mut sum = 0.0f32;
                if !silent && !data.is_null() {
                    for ch in 0..c.channels {
                        let i = f * c.channels + ch;
                        sum += unsafe {
                            match (c.float, c.bits) {
                                (true, 32) => *(data as *const f32).add(i),
                                (false, 16) => *(data as *const i16).add(i) as f32 / 32768.0,
                                (false, 32) => *(data as *const i32).add(i) as f32 / 2147483648.0,
                                _ => 0.0,
                            }
                        };
                    }
                }
                ring.push(sum / c.channels as f32);
            }
            let _ = unsafe { c.cap.ReleaseBuffer(frames) };
            last_packet = std::time::Instant::now();
        }
        if broken {
            // Device changed (headphones plugged in...): open the new default.
            cap = None;
            std::thread::sleep(std::time::Duration::from_millis(500));
            continue;
        }
        if ring.len() > N {
            let cut = ring.len() - N;
            ring.drain(..cut);
        }
        if last_fft.elapsed().as_millis() >= 30 {
            last_fft = std::time::Instant::now();
            // Nothing arriving (paused, silence): fall toward zero.
            let target = if ring.len() == N && last_packet.elapsed().as_millis() < 150 { analyze(&ring, cap.as_ref().map_or(48_000.0, |c| c.rate)) } else { [0.0; BANDS] };
            for (s, t) in smooth.iter_mut().zip(target) {
                *s += (t - *s) * if t > *s { 0.7 } else { 0.28 };
            }
            let mut sh = SHARED.lock().unwrap();
            sh.bands = smooth;
            sh.at = crate::time::unix_now();
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

// ------------------------------------------------------------ analysis

/// In-place radix-2 FFT (re, im of length N, a power of two).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let (wr, wi) = (ang.cos(), ang.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f32, 0.0f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// Edges of band `i` in Hz.
pub fn band_hz(i: usize) -> (f32, f32) {
    let k = (HI_HZ / LO_HZ).ln() / BANDS as f32;
    (LO_HZ * (k * i as f32).exp(), LO_HZ * (k * (i + 1) as f32).exp())
}

/// Band levels 0..1 for the last N mono samples.
pub fn analyze(samples: &[f32], rate: f32) -> [f32; BANDS] {
    let n = N.min(samples.len()).next_power_of_two().min(N);
    let s = &samples[samples.len() - n..];
    let mut re: Vec<f32> = s.iter().enumerate().map(|(i, v)| v * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (n - 1) as f32).cos())).collect();
    let mut im = vec![0.0f32; n];
    fft(&mut re, &mut im);
    let hz_per_bin = rate / n as f32;
    let mut out = [0.0f32; BANDS];
    for (b, o) in out.iter_mut().enumerate() {
        let (lo, hi) = band_hz(b);
        let k0 = ((lo / hz_per_bin).floor() as usize).max(1);
        let k1 = ((hi / hz_per_bin).ceil() as usize).max(k0 + 1).min(n / 2);
        let mut m = 0.0f32;
        for k in k0..k1 {
            m = m.max((re[k] * re[k] + im[k] * im[k]).sqrt());
        }
        // A full-scale sine peaks near n/4 with the Hann window.
        let amp = m / (n as f32 / 4.0);
        // Higher bands carry less energy in music: tilt +3 dB per octave.
        let tilt = 3.0 * ((lo * hi).sqrt() / 1000.0).log2();
        let db = 20.0 * (amp + 1e-9).log10() + tilt;
        *o = ((db + 66.0) / 60.0).clamp(0.0, 1.0);
    }
    out
}

/// Made-up moving levels for docs renders (no real audio there).
pub fn demo_bands(t: f64) -> [f32; BANDS] {
    let mut b = [0.0f32; BANDS];
    for (i, v) in b.iter_mut().enumerate() {
        let x = i as f64 / BANDS as f64;
        let base = 0.85 - 0.45 * x;
        let wob = 0.18 * ((t * (3.0 + i as f64 * 0.37)).sin() + (t * 1.7 + i as f64).cos() * 0.5);
        *v = (base + wob).clamp(0.05, 1.0) as f32;
    }
    b
}

// -------------------------------------------------------------- colours

fn hue_sat(c: (f32, f32, f32)) -> (f32, f32, f32) {
    let (r, g, b) = c;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let sat = if max > 0.0 { d / max } else { 0.0 };
    let hue = if d < 1e-6 {
        0.0
    } else if max == r {
        60.0 * (((g - b) / d) % 6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    ((hue + 360.0) % 360.0, sat, max)
}

/// Bright enough to read on the black notch.
fn lift(c: (f32, f32, f32)) -> Color {
    let max = c.0.max(c.1).max(c.2).max(1e-3);
    let k = if max < 0.8 { 0.8 / max } else { 1.0 };
    Color { r: (c.0 * k).min(1.0), g: (c.1 * k).min(1.0), b: (c.2 * k).min(1.0), a: 1.0 }
}

/// Main and second colour of an album cover (premultiplied BGRA, opaque).
pub fn palette(art: &(u32, u32, Vec<u8>)) -> Option<(Color, Color)> {
    let mut buckets: std::collections::HashMap<u16, (f32, f32, f32, f32)> = std::collections::HashMap::new();
    for p in art.2.chunks_exact(4).step_by(3) {
        if p[3] < 128 {
            continue;
        }
        let (r, g, b) = (p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0);
        let (_, sat, val) = hue_sat((r, g, b));
        if val < 0.12 {
            continue; // near black says nothing about the cover
        }
        let key = ((p[2] as u16 >> 4) << 8) | ((p[1] as u16 >> 4) << 4) | (p[0] as u16 >> 4);
        let w = 0.05 + sat * sat * val;
        let e = buckets.entry(key).or_insert((0.0, 0.0, 0.0, 0.0));
        e.0 += w;
        e.1 += r * w;
        e.2 += g * w;
        e.3 += b * w;
    }
    let mut list: Vec<(f32, (f32, f32, f32))> = buckets.values().map(|(w, r, g, b)| (*w, (r / w, g / w, b / w))).collect();
    list.sort_by(|a, b| b.0.total_cmp(&a.0));
    let first = list.first()?.1;
    let (h1, s1, _) = hue_sat(first);
    let second = list
        .iter()
        .skip(1)
        .map(|x| x.1)
        .find(|c| {
            let (h, s, _) = hue_sat(*c);
            let dh = (h - h1).abs().min(360.0 - (h - h1).abs());
            s > 0.2 && (dh > 35.0 || s1 < 0.15)
        })
        .unwrap_or((first.0 * 0.6 + 0.4, first.1 * 0.6 + 0.4, first.2 * 0.6 + 0.4));
    Some((lift(first), lift(second)))
}

// -------------------------------------------------------------- drawing

/// Resample the bands to `n` values (linear).
fn resample(b: &[f32; BANDS], n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let x = if n > 1 { i as f32 * (BANDS - 1) as f32 / (n - 1) as f32 } else { 0.0 };
            let (i0, f) = (x.floor() as usize, x.fract());
            let i1 = (i0 + 1).min(BANDS - 1);
            b[i0] * (1.0 - f) + b[i1] * f
        })
        .collect()
}

/// The visualizer in `r` (open Music panel).
pub fn draw(ui: &mut Ui, r: Rect, bands: &[f32; BANDS], style: Style, c1: Color, c2: Color) {
    let cy = r.cy();
    match style {
        Style::Bars => {
            let (bw, gap) = (4.0, 3.0);
            let n = (((r.w + gap) / (bw + gap)) as usize).max(4);
            let x0 = r.x + (r.w - (n as f32 * (bw + gap) - gap)) / 2.0;
            for (i, v) in resample(bands, n).into_iter().enumerate() {
                let h = (v * r.h).max(2.0);
                let c = c1.lerp(c2, i as f32 / (n - 1) as f32);
                ui.fill_rr(Rect::new(x0 + i as f32 * (bw + gap), cy - h / 2.0, bw, h), 2.0, c.with_a(0.9));
            }
        }
        Style::Wave => {
            // A smooth mirrored envelope, drawn as thin slices.
            let n = (r.w / 2.0) as usize;
            let vals = resample(bands, n);
            for (i, v) in vals.into_iter().enumerate() {
                let h = (v * v * r.h).max(1.0);
                let c = c1.lerp(c2, i as f32 / n.max(2) as f32);
                ui.fill_rect(Rect::new(r.x + i as f32 * 2.0, cy - h / 2.0, 1.6, h), c.with_a(0.85));
            }
        }
        Style::Pulse => {
            let bass = bands[..6].iter().sum::<f32>() / 6.0;
            let all = bands.iter().sum::<f32>() / BANDS as f32;
            for k in (0..3).rev() {
                let grow = k as f32 * 10.0;
                let w = (r.w * (0.18 + 0.75 * bass)).min(r.w) + grow;
                let h = 4.0 + all * (r.h - 4.0) + grow * 0.5;
                let c = c1.lerp(c2, all).with_a(0.9 / (1.0 + k as f32 * 2.2));
                ui.fill_rr(Rect::new(r.cx() - w / 2.0, cy - h / 2.0, w, h), h / 2.0, c);
            }
        }
        Style::Off => {
            ui.fill_rr(Rect::new(r.x, cy - 0.5, r.w, 1.0), 0.5, col::TEXT.with_a(0.12));
        }
    }
}

/// Compact bars for the closed notch's right wing.
pub fn draw_mini(ui: &mut Ui, right: Rect, bands: &[f32; BANDS], c: Color) {
    let n = 5;
    let (bw, gap) = (3.0, 2.5);
    let total = n as f32 * bw + (n - 1) as f32 * gap;
    let x0 = right.r() - total - 2.0;
    let hmax = (right.h * 0.7).min(14.0);
    // Mostly the low and middle bands, where the beat is.
    for (i, v) in resample(&{
        let mut lowmid = [0.0f32; BANDS];
        for (k, x) in lowmid.iter_mut().enumerate() {
            *x = bands[k * 16 / BANDS];
        }
        lowmid
    }, n)
    .into_iter()
    .enumerate()
    {
        let h = 3.0 + v * (hmax - 3.0);
        ui.fill_rr(Rect::new(x0 + i as f32 * (bw + gap), right.cy() - h / 2.0, bw, h), 1.5, c);
    }
}

/// Self-test: band analysis and cover colours with known answers.
pub fn self_check() -> Vec<(String, bool)> {
    let rate = 48_000.0;
    let tone = |hz: f32, amp: f32| -> Vec<f32> { (0..N).map(|i| amp * (2.0 * std::f32::consts::PI * hz * i as f32 / rate).sin()).collect() };
    let peak = |b: [f32; BANDS]| b.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).map(|x| x.0).unwrap_or(0);
    let mut out = Vec::new();
    for hz in [100.0f32, 1000.0, 6000.0] {
        let b = analyze(&tone(hz, 0.5), rate);
        let p = peak(b);
        let (lo, hi) = band_hz(p);
        out.push((format!("a {hz} Hz tone peaks in band {p} ({lo:.0}-{hi:.0} Hz), level {:.2}", b[p]), lo <= hz * 1.1 && hz <= hi * 1.1 && b[p] > 0.6));
    }
    let quiet = analyze(&vec![0.0; N], rate);
    out.push(("silence stays flat".into(), quiet.iter().all(|v| *v < 0.05)));
    // A cover that is mostly red with a blue stripe.
    let (w, h) = (40u32, 40u32);
    let px: Vec<u8> = (0..w * h).flat_map(|i| if i % w < 28 { [30, 30, 210, 255] } else { [220, 80, 20, 255] }).collect();
    let pal = palette(&(w, h, px));
    let ok = pal.map_or(false, |(a, b)| a.r > 0.7 && a.b < 0.3 && b.b > 0.6 && b.r < 0.3);
    out.push((format!("cover colours: red main, blue second {:?}", pal.map(|(a, b)| ((a.r, a.g, a.b), (b.r, b.g, b.b)))), ok));
    // A dark cover still gives a colour you can see on black.
    let px: Vec<u8> = (0..w * h).flat_map(|_| [10, 60, 40, 255]).collect();
    let dark = palette(&(w, h, px));
    out.push(("a dark cover is lifted so it shows on black".into(), dark.map_or(false, |(a, _)| a.r.max(a.g).max(a.b) >= 0.79)));
    out
}
