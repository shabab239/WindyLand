//! Notes: a few quick notes that save by themselves (notes.txt in the data
//! folder). Click a note to type in it; the caret, selection, arrows,
//! Home/End, Ctrl+A/C/X/V/Z all work like a normal text box.

use crate::gfx::*;
use crate::modules::{Ctx, Module, Rel, Toast};
use crate::store::{self, esc, unesc};
use crate::textedit::{clip_set, Key, TextEdit};
use crate::time::unix_now;
use crate::ui::Ui;

pub const NOTE: Color = hex(0xF2C14E);
pub const ICON: &str = "\u{E70B}";
const MAX_NOTES: usize = 8;
const MAX_CHARS: usize = 20_000;

pub const A_EDITOR: u32 = 1;
pub const A_NEW: u32 = 2;
pub const A_COPY: u32 = 3;
pub const A_DELETE: u32 = 4;
pub const A_UNDO: u32 = 5;
pub const A_NOTE: u32 = 10; // + note index
/// `--render-docs` / self-test: made-up notes.
pub const A_DEMO: u32 = 990;

pub struct Notes {
    notes: Vec<String>,
    cur: usize,
    editing: bool,
    te: TextEdit,
    dirty: bool,
    dirty_at: f64,
    /// Last deleted note (index, text) for Undo.
    trash: Option<(usize, String)>,
    copied_at: f64,
}

impl Notes {
    pub fn load() -> Notes {
        let raw = store::read("notes.txt");
        let mut cur = 0;
        let mut notes = Vec::new();
        for line in raw.lines() {
            if let Some(n) = line.strip_prefix("current=") {
                cur = n.trim().parse().unwrap_or(0);
                continue;
            }
            notes.push(unesc(line));
        }
        if notes.is_empty() {
            notes.push(String::new());
        }
        notes.truncate(MAX_NOTES);
        let cur = cur.min(notes.len() - 1);
        Notes { notes, cur, editing: false, te: TextEdit::new(), dirty: false, dirty_at: 0.0, trash: None, copied_at: 0.0 }
    }

    fn save(&mut self) {
        let mut s = format!("current={}\n", self.cur);
        for n in &self.notes {
            s.push_str(&esc(n));
            s.push('\n');
        }
        store::write("notes.txt", &s);
        self.dirty = false;
    }

    fn touch(&mut self) {
        self.dirty = true;
        self.dirty_at = unix_now();
    }

    fn start_typing(&mut self, ctx: &mut Ctx) {
        self.editing = true;
        ctx.want_keyboard(true);
    }

    fn switch(&mut self, i: usize) {
        if self.dirty {
            self.save();
        }
        self.cur = i.min(self.notes.len() - 1);
        let text = self.notes[self.cur].clone();
        self.te.focus(A_EDITOR, &text);
        self.save();
    }

    fn new_note(&mut self) {
        if self.notes.len() >= MAX_NOTES {
            // Reuse an empty one, or the oldest goes first.
            if let Some(i) = self.notes.iter().position(|n| n.trim().is_empty()) {
                self.switch(i);
                return;
            }
            self.notes.remove(0);
        }
        self.notes.push(String::new());
        self.switch(self.notes.len() - 1);
    }

    /// The text of a note (for tests and docs).
    pub fn text(&self, i: usize) -> Option<&str> {
        self.notes.get(i).map(|s| s.as_str())
    }

    /// Index of the open note.
    pub fn current(&self) -> usize {
        self.cur
    }
}

/// A note's name on its tab: its first line, shortened.
pub fn note_title(text: &str, i: usize) -> String {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    if first.is_empty() {
        return format!("Note {}", i + 1);
    }
    let mut t: String = first.chars().take(14).collect();
    if first.chars().count() > 14 {
        t.push('\u{2026}');
    }
    t
}

impl Module for Notes {
    fn title(&self) -> &'static str {
        "Notes"
    }
    fn icon(&self) -> &'static str {
        ICON
    }
    fn accent(&self) -> Color {
        NOTE
    }
    fn size(&self) -> (f32, f32) {
        crate::modules::PANEL
    }

    fn tip(&self, id: u32) -> &'static str {
        match id {
            A_EDITOR => "Click to type; drag to select. Saves by itself",
            A_NEW => "New note",
            A_COPY => "Copy this note",
            A_DELETE => "Delete this note",
            A_UNDO => "Bring the note back",
            i if (A_NOTE..A_NOTE + MAX_NOTES as u32).contains(&i) => "Open this note",
            _ => "",
        }
    }

    fn tick(&mut self, _ctx: &mut Ctx) {
        if self.dirty && unix_now() - self.dirty_at > 1.0 {
            self.save();
        }
    }

    fn draw(&mut self, ui: &mut Ui, mut r: Rect) {
        // Tabs for the notes, then New / Copy / Delete.
        let mut head = r.cut_top(24.0, 8.0);
        let del = head.cut_right(24.0, 4.0);
        ui.icon_btn(del, glyph::DELETE, A_DELETE, 10.5, col::DIM, Some(col::BTN), "Delete this note");
        let copy = head.cut_right(24.0, 8.0);
        let copied = unix_now() - self.copied_at < 1.5;
        ui.icon_btn(copy, if copied { glyph::CHECK } else { glyph::COPY }, A_COPY, 10.5, if copied { col::GREEN } else { col::DIM }, Some(col::BTN), "Copy this note");
        let add = head.cut_right(24.0, 8.0);
        ui.icon_btn(add, glyph::ADD, A_NEW, 10.5, NOTE, Some(col::BTN), "New note");
        let n = self.notes.len();
        let titles: Vec<String> = self.notes.iter().enumerate().map(|(i, t)| note_title(t, i)).collect();
        let widths: Vec<f32> = titles.iter().map(|t| ui.measure(t, 11.5, Weight::Semi) + 20.0).collect();
        let total: f32 = widths.iter().sum::<f32>() + 5.0 * (n as f32 - 1.0);
        let scale = if total > head.w { head.w / total } else { 1.0 };
        for i in 0..n {
            let w = (widths[i] * scale).max(28.0);
            let cell = head.cut_left(w, 5.0 * scale);
            ui.chip(cell, &titles[i], A_NOTE + i as u32, i == self.cur, NOTE);
        }

        // The note itself.
        let field = r;
        let hov = ui.hovered(field);
        ui.fill_rr(field, 10.0, col::TEXT.with_a(if self.editing || hov { 0.07 } else { 0.05 }));
        if self.editing {
            ui.stroke_rr(field, 10.0, NOTE.with_a(0.55), 1.0);
        }
        let area = field.inset_xy(12.0, 8.0);
        let area = Rect::new(area.x, area.y, area.w - 6.0, area.h);
        let text = self.notes[self.cur].clone();
        if text.is_empty() {
            let msg = if self.editing { "Type away. It saves by itself." } else { "Click here to write a note. It saves by itself." };
            ui.text(msg, Rect::new(area.x, area.y, area.w, 18.0), 12.5, col::FAINT, Weight::Regular, Align::Left);
        }
        self.te.draw(ui, &text, field, area, 12.5, col::TEXT, NOTE, A_EDITOR, self.editing, true);
    }

    fn action(&mut self, id: u32, rel: Rel, ctx: &mut Ctx) {
        match id {
            A_EDITOR => {
                let text = self.notes[self.cur].clone();
                self.te.click(A_EDITOR, &text, rel);
                self.start_typing(ctx);
            }
            A_NEW => {
                self.new_note();
                self.start_typing(ctx);
            }
            A_COPY => {
                clip_set(&self.notes[self.cur]);
                self.copied_at = unix_now();
            }
            A_DELETE => {
                let gone = self.notes.remove(self.cur);
                if self.notes.is_empty() {
                    self.notes.push(String::new());
                }
                let at = self.cur;
                self.cur = self.cur.min(self.notes.len() - 1);
                let text = self.notes[self.cur].clone();
                self.te.focus(A_EDITOR, &text);
                self.save();
                if !gone.trim().is_empty() {
                    self.trash = Some((at, gone));
                    ctx.toast(Toast::new("notes", ICON, NOTE, "Note deleted", "").action("Undo", A_UNDO).secs(5.0));
                }
            }
            A_UNDO => {
                if let Some((at, text)) = self.trash.take() {
                    if self.notes.len() == 1 && self.notes[0].is_empty() {
                        self.notes.clear();
                    }
                    let at = at.min(self.notes.len());
                    self.notes.insert(at, text);
                    self.notes.truncate(MAX_NOTES);
                    self.switch(at.min(self.notes.len() - 1));
                    ctx.open_my_tab();
                }
            }
            i if (A_NOTE..A_NOTE + MAX_NOTES as u32).contains(&i) => {
                self.switch((i - A_NOTE) as usize);
                if self.editing {
                    ctx.want_keyboard(true);
                }
            }
            A_DEMO => {
                self.notes = vec![
                    "Groceries\nRice 5 kg, lentils, eggs\nMilk and bread for the morning".into(),
                    "Call the bank about the card".into(),
                    "Ideas\n- Weekend trip to Sylhet\n- Learn the new shortcuts".into(),
                ];
                self.cur = 0;
                self.te.focus(A_EDITOR, &self.notes[0].clone());
                self.save();
            }
            _ => {}
        }
    }

    fn key(&mut self, vk: u16, ctrl: bool, ctx: &mut Ctx) -> bool {
        if !self.editing {
            return false;
        }
        if vk == 0x1B {
            self.editing = false;
            ctx.want_keyboard(false);
            if self.dirty {
                self.save();
            }
            return true;
        }
        let mut text = std::mem::take(&mut self.notes[self.cur]);
        let k = self.te.key(&mut text, vk, ctrl, MAX_CHARS, true);
        self.notes[self.cur] = text;
        if k == Key::Changed {
            self.touch();
        }
        k != Key::Ignored
    }

    fn chr(&mut self, c: char, _ctx: &mut Ctx) -> bool {
        if !self.editing {
            return false;
        }
        let mut text = std::mem::take(&mut self.notes[self.cur]);
        let changed = self.te.chr(&mut text, c, MAX_CHARS);
        self.notes[self.cur] = text;
        if changed {
            self.touch();
        }
        true
    }

    fn drag(&mut self, id: u32, from: Rel, to: Rel) -> bool {
        if id != A_EDITOR {
            return false;
        }
        let text = self.notes[self.cur].clone();
        self.te.drag(A_EDITOR, &text, from, to);
        true
    }

    fn scroll(&mut self, delta: f32) -> bool {
        self.te.wheel(A_EDITOR, delta)
    }

    fn blur(&mut self) {
        self.editing = false;
        if self.dirty {
            self.save();
        }
    }

    fn animating(&self) -> bool {
        self.editing
    }

    fn debug_state(&self) -> String {
        format!(
            "{} note{}, open #{} ({} chars){}, caret {} sel {}",
            self.notes.len(),
            if self.notes.len() == 1 { "" } else { "s" },
            self.cur + 1,
            self.notes[self.cur].chars().count(),
            if self.editing { ", typing" } else { "" },
            self.te.caret,
            self.te.anchor
        )
    }
}

impl Notes {
    /// Self-test access to the caret (byte offsets).
    pub fn caret(&self) -> (usize, usize) {
        (self.te.caret, self.te.anchor)
    }
    pub fn te(&mut self) -> &mut TextEdit {
        &mut self.te
    }
}
