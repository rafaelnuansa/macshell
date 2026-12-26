//! Drop-down menus: of the bar, tray and dock
use crate::{app::{App, Spec}, gfx::*, ui::*};
use smithay_client_toolkit::{seat::keyboard::Keysym as K, shell::wlr_layer::Anchor};
use std::rc::Rc;

#[derive(Clone, Default)]
pub struct Item {
    pub label: String,
    pub hint: String,
    pub checked: bool,
    pub disabled: bool,
    pub line: bool, // a separator
    pub icon: &'static str,
    /// Runs without closing the menu, e.g. to open a submenu
    pub stay: bool,
    /// Of the label, where it isn't the usual one
    pub color: Option<Col>,
    pub size: f32,
    pub run: Option<Rc<dyn Fn(&mut App)>>,
}
pub fn item(label: impl Into<String>, f: impl Fn(&mut App) + 'static) -> Item {
    Item { label: label.into(), run: Some(Rc::new(f)), ..Item::default() }
}
/// Text only
pub fn info(label: impl Into<String>) -> Item {
    Item { label: label.into(), ..Item::default() }
}
pub fn line() -> Item {
    Item { line: true, ..Item::default() }
}
impl Item {
    pub fn hint(self, h: impl Into<String>) -> Item {
        Item { hint: h.into(), ..self }
    }
    pub fn icon(self, icon: &'static str) -> Item {
        Item { icon, ..self }
    }
    fn font(&self) -> Font {
        font(if self.size > 0. { self.size } else { 13. })
    }
    pub fn check(self, on: bool) -> Item {
        Item { checked: on, ..self }
    }
    pub fn off(self, off: bool) -> Item {
        Item { disabled: off, ..self }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum At {
    /// Under the bar, left edge here
    Below(f32),
    /// Above the dock: center, and distance to the bottom
    Above(f32, f32),
    /// Its top left corner on the screen
    Point(f32, f32),
    /// In the middle of the screen, large, with a line to type in
    Middle,
}
#[derive(Default)]
pub struct State {
    /// Whose menu is open, e.g. "app:1"; empty when none is
    pub owner: String,
    pub items: Vec<Item>,
    at: Option<At>,
    pub current: Option<usize>,
    pub win: u32,
    /// Left and right keys: the neighbour menu
    pub step: Option<fn(&mut App, i32)>,
    /// In the middle: every item, what was typed to find one, and the first row that shows
    all: Vec<Item>,
    typed: String,
    top: usize,
    /// Where Escape and Left lead from a submenu
    pub back: Option<Rc<dyn Fn(&mut App)>>,
}

pub fn open(a: &mut App, owner: &str, output: &str, at: At, items: Vec<Item>) {
    let spec = Spec {
        anchor: match at { At::Below(_) => crate::bar::hang(0., 0., 0.).0, At::Point(..) => Anchor::TOP | Anchor::LEFT, At::Above(..) => Anchor::BOTTOM | Anchor::LEFT, At::Middle => Anchor::empty() },
        fade: 110,
        ..Spec::layer("GlobalMenu", output, view).keys(key)
    };
    a.open_popup(Spec { size: (1, 1), ..spec }, 0., Some(|a| {
        a.s.menu.owner.clear();
        a.redraw("bar");
        crate::dock::menu_closed(a);
    }));
    let win = a.find("GlobalMenu").unwrap_or(0);
    let current = (at == At::Middle).then_some(0);
    a.s.menu = State { owner: owner.into(), all: items.clone(), items, at: Some(at), current, win, ..State::default() };
    a.redraw("bar");
}
/// Other items for the open menu
pub fn replace(a: &mut App, items: Vec<Item>) {
    let m = &mut a.s.menu;
    m.current = (m.at == Some(At::Middle)).then_some(0);
    (m.all, m.items, m.typed, m.top, m.back) = (items.clone(), items, String::new(), 0, None);
    a.redraw("GlobalMenu");
}
pub fn is_open(a: &App, owner: &str) -> bool {
    a.s.menu.owner == owner && a.popup() == "GlobalMenu"
}
fn choose(a: &mut App, i: usize) {
    let Some(it) = a.s.menu.items.get(i).cloned() else { return };
    if it.disabled || it.line {
        return;
    }
    if !it.stay {
        a.close_popup();
    }
    if let Some(f) = it.run {
        f(a);
    }
}
fn key(a: &mut App, _: u32, k: &Key) {
    if a.s.menu.at == Some(At::Middle) && middle_key(a, k) {
        return;
    }
    let m = &mut a.s.menu;
    let n = m.items.len() as i32;
    let step = match k.sym {
        K::Escape => return a.close_popup(),
        K::Return | K::KP_Enter | K::space => return if let Some(c) = m.current { choose(a, c) },
        K::Left | K::Right => return if let Some(f) = m.step { f(a, if k.sym == K::Left { -1 } else { 1 }) },
        K::Down => 1,
        K::Up => -1,
        _ => return,
    };
    let mut at = m.current.map_or(if step > 0 { -1 } else { n }, |c| c as i32);
    for _ in 0..n {
        at = (at + step + n) % n;
        if !m.items[at as usize].line {
            m.current = Some(at as usize);
            m.top = m.top.clamp((at as usize + 1).saturating_sub(ROWS), at as usize);
            return;
        }
    }
}
/// Typing finds an item, Escape and Left go back. True when that was all.
fn middle_key(a: &mut App, k: &Key) -> bool {
    let m = &mut a.s.menu;
    match k.sym {
        K::Escape | K::Left => {
            if let Some(f) = m.back.clone() {
                f(a);
                return true;
            }
            return k.sym == K::Left;
        }
        K::BackSpace => _ = m.typed.pop(),
        _ => match k.text.as_deref().filter(|t| !k.ctrl && !k.alt && !k.logo && !t.is_empty() && !t.chars().any(char::is_control)) {
            // Space chooses until something is typed.
            Some(" ") if m.typed.is_empty() => return false,
            Some(t) => m.typed += t,
            None => return false,
        },
    }
    let q = m.typed.to_lowercase();
    m.items = m.all.iter().filter(|i| i.label.to_lowercase().contains(&q)).cloned().collect();
    (m.current, m.top) = ((!m.items.is_empty()).then_some(0), 0);
    a.redraw("GlobalMenu");
    true
}
/// As many rows as show at once in the middle
const ROWS: usize = 12;
fn middle(a: &mut App, ui: &mut Ui) {
    const ROW: f32 = 38.;
    let th = ui.th;
    let (m, most) = (&a.s.menu, a.s.menu.all.len().min(ROWS));
    let (items, typed, top, current) = (m.items.clone(), m.typed.clone(), m.top, m.current);
    let (w, h) = (340., 54. + most as f32 * ROW + 10.);
    ui.resize(w + 2. * PAD, h + 2. * PAD);
    let b = r(PAD, PAD, w, h);
    ui.input_only(vec![b]);
    ui.panel(b, 12.);
    let f = font(16.);
    let hint = if typed.is_empty() { "Go…" } else { &typed };
    ui.text(r(b.x + 20., b.y + 6., w - 40., 42.), hint, f.color(if typed.is_empty() { th.dim() } else { th.ink }), Al::Left);
    ui.line(b.x + 12., b.y + 48., w - 24.);
    ui.scroll(b, move |a, dy| {
        let m = &mut a.s.menu;
        m.top = m.top.saturating_add_signed(dy.signum() as isize).min(m.items.len().saturating_sub(ROWS));
        a.redraw("GlobalMenu");
    });
    for (n, i) in items.iter().enumerate().skip(top).take(ROWS) {
        let row = r(b.x + 8., b.y + 54. + (n - top) as f32 * ROW, w - 16., ROW);
        ui.enter(row, move |a, on| if on {
            a.s.menu.current = Some(n);
            a.redraw("GlobalMenu");
        });
        ui.click(row, move |a| choose(a, n));
        let sel = current == Some(n);
        let ink = if sel { th.primary } else { th.ink };
        if sel {
            ui.c.rect(row, 8., th.ink.a(0.08));
        }
        let glyph = if i.checked { "check" } else { i.icon };
        if !glyph.is_empty() {
            ui.glyph(r(row.x + 12., row.y, 20., ROW), glyph, 19., ink);
        }
        ui.text(r(row.x + 44., row.y, w - 100., ROW), &i.label, f.color(ink), Al::Left);
        if i.stay {
            ui.glyph(r(row.right() - 30., row.y, 20., ROW), "chevron_right", 18., th.dim());
        }
    }
}
const PAD: f32 = 26.; // room for the shadow
#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Accent,
    /// Tinted by the accent
    Tint,
    Grey,
    /// Grey, with the accent at the left
    Bar,
    Outline,
    /// The text takes the accent
    Text,
}
/// How the menus of a system are built
struct Shape {
    row: f32,
    /// Room around the rows, at the sides and above
    pad: (f32, f32),
    panel: f32,
    /// Corners of the marked row
    round: f32,
    mark: Mark,
    /// Lines between all rows
    ruled: bool,
    /// Icons at the right
    right: bool,
}
fn shape(style: &str) -> Shape {
    let s = |row, pad, panel, round, mark| Shape { row, pad, panel, round, mark, ruled: false, right: false };
    match style {
        "ipados" => Shape { ruled: true, right: true, ..s(36., (0., 0.), 12., 0., Mark::Grey) },
        "material" => s(36., (0., 8.), 6., 0., Mark::Tint),
        "android17" => s(38., (7., 7.), 13., 9., Mark::Tint),
        "chromeos" => s(34., (0., 8.), 9., 0., Mark::Grey),
        "fluent" => s(30., (5., 5.), 14., 8., Mark::Bar),
        "windows10" => s(29., (0., 3.), 0., 0., Mark::Grey),
        "plasma" => s(28., (5., 5.), 10., 7., Mark::Outline),
        "gnome" | "ubuntu" => s(32., (6., 6.), 13., 8., Mark::Grey),
        "elementary" => s(27., (0., 5.), 8., 0., Mark::Accent),
        "omarchy" => s(28., (8., 8.), 0., 0., Mark::Text),
        _ => s(26., (6., 6.), 12., 7., Mark::Accent),
    }
}
fn view(a: &mut App, ui: &mut Ui) {
    if a.s.menu.at == Some(At::Middle) {
        return middle(a, ui);
    }
    let items = a.s.menu.items.clone();
    let checks = items.iter().any(|i| i.checked);
    let icons = items.iter().any(|i| !i.icon.is_empty());
    let sh = shape(ui.th.style);
    let inner = if sh.pad.0 == 0. { 6. } else { 0. };
    let left = inner + if icons && !sh.right { 30. } else if checks { 24. } else { 10. };
    let mut widest = 0f32;
    for i in items.iter().filter(|i| !i.line) {
        let hint = if i.hint.is_empty() { 0. } else { ui.width(&i.hint, font(12.)) + 36. };
        widest = widest.max(left + inner + ui.width(&i.label, i.font()) + hint + 14. + if icons && sh.right { 26. } else { 0. });
    }
    let w = (widest + 2. * sh.pad.0).clamp(210., 380.);
    let rule = if sh.ruled { 7. } else { 11. };
    let h = items.iter().map(|i| if i.line { rule } else { sh.row }).sum::<f32>() + 2. * sh.pad.1;
    ui.resize(w + 2. * PAD, h + 2. * PAD);
    let o = a.out(&ui.out);
    if let Some(at) = a.s.menu.at {
        let fit = |x: f32| x.min(o.w as f32 - w - 4.).max(4.);
        let m = match at {
            At::Below(x) => crate::bar::hang(fit(x), 4., PAD).1,
            At::Point(x, y) => ((y.min(o.h as f32 - h - 4.).max(4.) - PAD) as i32, 0, 0, (fit(x) - PAD) as i32),
            At::Middle => (0, 0, 0, 0),
            At::Above(c, b) => (0, 0, (b - PAD) as i32, (fit(c - w / 2.) - PAD) as i32),
        };
        if a.wins.iter().any(|w| w.id == ui.win && w.spec.margin != m) {
            a.place(ui.win, |s| s.margin = m);
        }
    }
    let b = r(PAD, PAD, w, h);
    ui.input_only(vec![b]);
    ui.panel(b, sh.panel);
    let th = ui.th;
    // Rows that reach the edges must not stick out of the round corners.
    ui.set_clip(Some((b, sh.panel)));
    let mut y = b.y + sh.pad.1;
    for (n, i) in items.iter().enumerate() {
        if i.line {
            if sh.ruled {
                ui.c.rect(r(b.x, y, w, rule), 0., th.ink.a(0.08));
            } else {
                let side = if sh.pad.0 == 0. { 0. } else { 16. };
                ui.line(b.x + side, y + 5., w - 2. * side);
            }
            y += rule;
            continue;
        }
        let row = r(b.x + sh.pad.0, y, w - 2. * sh.pad.0, sh.row);
        y += sh.row;
        ui.enter(row, move |a, on| {
            let c = &mut a.s.menu.current;
            if on { *c = Some(n) } else if *c == Some(n) { *c = None }
            a.redraw("GlobalMenu");
        });
        ui.click(row, move |a| choose(a, n));
        if sh.ruled && items.get(n + 1).is_some_and(|i| !i.line) {
            ui.line(row.x, row.bottom() - 1., row.w);
        }
        let sel = a.s.menu.current == Some(n) && !i.disabled;
        let ink = if i.disabled { th.ink.a(0.4) } else {
            match sh.mark { Mark::Accent if sel => th.on, Mark::Text if sel => th.primary, _ => i.color.unwrap_or(th.ink) }
        };
        let k = ui.anim(row, sel, 90);
        match sh.mark {
            Mark::Accent => ui.c.rect(row, sh.round, th.primary.a(k)),
            Mark::Tint => ui.c.rect(row, sh.round, th.primary.a(0.22 * k)),
            Mark::Grey | Mark::Text => ui.c.rect(row, sh.round, th.ink.a(0.1 * k)),
            Mark::Bar => {
                ui.c.rect(row, sh.round, th.ink.a(0.1 * k));
                ui.c.rect(r(row.x, row.cy() - 8. * k, 3., 16. * k), 1.5, th.primary);
            }
            Mark::Outline => {
                ui.c.rect(row, sh.round, th.primary.a(0.25 * k));
                ui.c.border(row, sh.round, 1., th.primary.a(k));
            }
        }
        let gx = if sh.right { row.right() - 28. } else { row.x + inner + 7. };
        let glyph = if i.checked { "check" } else { i.icon };
        if i.checked && !(icons && !sh.right) {
            ui.glyph(r(row.x + inner + 4., row.y, 17., sh.row), "check", 15., ink);
        } else if !glyph.is_empty() {
            ui.glyph(r(gx, row.y, 17., sh.row), glyph, 16., if i.checked { ink } else { ink.a(0.8) });
        }
        let end = inner + if icons && sh.right { 34. } else { 10. };
        let hint = if i.hint.is_empty() { 0. } else { ui.width(&i.hint, font(12.)) };
        let room = row.w - left - end - if hint > 0. { hint + 16. } else { 0. };
        ui.text(r(row.x + left, row.y, room + 1., sh.row), &i.label, i.font().color(ink), Al::Left);
        if hint > 0. {
            ui.text(r(row.right() - end - hint - 2., row.y, hint + 2., sh.row), &i.hint, font(12.).color(if sel { ink } else { th.ink.a(0.5) }), Al::Right);
        }
    }
    ui.set_clip(None);
}
