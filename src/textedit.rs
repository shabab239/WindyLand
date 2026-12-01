//! A text box with a real caret, shared by every text field in the notch.
//!
//! Click to put the caret anywhere, drag or Shift+click to select,
//! double-click selects a word (triple-click everything), arrows / Home /
//! End move (Ctrl = by word, Shift = select), Delete, Ctrl+A / C / X / V,
//! Ctrl+Z / Ctrl+Y. One-line fields scroll sideways to keep the caret in
//! view; multi-line fields wrap and scroll up and down.
//!
//! Layout and hit-testing use DirectWrite, so the caret only ever lands
//! between whole clusters: a Bangla conjunct or a vowel sign is never split
//! by the arrow keys or a click.
//!
//! The text itself stays in the module as a plain `String`; `TextEdit` only
//! keeps the caret, the selection, the scroll position and undo history of
//! the field that has focus.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use windows::Win32::Foundation::BOOL;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};

use crate::gfx::*;
use crate::modules::Rel;
use crate::ui::Ui;

/// Self-test: 0 = read the real Shift key, 1 = up, 2 = down.
pub static SHIFT_OVERRIDE: AtomicU8 = AtomicU8::new(0);
/// Clipboard used instead of the real one by isolated runs (self-test), so
/// tests never overwrite what the user copied.
pub static FAKE_CLIPBOARD: Mutex<Option<String>> = Mutex::new(None);

fn isolated() -> bool {
    crate::modules::agents::ISOLATED.load(Ordering::Relaxed)
}

pub fn shift_down() -> bool {
    match SHIFT_OVERRIDE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => (unsafe { GetKeyState(VK_SHIFT.0 as i32) }) < 0,
    }
}

/// Text on the clipboard (the fake one in isolated runs).
pub fn clip_get() -> Option<String> {
    if isolated() {
        return FAKE_CLIPBOARD.lock().unwrap().clone();
    }
    crate::modules::todo::clipboard_text()
}

/// Put text on the clipboard (the fake one in isolated runs).
pub fn clip_set(s: &str) {
    if isolated() {
        *FAKE_CLIPBOARD.lock().unwrap() = Some(s.to_string());
        return;
    }
    let _ = crate::modules::clipboard::set_clipboard(Default::default(), &crate::modules::clipboard::Content::Text(s.to_string()));
}

// ------------------------------------------------------------- layout

thread_local! {
    static DW: RefCell<Option<IDWriteFactory>> = const { RefCell::new(None) };
    static FORMATS: RefCell<HashMap<(u32, bool), IDWriteTextFormat>> = RefCell::new(HashMap::new());
}

fn format(size: f32, wrap: bool) -> Option<IDWriteTextFormat> {
    let key = ((size * 4.0) as u32, wrap);
    if let Some(f) = FORMATS.with(|m| m.borrow().get(&key).cloned()) {
        return Some(f);
    }
    let dw = DW.with(|d| {
        let mut d = d.borrow_mut();
        if d.is_none() {
            *d = unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }.ok();
        }
        d.clone()
    })?;
    unsafe {
        let f = dw
            .CreateTextFormat(
                windows::core::w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                windows::core::w!("en-us"),
            )
            .ok()?;
        let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
        FORMATS.with(|m| m.borrow_mut().insert(key, f.clone()));
        Some(f)
    }
}

fn dw() -> Option<IDWriteFactory> {
    format(12.0, false)?;
    DW.with(|d| d.borrow().clone())
}

/// One laid-out text.
struct Lay {
    text: String,
    width: f32,
    size: f32,
    layout: IDWriteTextLayout,
    /// UTF-16 index -> byte offset (len + 1 entries; inner surrogate halves
    /// map to the next char boundary).
    u16_to_byte: Vec<usize>,
    /// Byte offsets where the caret may stand (cluster starts + the end).
    stops: Vec<usize>,
    /// (first byte, byte after the line's text without its line break, top, height)
    lines: Vec<(usize, usize, f32, f32)>,
    w: f32,
    h: f32,
}

impl Lay {
    fn new(text: &str, width: f32, size: f32, wrap: bool) -> Option<Lay> {
        let f = format(size, wrap)?;
        let w16: Vec<u16> = text.encode_utf16().collect();
        let layout = unsafe { dw()?.CreateTextLayout(&w16, &f, if wrap { width.max(10.0) } else { 100_000.0 }, 100_000.0).ok()? };
        // u16 -> byte map
        let mut u16_to_byte = Vec::with_capacity(w16.len() + 1);
        for (b, c) in text.char_indices() {
            u16_to_byte.push(b);
            if c.len_utf16() == 2 {
                u16_to_byte.push(b + c.len_utf8());
            }
        }
        u16_to_byte.push(text.len());
        // Cluster starts.
        let mut stops = vec![0];
        unsafe {
            let mut n = 0u32;
            let _ = layout.GetClusterMetrics(None, &mut n);
            let mut cm = vec![DWRITE_CLUSTER_METRICS::default(); n as usize];
            if n > 0 && layout.GetClusterMetrics(Some(&mut cm), &mut n).is_ok() {
                let mut p = 0usize;
                for c in &cm {
                    p += c.length as usize;
                    stops.push(u16_to_byte[p.min(w16.len())]);
                }
            }
        }
        if *stops.last().unwrap() != text.len() {
            stops.push(text.len());
        }
        stops.dedup();
        // Lines.
        let mut lines = Vec::new();
        unsafe {
            let mut n = 0u32;
            let _ = layout.GetLineMetrics(None, &mut n);
            let mut lm = vec![DWRITE_LINE_METRICS::default(); n.max(1) as usize];
            if layout.GetLineMetrics(Some(&mut lm), &mut n).is_ok() {
                let (mut p, mut y) = (0usize, 0.0f32);
                for l in lm.iter().take(n as usize) {
                    let start = p;
                    let end_text = (p + (l.length - l.newlineLength) as usize).min(w16.len());
                    p = (p + l.length as usize).min(w16.len());
                    lines.push((u16_to_byte[start], u16_to_byte[end_text], y, l.height));
                    y += l.height;
                }
            }
        }
        if lines.is_empty() {
            lines.push((0, text.len(), 0.0, size * 1.33));
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = layout.GetMetrics(&mut m);
        }
        Some(Lay { text: text.to_string(), width, size, layout, u16_to_byte, stops, lines, w: m.widthIncludingTrailingWhitespace, h: m.height.max(size * 1.33) })
    }

    fn to_u16(&self, b: usize) -> u32 {
        self.text[..b.min(self.text.len())].encode_utf16().count() as u32
    }

    /// Caret position (x, top, height) of byte offset `b`.
    fn caret(&self, b: usize) -> (f32, f32, f32) {
        let (mut x, mut y) = (0.0f32, 0.0f32);
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        unsafe {
            let _ = self.layout.HitTestTextPosition(self.to_u16(b), BOOL(0), &mut x, &mut y, &mut m);
        }
        // After a final line break the caret belongs on the new empty line.
        if b == self.text.len() && self.text.ends_with('\n') {
            let last = self.lines.last().unwrap();
            return (0.0, last.2, last.3);
        }
        (x, m.top, m.height.max(self.size))
    }

    /// Byte offset nearest to layout point (x, y).
    fn hit(&self, x: f32, y: f32) -> usize {
        let (mut trailing, mut inside) = (BOOL(0), BOOL(0));
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        let ok = unsafe { self.layout.HitTestPoint(x, y, &mut trailing, &mut inside, &mut m).is_ok() };
        if !ok {
            return self.text.len();
        }
        let mut p = m.textPosition as usize;
        if trailing.as_bool() {
            p += m.length as usize;
        }
        let b = self.u16_to_byte[p.min(self.u16_to_byte.len() - 1)];
        // Clicking past the end of a line that ends in a line break must not
        // jump onto the next line.
        let line = self.line_of_y(y);
        let (ls, le, _, _) = self.lines[line];
        self.snap(b.clamp(ls, le.max(ls)))
    }

    fn line_of_y(&self, y: f32) -> usize {
        self.lines.iter().position(|l| y < l.2 + l.3).unwrap_or(self.lines.len() - 1)
    }

    fn line_of(&self, b: usize) -> usize {
        let (_, top, h) = self.caret(b);
        self.line_of_y(top + h / 2.0)
    }

    /// The caret stop at or before `b`.
    fn snap(&self, b: usize) -> usize {
        match self.stops.binary_search(&b) {
            Ok(_) => b,
            Err(i) => self.stops[i.saturating_sub(1)],
        }
    }

    fn next(&self, b: usize) -> usize {
        self.stops.iter().copied().find(|&s| s > b).unwrap_or(self.text.len())
    }

    fn prev(&self, b: usize) -> usize {
        self.stops.iter().rev().copied().find(|&s| s < b).unwrap_or(0)
    }

    /// Selection rectangles (layout coordinates) for bytes a..b.
    fn ranges(&self, a: usize, b: usize) -> Vec<(f32, f32, f32, f32)> {
        let (p, q) = (self.to_u16(a), self.to_u16(b));
        let mut out = Vec::new();
        unsafe {
            let mut n = 0u32;
            let _ = self.layout.HitTestTextRange(p, q - p, 0.0, 0.0, None, &mut n);
            if n == 0 {
                return out;
            }
            let mut m = vec![DWRITE_HIT_TEST_METRICS::default(); n as usize];
            if self.layout.HitTestTextRange(p, q - p, 0.0, 0.0, Some(&mut m), &mut n).is_ok() {
                for r in m.iter().take(n as usize) {
                    out.push((r.left, r.top, r.width.max(3.0), r.height));
                }
            }
        }
        out
    }
}

// --------------------------------------------------------------- editor

/// What a key press did.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    /// Not a key for the text box (Enter in a one-line field, Esc, Tab...).
    Ignored,
    /// Caret or selection moved, or text was copied.
    Moved,
    /// The text changed.
    Changed,
}

#[derive(Clone, Copy)]
struct Geo {
    hit: Rect,
    area: Rect,
    size: f32,
    multi: bool,
}

pub struct TextEdit {
    /// Byte offsets into the text: caret and the other end of the selection.
    pub caret: usize,
    pub anchor: usize,
    /// The field (hit id) the caret belongs to.
    field: u32,
    /// The text as it was after our last change: anything else means the
    /// module changed it, and the caret goes to the end.
    known: String,
    goal_x: Option<f32>,
    scroll: HashMap<u32, (f32, f32)>,
    geo: HashMap<u32, Geo>,
    lays: HashMap<u32, Lay>,
    clicks: (Option<Instant>, usize, u8),
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    typing: bool,
    active: Instant,
    /// The last frame time a caret was drawn (for the blink).
    pub drawn: f64,
}

impl Default for TextEdit {
    fn default() -> Self {
        TextEdit {
            caret: 0,
            anchor: 0,
            field: u32::MAX,
            known: String::new(),
            goal_x: None,
            scroll: HashMap::new(),
            geo: HashMap::new(),
            lays: HashMap::new(),
            clicks: (None, 0, 0),
            undo: Vec::new(),
            redo: Vec::new(),
            typing: false,
            active: Instant::now(),
            drawn: 0.0,
        }
    }
}

fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_ascii_punctuation() || matches!(c, '\u{0964}' | '\u{0965}' | '\u{2018}'..='\u{201F}') {
        1
    } else {
        2
    }
}

impl TextEdit {
    pub fn new() -> TextEdit {
        TextEdit::default()
    }

    /// Give `field` the focus with the caret at the end of `text`.
    pub fn focus(&mut self, field: u32, text: &str) {
        self.field = field;
        self.caret = text.len();
        self.anchor = self.caret;
        self.known = text.to_string();
        self.goal_x = None;
        self.undo.clear();
        self.redo.clear();
        self.typing = false;
        self.active = Instant::now();
        self.scroll.remove(&field);
    }

    pub fn field(&self) -> u32 {
        self.field
    }

    /// Selected byte range (empty when nothing is selected).
    pub fn selection(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn select_all(&mut self, text: &str) {
        self.sync(text);
        self.anchor = 0;
        self.caret = text.len();
    }

    /// Put the caret at byte `b` (snapped to a valid spot), no selection.
    pub fn set_caret(&mut self, text: &str, b: usize) {
        self.sync(text);
        let b = self.lay(text).map_or(b.min(text.len()), |l| l.snap(b.min(text.len())));
        self.caret = b;
        self.anchor = b;
    }

    /// The module changed the text by itself: caret to the end.
    fn sync(&mut self, text: &str) {
        if self.known != text {
            self.known = text.to_string();
            self.caret = text.len();
            self.anchor = self.caret;
            self.goal_x = None;
        }
        // Defensive: never stand inside a UTF-8 sequence.
        while self.caret > 0 && !text.is_char_boundary(self.caret.min(text.len())) {
            self.caret -= 1;
        }
        while self.anchor > 0 && !text.is_char_boundary(self.anchor.min(text.len())) {
            self.anchor -= 1;
        }
        self.caret = self.caret.min(text.len());
        self.anchor = self.anchor.min(text.len());
    }

    fn lay(&mut self, text: &str) -> Option<&Lay> {
        let id = self.field;
        let g = self.geo.get(&id).copied().unwrap_or(Geo { hit: Rect::new(0.0, 0.0, 300.0, 30.0), area: Rect::new(0.0, 0.0, 300.0, 30.0), size: 12.0, multi: false });
        let width = g.area.w;
        let stale = self.lays.get(&id).map_or(true, |l| l.text != text || (g.multi && (l.width - width).abs() > 0.5) || (l.size - g.size).abs() > 0.01);
        if stale {
            let l = Lay::new(text, width, g.size, g.multi)?;
            self.lays.insert(id, l);
        }
        self.lays.get(&id)
    }

    fn snapshot(&mut self, text: &str, typing: bool) {
        if typing && self.typing {
            return;
        }
        self.undo.push((text.to_string(), self.caret));
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.typing = typing;
    }

    fn changed(&mut self, text: &str) {
        self.known = text.to_string();
        self.goal_x = None;
        self.active = Instant::now();
    }

    /// Replace the selection with `s` (at most `max` characters in total).
    fn insert(&mut self, text: &mut String, s: &str, max: usize) -> bool {
        let (a, b) = self.selection();
        let room = max.saturating_sub(text.chars().count() - text[a..b].chars().count());
        let s: String = s.chars().take(room).collect();
        if s.is_empty() && a == b {
            return false;
        }
        text.replace_range(a..b, &s);
        self.caret = a + s.len();
        self.anchor = self.caret;
        self.changed(text);
        true
    }

    fn delete_range(&mut self, text: &mut String, a: usize, b: usize) -> bool {
        if a >= b {
            return false;
        }
        text.replace_range(a..b, "");
        self.caret = a;
        self.anchor = a;
        self.changed(text);
        true
    }

    fn word_left(text: &str, b: usize) -> usize {
        let cs: Vec<(usize, char)> = text[..b].char_indices().collect();
        let mut i = cs.len();
        while i > 0 && class(cs[i - 1].1) == 0 {
            i -= 1;
        }
        if i == 0 {
            return 0;
        }
        let k = class(cs[i - 1].1);
        while i > 0 && class(cs[i - 1].1) == k {
            i -= 1;
        }
        cs.get(i).map_or(b, |c| c.0)
    }

    fn word_right(text: &str, b: usize) -> usize {
        let mut it = text[b..].char_indices().peekable();
        let mut end = b;
        if let Some(&(_, c)) = it.peek() {
            let k = class(c);
            if k != 0 {
                while let Some(&(i, c)) = it.peek() {
                    if class(c) != k {
                        end = b + i;
                        break;
                    }
                    it.next();
                    end = text.len();
                }
            }
        }
        // Then the spaces after it.
        let rest = &text[end..];
        let skip = rest.char_indices().find(|(_, c)| class(*c) != 0).map_or(rest.len(), |(i, _)| i);
        end + skip
    }

    fn word_at(text: &str, b: usize) -> (usize, usize) {
        let c = text[b..].chars().next().or_else(|| text[..b].chars().next_back());
        let Some(c) = c else { return (b, b) };
        let k = class(c);
        let start = text[..b].char_indices().rev().find(|(_, x)| class(*x) != k).map_or(0, |(i, x)| i + x.len_utf8());
        let end = text[b..].char_indices().find(|(_, x)| class(*x) != k).map_or(text.len(), |(i, _)| b + i);
        (start, end)
    }

    /// Mouse click on field `id` at `rel` (0..1 inside its hit rect).
    pub fn click(&mut self, id: u32, text: &str, rel: Rel) {
        if self.field != id {
            self.focus(id, text);
        }
        self.sync(text);
        let b = self.point(text, rel);
        let now = Instant::now();
        let count = match self.clicks {
            (Some(t), at, n) if now.duration_since(t).as_secs_f32() < 0.45 && (at as isize - b as isize).abs() <= 4 => n % 3 + 1,
            _ => 1,
        };
        self.clicks = (Some(now), b, count);
        self.typing = false;
        self.goal_x = None;
        self.active = now;
        match count {
            2 => {
                let (a, e) = Self::word_at(text, b);
                self.anchor = a;
                self.caret = e;
            }
            3 => {
                let (a, e) = self.line_span(text, b);
                self.anchor = a;
                self.caret = e;
            }
            _ if shift_down() => self.caret = b,
            _ => {
                self.caret = b;
                self.anchor = b;
            }
        }
    }

    /// Mouse dragged from `from` to `to` while pressed on field `id`.
    pub fn drag(&mut self, id: u32, text: &str, from: Rel, to: Rel) {
        if self.field != id {
            self.focus(id, text);
        }
        self.sync(text);
        let a = self.point(text, from);
        let b = self.point(text, to);
        // A double-click drag keeps the word it started on.
        self.anchor = a;
        self.caret = b;
        self.active = Instant::now();
        self.typing = false;
    }

    /// Byte offset under a click at `rel` of the field's hit rect.
    fn point(&mut self, text: &str, rel: Rel) -> usize {
        let id = self.field;
        let Some(g) = self.geo.get(&id).copied() else { return text.len() };
        let (sx, sy) = self.scroll.get(&id).copied().unwrap_or((0.0, 0.0));
        let px = g.hit.x + rel.0 * g.hit.w;
        let py = g.hit.y + rel.1 * g.hit.h;
        let Some(l) = self.lay(text) else { return text.len() };
        let yoff = if g.multi { 0.0 } else { (g.area.h - l.lines[0].3) / 2.0 };
        l.hit(px - g.area.x + sx, py - g.area.y - yoff + sy)
    }

    fn line_span(&mut self, text: &str, b: usize) -> (usize, usize) {
        match self.lay(text) {
            Some(l) => {
                let i = l.line_of(b);
                (l.lines[i].0, l.lines[i].1)
            }
            None => (0, text.len()),
        }
    }

    /// Typed character. Returns true if the text changed.
    pub fn chr(&mut self, text: &mut String, c: char, max: usize) -> bool {
        if c.is_control() {
            return false;
        }
        self.sync(text);
        self.snapshot(text, true);
        let mut buf = [0u8; 4];
        self.insert(text, c.encode_utf8(&mut buf), max)
    }

    /// Key press. `multi` fields take Enter as a new line and Up/Down.
    pub fn key(&mut self, text: &mut String, vk: u16, ctrl: bool, max: usize, multi: bool) -> Key {
        self.sync(text);
        let shift = shift_down();
        self.active = Instant::now();
        let (a, b) = self.selection();
        let has_sel = a != b;
        let cur = self.caret;
        // Moves: compute the new caret, then apply Shift.
        let moved = match vk {
            0x25 => Some(if has_sel && !shift { a } else if ctrl { Self::word_left(text, self.caret) } else { self.lay(text).map_or(cur, |l| l.prev(cur)) }),
            0x27 => Some(if has_sel && !shift { b } else if ctrl { Self::word_right(text, self.caret) } else { self.lay(text).map_or(cur, |l| l.next(cur)) }),
            0x24 => Some(if ctrl || !multi { 0 } else { self.line_span(text, self.caret).0 }),
            0x23 => Some(if ctrl || !multi { text.len() } else { self.line_span(text, self.caret).1 }),
            0x26 | 0x28 if multi => Some(self.vertical(text, if vk == 0x26 { -1 } else { 1 })),
            _ => None,
        };
        if let Some(to) = moved {
            if !matches!(vk, 0x26 | 0x28) {
                self.goal_x = None;
            }
            self.caret = to;
            if !shift {
                self.anchor = to;
            }
            self.typing = false;
            return Key::Moved;
        }
        let one_line = |s: &str| -> String { s.replace("\r\n", " ").replace(['\r', '\n', '\t'], " ") };
        match vk {
            0x08 => {
                // Backspace: one code point (so a vowel sign can be fixed
                // without retyping its consonant); Ctrl = a word.
                self.snapshot(text, false);
                let from = if has_sel {
                    a
                } else if ctrl {
                    Self::word_left(text, self.caret)
                } else {
                    text[..self.caret].char_indices().next_back().map_or(0, |(i, _)| i)
                };
                let to = if has_sel { b } else { self.caret };
                if self.delete_range(text, from, to) {
                    Key::Changed
                } else {
                    Key::Moved
                }
            }
            0x2E => {
                self.snapshot(text, false);
                let to = if has_sel {
                    b
                } else if ctrl {
                    Self::word_right(text, self.caret)
                } else {
                    self.lay(text).map_or(text.len(), |l| l.next(cur))
                };
                let from = if has_sel { a } else { self.caret };
                if self.delete_range(text, from, to) {
                    Key::Changed
                } else {
                    Key::Moved
                }
            }
            0x0D if multi && !ctrl => {
                self.snapshot(text, false);
                if self.insert(text, "\n", max) {
                    Key::Changed
                } else {
                    Key::Moved
                }
            }
            0x41 if ctrl => {
                self.anchor = 0;
                self.caret = text.len();
                Key::Moved
            }
            0x43 if ctrl => {
                if has_sel {
                    clip_set(&text[a..b]);
                }
                Key::Moved
            }
            0x58 if ctrl => {
                if has_sel {
                    clip_set(&text[a..b]);
                    self.snapshot(text, false);
                    self.delete_range(text, a, b);
                    return Key::Changed;
                }
                Key::Moved
            }
            0x56 if ctrl => {
                let Some(s) = clip_get() else { return Key::Moved };
                let s = if multi { s.replace("\r\n", "\n").replace('\r', "\n") } else { one_line(&s) };
                self.snapshot(text, false);
                if self.insert(text, &s, max) {
                    Key::Changed
                } else {
                    Key::Moved
                }
            }
            0x5A if ctrl && !shift => self.undo_redo(text, true),
            0x59 if ctrl => self.undo_redo(text, false),
            0x5A if ctrl && shift => self.undo_redo(text, false),
            _ => Key::Ignored,
        }
    }

    fn undo_redo(&mut self, text: &mut String, undo: bool) -> Key {
        let (from, to) = if undo { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some((t, c)) = from.pop() else { return Key::Moved };
        to.push((text.clone(), self.caret));
        *text = t;
        self.caret = c.min(text.len());
        self.anchor = self.caret;
        self.typing = false;
        self.changed(text);
        Key::Changed
    }

    /// Up (-1) / Down (+1) a line, keeping the column.
    fn vertical(&mut self, text: &str, dir: i32) -> usize {
        let caret = self.caret;
        let goal = self.goal_x;
        let Some(l) = self.lay(text) else { return caret };
        let (x, top, h) = l.caret(caret);
        let goal = goal.unwrap_or(x);
        let line = l.line_of_y(top + h / 2.0) as i32 + dir;
        let to = if line < 0 {
            0
        } else if line as usize >= l.lines.len() {
            text.len()
        } else {
            let (_, y, lh) = (0, l.lines[line as usize].2, l.lines[line as usize].3);
            l.hit(goal, y + lh / 2.0)
        };
        self.goal_x = Some(goal);
        to
    }

    /// Mouse wheel over a multi-line field. True if it scrolled.
    pub fn wheel(&mut self, id: u32, delta: f32) -> bool {
        let Some(g) = self.geo.get(&id).copied() else { return false };
        let Some(l) = self.lays.get(&id) else { return false };
        let max = (l.h - g.area.h).max(0.0);
        if !g.multi || max < 1.0 {
            return false;
        }
        let s = self.scroll.entry(id).or_insert((0.0, 0.0));
        s.1 = (s.1 - delta * g.size * 1.4 * 3.0).clamp(0.0, max);
        // Let the caret leave the view while scrolling with the wheel.
        self.goal_x = None;
        self.active = Instant::now() - std::time::Duration::from_secs(5);
        true
    }

    /// Tell the editor where field `id` sits (draw does this every frame;
    /// tests call it directly).
    pub fn place(&mut self, id: u32, hit: Rect, area: Rect, size: f32, multi: bool) {
        self.geo.insert(id, Geo { hit, area, size, multi });
    }

    /// Draw field `id`: `hit` is the clickable box, `area` where the text
    /// goes. With `focused`, the caret and selection show and the view
    /// scrolls to keep the caret visible.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, ui: &mut Ui, text: &str, hit: Rect, area: Rect, size: f32, color: Color, accent: Color, id: u32, focused: bool, multi: bool) {
        ui.hit(hit, id);
        self.place(id, hit, area, size, multi);
        let focused = focused && self.field == id;
        if focused {
            self.sync(text);
        }
        let prev = self.field;
        self.field = id;
        let caret = self.caret;
        let (sa, sb) = self.selection();
        let recent = self.active.elapsed().as_secs_f32() < 0.6;
        let Some(l) = self.lay(text) else {
            self.field = prev;
            return;
        };
        let line_h = l.lines[0].3;
        let yoff = if multi { 0.0 } else { (area.h - line_h) / 2.0 };
        let (cx, ctop, ch) = l.caret(if focused { caret } else { 0 });
        let ranges = if focused && sa != sb { l.ranges(sa, sb) } else { Vec::new() };
        let (lw, lh) = (l.w, l.h);
        let layout = l.layout.clone();
        self.field = prev;
        let s = self.scroll.entry(id).or_insert((0.0, 0.0));
        if focused && recent {
            // Keep the caret in view (only right after typing or moving, so
            // the wheel can still scroll a long note).
            if !multi {
                if cx - s.0 > area.w - 2.0 {
                    s.0 = cx - area.w + 2.0;
                }
                if cx < s.0 {
                    s.0 = (cx - area.w * 0.3).max(0.0);
                }
            } else {
                if ctop + ch - s.1 > area.h {
                    s.1 = ctop + ch - area.h;
                }
                if ctop < s.1 {
                    s.1 = ctop;
                }
            }
        }
        s.0 = s.0.clamp(0.0, (lw - area.w + 4.0).max(0.0));
        s.1 = s.1.clamp(0.0, (lh - area.h).max(0.0));
        if !focused && !multi {
            s.0 = 0.0;
        }
        let (sx, sy) = *s;
        let ox = area.x - sx;
        let oy = area.y + yoff - sy;
        ui.push_clip(area.inset_xy(-2.0, 0.0));
        for (x, y, w, h) in ranges {
            ui.fill_rect(Rect::new(ox + x, oy + y, w, h), accent.with_a(0.32));
        }
        ui.draw_layout(&layout, ox, oy, color);
        if focused && (recent || (ui.t * 1.8) as i64 % 2 == 0) {
            let x = (ox + cx).round() + 0.5;
            ui.line(x, oy + ctop + 1.0, x, oy + ctop + ch - 1.0, accent, 1.5);
        }
        ui.pop_clip();
        if multi && lh > area.h + 1.0 {
            // Thin scroll bar.
            let frac = area.h / lh;
            let bar_h = (area.h * frac).max(14.0);
            let y = area.y + (area.h - bar_h) * (sy / (lh - area.h)).clamp(0.0, 1.0);
            ui.fill_rr(Rect::new(area.r() + 3.0, y, 3.0, bar_h), 1.5, col::TEXT.with_a(0.25));
        }
        self.drawn = ui.t;
    }

    /// Self-test helper: layout x of the caret stop at byte `b` and the
    /// field's text area, so a test can click exactly between two letters.
    pub fn debug_x(&mut self, id: u32, text: &str, b: usize) -> Option<(f32, Rect, Rect)> {
        let prev = self.field;
        self.field = id;
        let g = self.geo.get(&id).copied();
        let x = self.lay(text).map(|l| l.caret(b).0);
        self.field = prev;
        Some((x?, g?.hit, g?.area))
    }

    /// Self-test helper: the caret stops (cluster starts) of `text`.
    pub fn debug_stops(&mut self, id: u32, text: &str) -> Vec<usize> {
        let prev = self.field;
        self.field = id;
        let v = self.lay(text).map(|l| l.stops.clone()).unwrap_or_default();
        self.field = prev;
        v
    }

    /// Self-test helper: number of laid-out lines.
    pub fn debug_lines(&mut self, id: u32, text: &str) -> usize {
        let prev = self.field;
        self.field = id;
        let v = self.lay(text).map_or(0, |l| l.lines.len());
        self.field = prev;
        v
    }

    /// Self-test helper: vertical scroll of a field.
    pub fn debug_scroll(&self, id: u32) -> (f32, f32) {
        self.scroll.get(&id).copied().unwrap_or((0.0, 0.0))
    }
}
