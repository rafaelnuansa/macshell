//! What the button in the corner opens where that is not a menu: Start in Windows, the launcher
//! of ChromeOS and Plasma, the app grid of GNOME and Android, the App Library of iPadOS.
use crate::{app::{App, Spec}, apps::{Entry, GROUPS}, bar, dock, gfx::*, ipc::shell, menu::{self, At, item, line}, settings, sys, ui::*};
use smithay_client_toolkit::seat::keyboard::Keysym as K;
use std::rc::Rc;

#[derive(Default)]
pub struct State {
    input: Input,
    /// Of all apps shown, in the order they are drawn
    current: usize,
    scroll: f32,
    height: f32,
    /// Which group shows; 0 is all or the favourites
    group: usize,
    /// All apps instead of the pinned ones
    all: bool,
    /// Top left of the panel on the screen
    at: (f32, f32),
    /// What was drawn, for the keyboard
    shown: Vec<Rc<Entry>>,
    columns: usize,
}
pub const NAME: &str = "Start";
const PAD: f32 = 26.;

#[derive(Clone, Copy, PartialEq)]
enum Side {
    None,
    /// Small icons, as in Windows 10
    Rail,
    Groups,
}
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Logo,
    /// In the middle of the bar
    Bar,
    Screen,
}
#[derive(Clone, Copy, PartialEq)]
enum Body {
    /// Pinned apps, then those used most
    Pinned,
    /// A row of suggestions, then everything
    Grid,
    /// An alphabetical list with tiles beside it
    Tiles,
    /// Large tiles with a group each
    Library,
}
struct Shape {
    size: (f32, f32),
    columns: usize,
    icon: f32,
    corner: f32,
    side: Side,
    place: Place,
    body: Body,
    /// The search field is a pill
    pill: bool,
}
fn shape(style: &str) -> Shape {
    let s = |size, columns, icon, corner, side, place, body, pill| Shape { size, columns, icon, corner, side, place, body, pill };
    match style {
        "fluent" => s((600., 600.), 6, 34., 14., Side::None, Place::Bar, Body::Pinned, true),
        "windows10" => s((640., 540.), 3, 34., 0., Side::Rail, Place::Logo, Body::Tiles, false),
        "plasma" => s((620., 500.), 4, 44., 10., Side::Groups, Place::Logo, Body::Grid, false),
        "chromeos" => s((560., 580.), 5, 46., 18., Side::None, Place::Logo, Body::Grid, true),
        "material" | "android17" => s((470., 600.), 5, 48., 18., Side::None, Place::Logo, Body::Grid, true),
        "gnome" | "ubuntu" => s((760., 560.), 6, 60., 22., Side::None, Place::Screen, Body::Grid, true),
        "elementary" => s((540., 470.), 5, 46., 9., Side::Groups, Place::Logo, Body::Grid, false),
        "ipados" => s((620., 580.), 3, 52., 22., Side::None, Place::Logo, Body::Library, true),
        _ => s((560., 560.), 5, 46., 14., Side::None, Place::Logo, Body::Grid, false),
    }
}
/// Whether this style has one; macOS and Omarchy have menus.
pub fn has(style: &str) -> bool {
    !matches!(style, "macos" | "omarchy")
}
pub fn toggle(a: &mut App, out: &str) {
    if a.popup() == NAME {
        return a.close_popup();
    }
    a.s.apps.refresh();
    let out = if out.is_empty() { a.focused_output() } else { out.to_string() };
    let (sh, o) = (shape(a.theme.style), a.out(&out));
    let (left, top, right, bottom) = bar::room();
    let (w, h) = (sh.size.0.min(o.w as f32 - left - right - 16.), sh.size.1.min(o.h as f32 - top - bottom - 16.));
    let x = match sh.place {
        Place::Logo => a.s.bar.logo.get(&out).copied().unwrap_or(8.).max(left + 8.),
        _ => (o.w as f32 - w) / 2.,
    }.min(o.w as f32 - right - w - 8.);
    let y = if sh.place == Place::Screen { (top + o.h as f32 - bottom - h) / 2. } else if bar::at_bottom() { o.h as f32 - bottom - h - 8. } else { top + 6. };
    let spec = Spec { size: ((w + 2. * PAD) as u32, (h + 2. * PAD) as u32), margin: ((y - PAD) as i32, 0, 0, (x - PAD) as i32), fade: 140, ..Spec::layer(NAME, &out, view).keys(key) };
    a.open_popup(spec, 0., Some(|a| {
        a.s.start = State::default();
        a.redraw("bar");
    }));
    a.s.start.at = (x, y);
    a.redraw("bar");
}
fn launch(a: &mut App, e: &Entry) {
    a.close_popup();
    a.launch(e, None);
}
fn key(a: &mut App, _: u32, k: &Key) {
    let s = &mut a.s.start;
    let (n, c) = (s.shown.len(), s.columns.max(1));
    match k.sym {
        K::Escape if s.input.text.is_empty() => return a.close_popup(),
        K::Escape => s.input.clear(),
        K::Return | K::KP_Enter => return if let Some(e) = s.shown.get(s.current).cloned() { launch(a, &e) },
        K::Down => s.current = (s.current + c).min(n.saturating_sub(1)),
        K::Up => s.current = s.current.saturating_sub(c),
        K::Tab | K::Right => s.current = (s.current + 1).min(n.saturating_sub(1)),
        K::ISO_Left_Tab | K::Left => s.current = s.current.saturating_sub(1),
        _ => {
            s.input.key(k);
        }
    }
    if !matches!(k.sym, K::Down | K::Up | K::Tab | K::Right | K::ISO_Left_Tab | K::Left) {
        (s.current, s.scroll) = (0, 0.);
    }
    a.redraw(NAME);
}
fn used(a: &App, n: usize) -> Vec<Rc<Entry>> {
    let mut l: Vec<_> = a.s.apps.list.iter().filter(|e| !e.hidden).map(|e| (a.store.num("usage", &e.id, 0.) as i64, e.clone())).filter(|e| e.0 > 0).collect();
    l.sort_by_key(|e| -e.0);
    l.into_iter().take(n).map(|e| e.1).collect()
}
/// What a right click on an app offers
pub fn about(a: &mut App, e: &Rc<Entry>, out: &str, at: (f32, f32)) {
    let (x, y, z) = (e.clone(), e.id.clone(), e.id.clone());
    let there = dock::pins(a).iter().any(|p| *p == e.id);
    let mut v = vec![item("Open", move |a| a.launch(&x, None))];
    for (i, act) in e.actions.iter().enumerate().take(4) {
        let e = e.clone();
        v.push(item(&act.name, move |a| a.launch(&e, Some(i))));
    }
    v.extend([line(), item(if there { "Remove from the Dock" } else { "Keep in the Dock" }, move |a| {
        let mut l = dock::pins(a);
        if there { l.retain(|p| *p != y) } else { l.push(y.clone()) }
        a.set("dock", "pins", l.into());
    }), item("Put on the Desktop", move |a| crate::desktop::add(a, "app", &z))]);
    menu::open(a, "app", out, At::Point(at.0, at.1), v);
}

fn view(a: &mut App, ui: &mut Ui) {
    let (th, sh) = (ui.th, shape(ui.th.style));
    let b = r(PAD, PAD, ui.w - 2. * PAD, ui.h - 2. * PAD);
    ui.input_only(vec![b]);
    ui.panel(b, sh.corner);
    ui.on(b, |_, _| {});
    let typed = a.s.start.input.text.clone();
    let foot = if sh.side == Side::Rail { 0. } else { 54. };
    let mut inner = r(b.x + 16., b.y + 14., b.w - 32., b.h - 14. - foot);
    if foot > 0. {
        footer(a, ui, r(b.x, b.bottom() - foot, b.w, foot), sh.corner);
    }
    if sh.side == Side::Rail {
        rail(a, ui, r(b.x, b.y, 48., b.h));
        inner = r(b.x + 56., b.y + 10., b.w - 64., b.h - 12.);
    }
    // Search
    let list = if sh.body == Body::Tiles { 232. } else { inner.w };
    let wide = if sh.place == Place::Screen { inner.w.min(340.) } else { list };
    let f = r(inner.x + (list - wide) / 2., inner.y, wide, 36.);
    ui.c.rect(f, if sh.pill { 18. } else { 7. }, th.ink.a(0.09));
    if th.kit == Kit::Fluent {
        ui.c.rect(r(f.x + if sh.pill { 14. } else { 2. }, f.bottom() - 2., f.w - if sh.pill { 28. } else { 4. }, 2.), 1., th.primary);
    }
    ui.glyph(r(f.x + 10., f.y, 20., f.h), "search", 18., th.dim());
    let input = a.s.start.input.clone();
    ui.input_text(r(f.x + 38., f.y, f.w - 50., f.h), &input, "Search apps", font(13.5), true);
    inner = r(inner.x, f.bottom() + 12., inner.w, inner.bottom() - f.bottom() - 12.);

    a.s.start.shown.clear();
    a.s.start.columns = sh.columns;
    let mut area = inner;
    if !typed.is_empty() {
        let found = found(a, &typed);
        a.s.start.columns = 1;
        if found.is_empty() {
            return ui.text(r(inner.x, inner.y + 30., list, 24.), "No apps found", font(13.).color(th.dim()), Al::Center);
        }
        area.w = list;
        let win = ui.win;
        scrolled(a, ui, area, |a, ui, y| rows(a, ui, r(area.x, y, area.w, 40.), &found, 1, true));
        let _ = win;
        return;
    }
    if sh.side == Side::Groups {
        groups(a, ui, r(inner.x - 4., inner.y, 150., inner.h));
        area = r(inner.x + 158., inner.y, inner.w - 158., inner.h);
    }
    let all: Vec<Rc<Entry>> = a.s.apps.list.iter().filter(|e| !e.hidden).cloned().collect();
    match sh.body {
        Body::Tiles => {
            let mut tiles = pinned(a);
            tiles.extend(used(a, 12));
            unique(&mut tiles);
            tiles.truncate(12);
            let side = r(area.x + list + 14., b.y + 10., area.w - list - 14., b.h - 20.);
            area.w = list;
            scrolled(a, ui, area, |a, ui, y| rows(a, ui, r(area.x, y, area.w, 36.), &all, 1, true));
            let z = (side.w - 16.) / 3.;
            ui.text(r(side.x, side.y, side.w, 24.), "Pinned", font(12.5).semi(), Al::Left);
            for (i, e) in tiles.into_iter().enumerate() {
                let t = r(side.x + (i % 3) as f32 * (z + 6.), side.y + 28. + (i / 3) as f32 * (z + 6.), z, z);
                if t.bottom() > side.bottom() {
                    break;
                }
                let over = app_area(a, ui, t, &e);
                ui.c.rect(t, 0., th.primary.mix(Col::BLACK, 0.35).a(if over { 1. } else { 0.85 }));
                if over {
                    ui.c.border(t, 0., 2., th.ink.a(0.4));
                }
                picture(ui, t.mid(36., 36.), &e);
                ui.text(r(t.x + 7., t.bottom() - 21., t.w - 12., 18.), &e.name, font(11.).color(Col::WHITE), Al::Left);
            }
        }
        Body::Pinned => {
            let mut pins = pinned(a);
            pins.extend(used(a, 18));
            unique(&mut pins);
            pins.truncate(18);
            let full = a.s.start.all;
            let often = used(a, 6);
            head(ui, area.x, area.y, area.w, if full { "All apps" } else { "Pinned" }, Some((if full { "‹ Back" } else { "All apps ›" }, |a| {
                let s = &mut a.s.start;
                (s.all, s.scroll, s.current) = (!s.all, 0., 0);
                a.redraw(NAME);
            })));
            let area = r(area.x, area.y + 34., area.w, area.h - 34.);
            scrolled(a, ui, area, |a, ui, mut y| {
                if full {
                    return rows(a, ui, r(area.x, y, area.w, 40.), &all, 1, true);
                }
                y = cells(a, ui, r(area.x, y, area.w, 88.), &pins, sh.columns, sh.icon) + 10.;
                if !often.is_empty() {
                    head(ui, area.x, y, area.w, "Used most", None);
                    y = rows(a, ui, r(area.x, y + 32., area.w, 46.), &often, 2, false);
                }
                y
            });
        }
        Body::Library => scrolled(a, ui, area, |a, ui, y| library(a, ui, r(area.x, y, area.w, 0.), &all, sh.columns, sh.icon)),
        Body::Grid => {
            let g = a.s.start.group;
            let high = sh.icon + 46.;
            let (often, l) = match g {
                0 => (used(a, sh.columns), all),
                g => (vec![], all.into_iter().filter(|e| e.group == GROUPS[g - 1].0).collect()),
            };
            scrolled(a, ui, area, |a, ui, mut y| {
                if !often.is_empty() {
                    y = cells(a, ui, r(area.x, y, area.w, high), &often, sh.columns, sh.icon) + 6.;
                    ui.line(area.x + 8., y, area.w - 16.);
                    y += 8.;
                }
                cells(a, ui, r(area.x, y, area.w, high), &l, sh.columns, sh.icon)
            });
        }
    }
}
fn unique(l: &mut Vec<Rc<Entry>>) {
    let mut seen = std::collections::HashSet::new();
    l.retain(|e| seen.insert(e.id.clone()));
}
fn pinned(a: &mut App) -> Vec<Rc<Entry>> {
    dock::pins(a).iter().filter_map(|p| a.s.apps.lookup(p)).collect()
}
fn found(a: &App, q: &str) -> Vec<Rc<Entry>> {
    let q = q.to_lowercase();
    let mut l: Vec<_> = a.s.apps.list.iter().filter(|e| !e.hidden).map(|e| (crate::spotlight::score(e, &q), a.store.num("usage", &e.id, 0.) as i64, e.clone())).filter(|e| e.0 > 0).collect();
    l.sort_by_key(|e| std::cmp::Reverse((e.0, e.1)));
    l.into_iter().map(|e| e.2).collect()
}
/// Draws `f` from the scrolled top; it returns where it ends.
fn scrolled(a: &mut App, ui: &mut Ui, area: R, f: impl FnOnce(&mut App, &mut Ui, f32) -> f32) {
    let most = (a.s.start.height - area.h).max(0.);
    let s = &mut a.s.start;
    s.scroll = s.scroll.clamp(0., most);
    let top = area.y - s.scroll;
    ui.list(area, move |a, dy| {
        a.s.start.scroll += dy;
        a.redraw(NAME);
    });
    ui.set_clip(Some((area, 0.)));
    ui.from = top;
    let end = f(a, ui, top);
    ui.from = 0.;
    ui.set_clip(None);
    let old = std::mem::replace(&mut a.s.start.height, end - top);
    if old != a.s.start.height {
        ui.again();
    }
    if most > 0. {
        let k = area.h / (area.h + most);
        let y = area.y + (area.h - area.h * k) * (area.y - top) / most;
        ui.c.rect(r(area.right() + 3., y, 4., area.h * k), 2., ui.th.ink.a(0.25));
    }
}
fn head(ui: &mut Ui, x: f32, y: f32, w: f32, t: &str, more: Option<(&str, fn(&mut App))>) {
    ui.text(r(x + 8., y, w, 26.), t, font(13.5).semi(), Al::Left);
    if let Some((t, f)) = more {
        let tw = ui.width(t, font(12.)) + 20.;
        let b = r(x + w - tw - 4., y + 1., tw, 24.);
        let over = ui.click(b, f);
        ui.c.rect(b, 5., ui.th.ink.a(if over { 0.16 } else { 0.09 }));
        ui.text(b, t, font(12.), Al::Center);
    }
}
/// Icon of an app, on a round plate where Android would cut it so
fn picture(ui: &mut Ui, b: R, e: &Entry) {
    let name = if e.icon.is_empty() { &e.id } else { &e.icon };
    let px = (b.w * ui.c.s).round() as u32;
    let img = ui.g.icons.get(name, px, ui.th.light).or_else(|| ui.g.icons.get("application-x-executable", px, ui.th.light));
    let round = matches!(ui.th.style, "material" | "android17");
    if round {
        ui.c.rect(b, b.w / 2., if ui.th.light { Col::WHITE } else { ui.th.base.mix(ui.th.ink, 0.17) });
    }
    if let Some(i) = img {
        ui.c.image(&i, b, if round { b.w / 2. } else { 0. }, 1.);
    }
}
/// The clicks on an app; also notes it for the keyboard. True while it is marked.
fn app_area(a: &mut App, ui: &mut Ui, b: R, e: &Rc<Entry>) -> bool {
    let n = a.s.start.shown.len();
    a.s.start.shown.push(e.clone());
    let (x, y) = (e.clone(), e.clone());
    let out = ui.out.clone();
    let over = ui.on(b, move |a, ev| match ev.what {
        What::Release(1, true) => launch(a, &x),
        What::Press(3) => {
            let at = a.s.start.at;
            about(a, &y, &out, (at.0 + ev.x - PAD, at.1 + ev.y - PAD));
        }
        _ => {}
    });
    over || a.s.start.current == n && (n > 0 || !a.s.start.input.text.is_empty())
}
/// `b`: the first row. Returns where the last one ends.
fn cells(a: &mut App, ui: &mut Ui, b: R, l: &[Rc<Entry>], columns: usize, icon: f32) -> f32 {
    let w = b.w / columns as f32;
    for (i, e) in l.iter().enumerate() {
        let c = r(b.x + (i % columns) as f32 * w, b.y + (i / columns) as f32 * b.h, w, b.h);
        // What is scrolled away only counts.
        if c.bottom() < 0. || c.y > ui.h {
            a.s.start.shown.push(e.clone());
            continue;
        }
        let on = app_area(a, ui, c, e);
        let k = ui.anim(c, on, 110);
        ui.c.rect(c.inset(3.), 9., ui.th.ink.a(0.1 * k));
        picture(ui, r(c.cx() - icon / 2., c.y + 9., icon, icon), e);
        ui.para(c.x + 5., c.y + icon + 13., w - 10., &e.name, font(11.5), 2, Al::Center);
    }
    b.y + l.len().div_ceil(columns) as f32 * b.h
}
/// A list with small icons; `letters` puts one before each new initial
fn rows(a: &mut App, ui: &mut Ui, b: R, l: &[Rc<Entry>], columns: usize, letters: bool) -> f32 {
    let (w, mut y, mut last) = (b.w / columns as f32, b.y, String::new());
    let letters = letters && a.s.start.input.text.is_empty();
    for (i, e) in l.iter().enumerate() {
        let first: String = e.name.chars().take(1).flat_map(char::to_uppercase).collect();
        if letters && first != last {
            ui.text(r(b.x + 12., y, 40., 26.), &first, font(12.).semi().color(ui.th.dim()), Al::Left);
            y += 26.;
            last = first;
        }
        let c = r(b.x + (i % columns) as f32 * w, y, w, b.h);
        if i % columns == columns - 1 || i == l.len() - 1 {
            y += b.h;
        }
        if c.bottom() < 0. || c.y > ui.h {
            a.s.start.shown.push(e.clone());
            continue;
        }
        let on = app_area(a, ui, c, e);
        let k = ui.anim(c, on, 110);
        ui.c.rect(r(c.x + 2., c.y + 1., c.w - 4., c.h - 2.), 7., ui.th.ink.a(0.1 * k));
        let z = (b.h - 12.).min(28.);
        picture(ui, r(c.x + 10., c.cy() - z / 2., z, z), e);
        ui.text(r(c.x + z + 22., c.y, c.w - z - 30., c.h), &e.name, font(13.), Al::Left);
    }
    y
}
/// The App Library of iPadOS: a tile for each group with its first apps
fn library(a: &mut App, ui: &mut Ui, b: R, all: &[Rc<Entry>], columns: usize, icon: f32) -> f32 {
    let w = (b.w - (columns - 1) as f32 * 16.) / columns as f32;
    let mut n = 0;
    for (g, _) in GROUPS {
        let mut l: Vec<_> = all.iter().filter(|e| e.group == g).cloned().collect();
        if l.is_empty() {
            continue;
        }
        l.sort_by_key(|e| -(a.store.num("usage", &e.id, 0.) as i64));
        let t = r(b.x + (n % columns) as f32 * (w + 16.), b.y + (n / columns) as f32 * (w + 34.), w, w);
        n += 1;
        ui.c.rect(t, 22., ui.th.ink.a(0.1));
        let gap = (w - 2. * icon) / 3.;
        let many = l.len() > 4;
        for (i, e) in l.iter().take(if many { 3 } else { 4 }).enumerate() {
            let c = r(t.x + gap + (i % 2) as f32 * (icon + gap), t.y + gap + (i / 2) as f32 * (icon + gap), icon, icon);
            let on = app_area(a, ui, c, e);
            picture(ui, c.inset(if on { -2. } else { 0. }), e);
        }
        if many {
            // The rest, small; the search finds them by name
            let c = r(t.x + 2. * gap + icon, t.y + 2. * gap + icon, icon, icon);
            let z = icon * 0.45;
            for (i, e) in l[3..].iter().take(4).enumerate() {
                let c = r(c.x + (i % 2) as f32 * (icon - z), c.y + (i / 2) as f32 * (icon - z), z, z);
                app_area(a, ui, c, e);
                picture(ui, c, e);
            }
        }
        ui.text(r(t.x, t.bottom() + 4., w, 20.), g, font(12.).color(ui.th.ink.a(0.8)), Al::Center);
    }
    b.y + n.div_ceil(columns) as f32 * (w + 34.)
}
fn groups(a: &mut App, ui: &mut Ui, b: R) {
    let th = ui.th;
    let there: Vec<usize> = GROUPS.iter().enumerate().filter(|(_, g)| a.s.apps.list.iter().any(|e| !e.hidden && e.group == g.0)).map(|x| x.0 + 1).collect();
    let mut y = b.y;
    for i in std::iter::once(0).chain(there) {
        let (name, glyph) = if i == 0 { ("All apps", "apps") } else { GROUPS[i - 1] };
        let c = r(b.x, y, b.w - 8., 32.);
        y += 33.;
        if c.bottom() > b.bottom() {
            break;
        }
        let over = ui.click(c, move |a| {
            let s = &mut a.s.start;
            (s.group, s.scroll, s.current) = (i, 0., 0);
            a.redraw(NAME);
        });
        let on = a.s.start.group == i;
        ui.c.rect(c, 6., if on { th.primary.a(0.25) } else { th.ink.a(if over { 0.08 } else { 0. }) });
        ui.glyph(r(c.x + 8., c.y, 18., c.h), glyph, 17., if on { th.primary } else { th.ink.a(0.8) });
        ui.text(r(c.x + 33., c.y, c.w - 36., c.h), name, font(12.5), Al::Left);
    }
    ui.c.rect(r(b.right(), b.y, 1., b.h - 8.), 0., th.ink.a(0.12));
}
type Act = fn(&mut App);
const POWER: [(&str, &str, Act); 5] = [
    ("settings", "Settings", |a| shell(a, &["settings", "open"])), ("lock", "Lock", |a| shell(a, &["lock", "lock"])), ("bedtime", "Sleep", |a| sys::power(a, "suspend")),
    ("restart_alt", "Restart", |a| crate::dialogs::show(a, "restart")), ("power_settings_new", "Shut Down", |a| crate::dialogs::show(a, "shutdown")),
];
fn footer(a: &mut App, ui: &mut Ui, b: R, corner: f32) {
    let th = ui.th;
    ui.set_clip(Some((b, 0.)));
    ui.c.rect(r(b.x, b.y - 40., b.w, b.h + 40.), corner, th.ink.a(0.05));
    ui.set_clip(None);
    ui.line(b.x, b.y, b.w);
    let name = settings::user_name();
    let u = r(b.x + 14., b.y + 8., (ui.width(&name, font(13.)) + 56.).min(b.w * 0.45), 38.);
    let over = ui.click(u, |a| {
        a.close_popup();
        shell(a, &["settings", "open", "about"]);
    });
    ui.c.rect(u, 8., th.ink.a(if over { 0.1 } else { 0. }));
    settings::draw_avatar(a, ui, r(u.x + 6., u.y + 5., 28., 28.), &name);
    ui.text(r(u.x + 43., u.y, u.w - 46., u.h), &name, font(13.).medium(), Al::Left);
    for (i, (glyph, _, f)) in POWER.into_iter().enumerate() {
        ui.icon_button(r(b.right() - 16. - 40. * (POWER.len() - i) as f32 + 4., b.y + 9., 36., 36.), glyph, 19., true, move |a| {
            a.close_popup();
            f(a);
        });
    }
}
fn rail(a: &mut App, ui: &mut Ui, b: R) {
    let th = ui.th;
    ui.c.rect(b, 0., Col::BLACK.a(if th.light { 0.06 } else { 0.25 }));
    let name = settings::user_name();
    let y = |i: usize| b.bottom() - 48. * (POWER.len() - i) as f32;
    let u = r(b.x, y(0) - 48., 48., 48.);
    if ui.click(u, |a| { a.close_popup(); shell(a, &["settings", "open", "about"]) }) {
        ui.c.rect(u, 0., th.ink.a(0.1));
    }
    settings::draw_avatar(a, ui, u.mid(24., 24.), &name);
    for (i, (glyph, _, f)) in POWER.into_iter().enumerate() {
        let c = r(b.x, y(i), 48., 48.);
        if ui.click(c, move |a| { a.close_popup(); f(a) }) {
            ui.c.rect(c, 0., th.ink.a(0.1));
        }
        ui.glyph(c, glyph, 19., th.ink);
    }
}
