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
}

pub fn open(a: &mut App, owner: &str, output: &str, at: At, items: Vec<Item>) {
    let spec = Spec {
        anchor: if matches!(at, At::Below(_)) { crate::bar::hang(0., 0., 0.).0 } else { Anchor::BOTTOM | Anchor::LEFT },
        fade: 110,
        ..Spec::layer("GlobalMenu", output, view).keys(key)
    };
    a.open_popup(Spec { size: (1, 1), ..spec }, 0., Some(|a| {
        a.s.menu.owner.clear();
        a.redraw("bar");
        crate::dock::menu_closed(a);
    }));
    let win = a.find("GlobalMenu").unwrap_or(0);
    a.s.menu = State { owner: owner.into(), items, at: Some(at), current: None, win, step: None };
    a.redraw("bar");
}
/// Other items for the open menu
pub fn replace(a: &mut App, items: Vec<Item>) {
    a.s.menu.items = items;
    a.s.menu.current = None;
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
            return;
        }
    }
}
const PAD: f32 = 26.; // room for the shadow
fn view(a: &mut App, ui: &mut Ui) {
    let items = a.s.menu.items.clone();
    let checks = items.iter().any(|i| i.checked);
    let icons = items.iter().any(|i| !i.icon.is_empty());
    let left = if icons { 30. } else if checks { 24. } else { 10. };
    let mut widest = 0f32;
    for i in items.iter().filter(|i| !i.line) {
        let hint = if i.hint.is_empty() { 0. } else { ui.width(&i.hint, font(12.)) + 36. };
        widest = widest.max(left + ui.width(&i.label, i.font()) + hint + 14.);
    }
    let w = (widest + 12.).clamp(210., 380.);
    let h = items.iter().map(|i| if i.line { 11. } else { 26. }).sum::<f32>() + 12.;
    ui.resize(w + 2. * PAD, h + 2. * PAD);
    let o = a.out(&ui.out);
    if let Some(at) = a.s.menu.at {
        let fit = |x: f32| x.min(o.w as f32 - w - 4.).max(4.);
        let m = match at {
            At::Below(x) => crate::bar::hang(fit(x), 4., PAD).1,
            At::Above(c, b) => (0, 0, (b - PAD) as i32, (fit(c - w / 2.) - PAD) as i32),
        };
        if a.wins.iter().any(|w| w.id == ui.win && w.spec.margin != m) {
            a.place(ui.win, |s| s.margin = m);
        }
    }
    let b = r(PAD, PAD, w, h);
    ui.input_only(vec![b]);
    ui.panel(b, 12.);
    let mut y = b.y + 6.;
    for (n, i) in items.iter().enumerate() {
        if i.line {
            ui.line(b.x + 16., y + 5., w - 32.);
            y += 11.;
            continue;
        }
        let row = r(b.x + 6., y, w - 12., 26.);
        y += 26.;
        ui.enter(row, move |a, on| {
            let c = &mut a.s.menu.current;
            if on { *c = Some(n) } else if *c == Some(n) { *c = None }
            a.redraw("GlobalMenu");
        });
        ui.click(row, move |a| choose(a, n));
        let sel = a.s.menu.current == Some(n) && !i.disabled;
        let tinted = ui.th.kit == Kit::Material;
        let ink = if sel && !tinted { ui.th.on } else if i.disabled { ui.th.ink.a(0.4) } else { i.color.unwrap_or(ui.th.ink) };
        let k = ui.anim(row, sel, 90);
        ui.c.rect(row, if tinted { 13. } else { 7. }, ui.th.primary.a(k * if tinted { 0.22 } else { 1. }));
        if i.checked {
            ui.glyph(r(row.x + if icons { 7. } else { 4. }, row.y, 17., 26.), "check", 15., ink);
        } else if !i.icon.is_empty() {
            ui.glyph(r(row.x + 7., row.y, 17., 26.), i.icon, 16., ink.a(0.8));
        }
        let hint = if i.hint.is_empty() { 0. } else { ui.width(&i.hint, font(12.)) };
        let room = row.w - left - 10. - if hint > 0. { hint + 16. } else { 0. };
        ui.text(r(row.x + left, row.y, room, 26.), &i.label, i.font().color(ink), Al::Left);
        if hint > 0. {
            ui.text(r(row.right() - 10. - hint - 2., row.y, hint + 2., 26.), &i.hint, font(12.).color(if sel { ink } else { ui.th.ink.a(0.5) }), Al::Right);
        }
    }
}
