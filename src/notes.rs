//! Notes: a list and a plain text editor. notes.json holds [{ id, text, modified }], newest
//! first, and is only in memory while the window is open.
use crate::{app::{App, Spec, output}, gfx::*, ipc::Answer, ui::*};
use cosmic_text::{Action, Attrs, Buffer, Change, Cursor, Edit, Editor, Family, FontSystem, Metrics, Motion, Scroll, Selection, Shaping, Wrap};
use serde_json::{Value, json};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::{keyboard::Keysym as K, pointer::CursorIcon}};
use std::{fs, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

#[derive(Default)]
pub struct State {
    open: Option<Box<Open>>,
    saving: Option<RegistrationToken>,
}
struct Open {
    win: u32,
    notes: Vec<Note>,
    chosen: i64,
    side: f32, // scrolled by
    ed: Editor<'static>,
    undo: Vec<Edited>,
    redo: Vec<Edited>,
    scale: f32,
    /// Last press, and how many in a row
    press: (Instant, (f32, f32), u8),
    /// What a drag started on: the word or line, or a point
    anchor: (Cursor, Cursor),
}
struct Note {
    id: i64,
    text: String,
    modified: i64,
}
struct Edited {
    change: Change,
    before: Cursor,
    after: Cursor,
    /// Typed letters join into one step
    typed: Option<Instant>,
}
const SIDE: f32 = 220.;
const TOP: f32 = 50.;
const ROW: f32 = 52.;
const SIZE: f32 = 15.;
const LINE: f32 = 19.;

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as i64
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["toggle"] if a.s.notes.open.is_some() => {
            let id = a.s.notes.open.as_ref().unwrap().win;
            closing(a);
            a.close(id);
        }
        ["toggle"] | ["open"] => open(a),
        _ => return None,
    }
    Some(String::new())
}
fn open(a: &mut App) {
    if a.s.notes.open.is_some() {
        if let Some(w) = a.s.niri.windows.iter().find(|w| w.app_id == "macshell" && w.title == "Notes").map(|w| w.id) {
            a.focus_window(w);
        }
        return;
    }
    let path = a.store.dir.join("notes.json");
    let mut notes = vec![];
    if let Ok(t) = fs::read_to_string(&path) {
        match serde_json::from_str::<Vec<Value>>(&t) {
            Ok(l) => notes = l.iter().map(|n| Note { id: n["id"].as_f64().unwrap_or(0.) as i64, text: n["text"].as_str().unwrap_or("").into(), modified: n["modified"].as_f64().unwrap_or(0.) as i64 }).collect(),
            // Keep the unreadable file instead of writing over it.
            Err(_) => {
                let _ = fs::copy(&path, path.with_extension("json.broken"));
            }
        }
    }
    let win = a.open(Spec { key: Some(key), ..Spec::window("notes", "Notes", (720, 480), (480, 300), view) });
    let zero = Cursor::default();
    let mut o = Box::new(Open { win, notes, chosen: 0, side: 0., ed: editor(&mut a.gfx().text.fonts, ""), undo: vec![], redo: vec![], scale: 1., press: (Instant::now(), (-9., -9.), 0), anchor: (zero, zero) });
    let fs = &mut a.gfx().text.fonts;
    match o.notes.first().map(|n| n.id) {
        Some(id) => o.choose(fs, id),
        None => o.add(fs),
    }
    a.s.notes.open = Some(o);
}
pub fn closing(a: &mut App) {
    if a.s.notes.saving.is_some() {
        save(a);
    }
    a.s.notes.open = None;
    a.cursor(CursorIcon::Default);
}
fn save(a: &mut App) {
    let mut t = a.s.notes.saving.take();
    a.cancel(&mut t);
    let Some(o) = &a.s.notes.open else { return };
    let l: Vec<Value> = o.notes.iter().filter(|n| !n.text.trim().is_empty()).map(|n| json!({ "id": n.id, "text": n.text, "modified": n.modified })).collect();
    let (tmp, path) = (a.store.dir.join(".notes.json.new"), a.store.dir.join("notes.json"));
    let r = serde_json::to_string_pretty(&l).map_err(std::io::Error::from).and_then(|t| fs::write(&tmp, t)).and_then(|_| fs::rename(&tmp, path));
    if let Err(e) = r {
        eprintln!("notes.json: {e}");
    }
    crate::desktop::note_changed(a);
}
/// Runs something on the open window, then keeps the changed text and saves it soon
fn with(a: &mut App, f: impl FnOnce(&mut Open, &mut FontSystem)) {
    let Some(mut o) = a.s.notes.open.take() else { return };
    let old: Vec<i64> = o.notes.iter().map(|n| n.id).collect();
    f(&mut o, &mut a.gfx().text.fonts);
    let changed = o.keep() || old.iter().any(|i| !o.notes.iter().any(|n| n.id == *i));
    a.s.notes.open = Some(o);
    if changed {
        let mut t = a.s.notes.saving.take();
        a.cancel(&mut t);
        a.s.notes.saving = Some(a.after(500, |a| save(a)));
    }
    a.redraw("notes");
}

/// Text on screen gets the new font too
pub fn font_changed(a: &mut App) {
    with(a, |o, _| o.ed.with_buffer_mut(|b| b.lines.iter_mut().for_each(|l| l.reset_shaping())));
}
fn editor(fs: &mut FontSystem, text: &str) -> Editor<'static> {
    let mut b = Buffer::new_empty(Metrics::new(SIZE, LINE));
    b.set_wrap(Wrap::WordOrGlyph);
    b.set_text("", &Attrs::new().family(Family::SansSerif), Shaping::Advanced, None);
    b.shape_until_scroll(fs, false);
    let mut ed = Editor::new(b);
    ed.insert_at(Cursor::default(), text, None);
    ed
}
fn min_max(a: Cursor, b: Cursor) -> (Cursor, Cursor) {
    if (a.line, a.index) <= (b.line, b.index) { (a, b) } else { (b, a) }
}
/// The word, or run of spaces or signs, around a place in a line
fn word(t: &str, at: usize) -> (usize, usize) {
    let kind = |c: char| if c.is_alphanumeric() || c == '_' { 0 } else if c.is_whitespace() { 1 } else { 2 };
    let (l, r) = t.split_at(at);
    let Some(k) = [r.chars().next(), l.chars().next_back()].into_iter().flatten().map(kind).min_by_key(|k| *k) else { return (at, at) };
    let left: usize = l.chars().rev().take_while(|c| kind(*c) == k).map(char::len_utf8).sum();
    let right: usize = r.chars().take_while(|c| kind(*c) == k).map(char::len_utf8).sum();
    (at - left, at + right)
}

impl Open {
    fn text(&self) -> String {
        self.ed.with_buffer(|b| b.lines.iter().map(|l| l.text()).collect::<Vec<_>>().join("\n"))
    }
    fn choose(&mut self, fs: &mut FontSystem, id: i64) {
        self.chosen = id;
        let text = self.notes.iter().find(|n| n.id == id).map_or("", |n| &n.text).replace('\r', "");
        self.ed = editor(fs, &text);
        (self.undo, self.redo) = (vec![], vec![]);
    }
    fn add(&mut self, fs: &mut FontSystem) {
        let id = match self.notes.iter().find(|n| n.text.trim().is_empty()) {
            Some(n) => n.id,
            None => {
                self.notes.insert(0, Note { id: now(), text: String::new(), modified: now() });
                self.notes[0].id
            }
        };
        self.side = 0.;
        self.choose(fs, id);
    }
    fn remove(&mut self, fs: &mut FontSystem) {
        self.notes.retain(|n| n.id != self.chosen);
        match self.notes.first().map(|n| n.id) {
            Some(id) => self.choose(fs, id),
            None => self.add(fs),
        }
    }
    /// Takes the editor's text into the list, on top. True when it was new.
    fn keep(&mut self) -> bool {
        let text = self.text();
        let Some(i) = self.notes.iter().position(|n| n.id == self.chosen) else { return false };
        if self.notes[i].text.replace('\r', "") == text {
            return false;
        }
        self.notes.remove(i);
        self.notes.insert(0, Note { id: self.chosen, text, modified: now() });
        true
    }

    // ---- editing
    fn edit(&mut self, typed: bool, f: impl FnOnce(&mut Editor<'static>)) {
        let before = self.ed.cursor();
        self.ed.start_change();
        f(&mut self.ed);
        let Some(change) = self.ed.finish_change().filter(|c| !c.items.is_empty()) else { return };
        let after = self.ed.cursor();
        self.redo.clear();
        let typed = typed.then(Instant::now);
        if let (Some(t), Some(l)) = (typed, self.undo.last_mut()) {
            if l.after == before && l.typed.is_some_and(|o| t - o < Duration::from_secs(1)) {
                l.change.items.extend(change.items);
                (l.after, l.typed) = (after, typed);
                return;
            }
        }
        self.undo.push(Edited { change, before, after, typed });
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
    }
    fn undo(&mut self, back: bool) {
        let from = if back { &mut self.undo } else { &mut self.redo };
        let Some(mut e) = from.pop() else { return };
        self.ed.set_selection(Selection::None);
        if back {
            let mut c = e.change.clone();
            c.reverse();
            self.ed.apply_change(&c);
        } else {
            self.ed.apply_change(&e.change);
        }
        // Only a cursor that moved is scrolled to
        self.ed.set_cursor(Cursor::new(usize::MAX, 0));
        self.ed.set_cursor(if back { e.before } else { e.after });
        e.typed = None;
        if back { self.redo.push(e) } else { self.undo.push(e) }
    }
    fn insert(&mut self, text: &str, typed: bool) {
        self.edit(typed, |ed| ed.insert_string(text, None));
    }
    fn go(&mut self, fs: &mut FontSystem, m: Motion, select: bool) {
        let old = self.ed.selection_bounds().filter(|b| b.0 != b.1);
        if select {
            if self.ed.selection() == Selection::None {
                self.ed.set_selection(Selection::Normal(self.ed.cursor()));
            }
        } else {
            self.ed.set_selection(Selection::None);
            if let (Some((s, e)), Motion::Left | Motion::Right) = (old, m) {
                return self.ed.set_cursor(if m == Motion::Left { s } else { e });
            }
        }
        self.ed.action(fs, Action::Motion(m));
    }
    fn delete(&mut self, fs: &mut FontSystem, act: Action, far: Option<Motion>) {
        self.edit(false, |ed| {
            if let (Some(m), false) = (far, ed.selection_bounds().is_some_and(|b| b.0 != b.1)) {
                ed.set_selection(Selection::Normal(ed.cursor()));
                ed.action(fs, Action::Motion(m));
            }
            if ed.selection_bounds().is_some_and(|b| b.0 == b.1) {
                ed.set_selection(Selection::None);
            }
            ed.action(fs, act);
        });
    }
    fn selected(&self) -> Option<String> {
        self.ed.copy_selection().filter(|t| !t.is_empty())
    }
    fn mouse(&mut self, fs: &mut FontSystem, e: Ev, area: R, shift: bool) {
        let (x, y) = (((e.x - area.x) * self.scale), ((e.y - area.y) * self.scale));
        let press = match e.what {
            What::Press(1) => true,
            What::Drag => false,
            _ => return,
        };
        if !press && (e.y < area.y || e.y > area.bottom()) {
            // Dragging out of the window scrolls
            let d = if e.y < area.y { e.y - area.y } else { e.y - area.bottom() };
            self.ed.action(fs, Action::Scroll { pixels: d.clamp(-LINE, LINE) * self.scale });
        }
        self.ed.shape_as_needed(fs, false);
        let Some(at) = self.ed.with_buffer(|b| b.hit(x, y.max(0.))) else { return };
        let around = |ed: &Editor, n: u8| ed.with_buffer(|b| {
            let t = b.lines[at.line].text();
            let (s, e) = match n { 2 => word(t, at.index), _ => (0, t.len()) };
            (Cursor::new(at.line, s), Cursor::new(at.line, e))
        });
        if press {
            let (t, p, n) = self.press;
            let again = t.elapsed() < Duration::from_millis(400) && (p.0 - e.x).abs() + (p.1 - e.y).abs() < 5.;
            let n = if again { n % 3 + 1 } else { 1 };
            self.press = (Instant::now(), (e.x, e.y), n);
            if n == 1 {
                if shift {
                    let from = match self.ed.selection() { Selection::Normal(c) => c, _ => self.ed.cursor() };
                    self.anchor = (from, from);
                    self.ed.set_selection(Selection::Normal(from));
                } else {
                    self.anchor = (at, at);
                    self.ed.set_selection(Selection::None);
                }
                return self.ed.set_cursor(at);
            }
            self.anchor = around(&self.ed, n);
        }
        let n = self.press.2;
        let (s, t) = if n == 1 { (at, at) } else { around(&self.ed, n) };
        let (from, to) = if (at.line, at.index) < (self.anchor.0.line, self.anchor.0.index) { (self.anchor.1, s) } else { (self.anchor.0, min_max(t, self.anchor.1).1) };
        let to = if n == 1 { at } else { to };
        self.ed.set_selection(Selection::Normal(from));
        self.ed.set_cursor(to);
    }
}

fn key(a: &mut App, _: u32, k: &Key) {
    if k.ctrl && !k.alt && k.sym == K::v {
        a.bg(|| output(&["wl-paste", "-n", "-t", "text"]), |a, (t, ok)| if ok {
            with(a, |o, _| o.insert(&t.replace("\r\n", "\n").replace('\r', "\n"), false));
        });
        return;
    }
    let k = k.clone();
    with(a, move |o, fs| {
        let far = |near, word| if k.ctrl { word } else { near };
        let motion = match k.sym {
            K::Left => far(Motion::Left, Motion::LeftWord),
            K::Right => far(Motion::Right, Motion::RightWord),
            K::Up => far(Motion::Up, Motion::ParagraphStart),
            K::Down => far(Motion::Down, Motion::ParagraphEnd),
            K::Home => far(Motion::Home, Motion::BufferStart),
            K::End => far(Motion::End, Motion::BufferEnd),
            K::Page_Up => Motion::PageUp,
            K::Page_Down => Motion::PageDown,
            K::BackSpace => return o.delete(fs, Action::Backspace, k.ctrl.then_some(Motion::LeftWord)),
            K::Delete => return o.delete(fs, Action::Delete, k.ctrl.then_some(Motion::RightWord)),
            K::Return | K::KP_Enter => return o.insert("\n", false),
            K::Tab => return o.insert("\t", false),
            _ if k.ctrl && !k.alt => return match k.sym {
                K::a => {
                    let end = o.ed.with_buffer(|b| Cursor::new(b.lines.len() - 1, b.lines.last().map_or(0, |l| l.text().len())));
                    o.ed.set_selection(Selection::Normal(Cursor::default()));
                    o.ed.set_cursor(end);
                }
                K::c | K::x => if let Some(t) = o.selected() {
                    crate::clip::copy(t);
                    if k.sym == K::x {
                        o.delete(fs, Action::Delete, None);
                    }
                },
                K::z | K::Z => o.undo(!k.shift),
                K::y => o.undo(false),
                K::n => o.add(fs),
                _ => {}
            },
            _ => return match &k.text {
                Some(t) if !k.alt && !k.logo && !t.is_empty() && !t.chars().any(char::is_control) => o.insert(t, true),
                _ => {}
            },
        };
        o.go(fs, motion, k.shift);
    });
}

// ---- drawing
fn view(a: &mut App, ui: &mut Ui) {
    let Some(mut o) = a.s.notes.open.take() else { return };
    let th = ui.th;
    let yellow = Col::hex(if th.light { 0xe0a800 } else { 0xffd60a });
    ui.c.rect(ui.all(), 0., if th.light { th.raised } else { th.base });
    ui.c.rect(r(0., 0., SIDE, ui.h), 0., th.ink.a(0.05));
    let win = ui.win;
    ui.press(r(0., 0., ui.w, TOP), move |a, n| if n == 1 { a.drag_window(win) });
    ui.window_buttons("notes");
    ui.text(r(SIDE + 24., 0., ui.w - SIDE - 48., TOP), "Notes", font(16.).bold(), Al::Left);
    let tools: [(&str, fn(&mut Open, &mut FontSystem)); 2] = [("delete", Open::remove), ("edit_square", Open::add)];
    for (i, (glyph, f)) in tools.into_iter().enumerate() {
        let b = r(SIDE - 70. + i as f32 * 30., 13., 30., 28.);
        let over = ui.click(b, move |a| with(a, f));
        ui.glyph(b, glyph, 18., yellow.a(if over { 1. } else { 0.75 }));
    }
    let list = r(10., TOP, SIDE - 20., ui.h - TOP - 8.);
    let max = (o.notes.len() as f32 * ROW - 2. - list.h).max(0.);
    o.side = o.side.clamp(0., max);
    ui.set_clip(Some((list, 0.)));
    ui.list(list, move |a, dy| if let Some(o) = &mut a.s.notes.open {
        o.side += dy;
        a.redraw("notes");
    });
    for (i, n) in o.notes.iter().enumerate() {
        let b = r(list.x, list.y - o.side + i as f32 * ROW, list.w, ROW - 2.);
        if b.bottom() < list.y {
            continue;
        }
        if b.y > list.bottom() {
            break;
        }
        let id = n.id;
        let over = ui.click(b, move |a| with(a, move |o, fs| if o.chosen != id { o.choose(fs, id) }));
        ui.c.rect(b, 9., if id == o.chosen { yellow.a(0.35) } else { th.ink.a(if over { 0.06 } else { 0. }) });
        let mut lines = n.text.lines().filter(|l| !l.trim().is_empty()).map(|l| l.chars().take(80).collect::<String>());
        ui.text(r(b.x + 10., b.y + 8., b.w - 20., 18.), lines.next().as_deref().unwrap_or("New Note"), font(13.).semi(), Al::Left);
        let sub = format!("{}  {}", crate::bar::time("%-d %b", Some(n.modified / 1000)), lines.next().as_deref().unwrap_or("No additional text"));
        ui.text(r(b.x + 10., b.y + 27., b.w - 20., 15.), &sub, font(11.).color(th.dim()), Al::Left);
    }

    let pane = r(SIDE, TOP, ui.w - SIDE, ui.h - TOP);
    let area = r(pane.x + 24., TOP + 4., pane.w - 48., pane.h - 16.);
    ui.set_clip(Some((pane, 0.)));
    ui.enter(pane, |a, on| a.cursor(if on { CursorIcon::Text } else { CursorIcon::Default }));
    ui.on(pane, move |a, e| {
        let shift = a.wl.mods.shift;
        if matches!(e.what, What::Press(1) | What::Drag) {
            with(a, move |o, fs| o.mouse(fs, e, area, shift));
        }
    });
    ui.list(pane, |a, dy| with(a, move |o, fs| {
        let pixels = dy * o.scale;
        o.ed.action(fs, Action::Scroll { pixels });
    }));
    let s = ui.c.s;
    o.scale = s;
    o.ed.with_buffer_mut(|b| b.set_metrics_and_size(Metrics::new(SIZE * s, LINE * s), Some(area.w * s), Some(area.h * s)));
    o.ed.shape_as_needed(&mut ui.g.text.fonts, false);
    let sel = o.ed.selection_bounds().filter(|b| b.0 != b.1);
    let cursor = o.ed.cursor();
    ui.set_clip(Some((r(pane.x, area.y - 2., pane.w, area.h + 4.), 0.)));
    o.ed.with_buffer(|b| {
        for run in b.layout_runs() {
            let Some((from, to)) = sel.filter(|s| s.0.line <= run.line_i && run.line_i <= s.1.line) else { continue };
            let y = area.y + run.line_top / s;
            let mut bars: Vec<(f32, f32)> = run.highlight(from, to).collect();
            // A selected line break shows as a bit of space.
            if run.line_i < to.line && run.glyphs.last().is_none_or(|g| g.end == run.text.len()) {
                bars.push((run.line_w, 6. * s));
            }
            for (x, w) in bars {
                ui.c.rect(r(area.x + x / s, y, w / s, LINE), 0., yellow.a(0.5));
            }
        }
        ui.c.buffer(&mut ui.g.text, b, area.x, area.y, th.ink);
        if let (true, None, Some((x, y))) = (ui.focused, sel, b.cursor_position(&cursor)) {
            ui.c.rect(r(area.x + x / s - 0.5, area.y + y / s, 1.5, LINE), 0.7, yellow);
        }
        // Lines out of sight aren't laid out yet and count as one row.
        let rows = |l: &[cosmic_text::BufferLine]| l.iter().map(|l| l.layout_opt().map_or(1, |l| l.len())).sum::<usize>() as f32 * LINE;
        let (all, Scroll { line, vertical, .. }) = (rows(&b.lines), b.scroll());
        if all > area.h + 1. {
            let above = rows(&b.lines[..line.min(b.lines.len())]) + vertical / s;
            let h = (area.h * area.h / all).max(24.);
            let y = area.y + (area.h - h) * (above / (all - area.h)).clamp(0., 1.);
            ui.c.rect(r(ui.w - 9., y, 5., h), 2.5, th.ink.a(0.25));
        }
    });
    ui.set_clip(None);
    a.s.notes.open = Some(o);
}
#[cfg(test)]
mod tests {
    #[test]
    fn words() {
        assert_eq!(super::word("hello world", 6), (6, 11));
        assert_eq!(super::word("hello world", 5), (0, 5));
        assert_eq!(super::word("né, x", 3), (0, 3));
        assert_eq!(super::word("", 0), (0, 0));
    }
}
