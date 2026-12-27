//! The dock. Its window exists only while it shows; a covered dock costs nothing.
use crate::{app::{App, Spec}, gfx::*, menu::{self, At, Item, item, line}, niri, ui::*};
use serde_json::json;
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, shell::wlr_layer::{Anchor, Layer}};
use std::{collections::HashMap, time::Instant};

const GAP: f32 = 6.;
const PAD: f32 = 7.;
const REACH: f32 = 150.; // how far the magnification spreads
const SIDE: f32 = 110.; // room for the grown icons at the ends

#[derive(Default)]
pub struct State {
    /// Shown over windows by the shortcut. Always temporary: ends on use, or shortly after
    /// the pointer leaves.
    forced: bool,
    timer: Option<RegistrationToken>,
    /// Per output: the window and how far it is slid away
    docks: HashMap<String, Dock>,
    /// Windows it had when started, and since when, for the bounce
    launching: HashMap<String, (usize, Instant)>,
    keys: HashMap<u64, String>, // window -> dock key
    trash: usize,
}
struct Dock {
    win: u32,
    slide: Tween,
    grow: Tween,
    pointer: f32, // on the row at rest
    pressed: Option<(String, f32)>,
    drag: Option<(String, f32, f32, Vec<String>)>, // key, x, y, order of the pins
    menu: bool,
}

fn special(key: &str) -> Option<(&'static str, &'static str)> {
    match key {
        "launchpad" => Some(("Launchpad", "view-app-grid")),
        "settings" => Some(("Settings", "preferences-system")),
        "trash" => Some(("Trash", "user-trash")),
        _ => None,
    }
}
/// Shapes of the plate behind the icons
pub const STYLES: [(&str, &str); 5] = [("float", "Floating"), ("full", "Full width"), ("notch", "Notch"), ("islands", "Islands"), ("tiles", "Tiles")];
pub fn style(a: &App) -> &'static str {
    let own = a.store.str("dock", "style", "float");
    STYLES.iter().find(|s| s.0 == own).map_or("float", |s| s.0)
}
/// Distance to the screen edge; the taskbar of Windows has none.
fn floor(a: &App) -> f32 {
    let style = style(a);
    if style == "notch" || a.store.bool("dock", "attach", style == "full" || matches!(a.theme.style, "fluent" | "windows10")) { 0. } else { a.store.num("dock", "below", 6.).clamp(0., 60.) as f32 }
}
/// Height of the strip that belongs to it: with the space below, and the one kept free above
fn strip(a: &App) -> f32 {
    a.store.num("dock", "iconSize", 50.) as f32 + 19. + floor(a) + a.store.num("dock", "above", 0.).clamp(0., 60.) as f32
}
/// What it takes of a free desktop
pub fn room(a: &App) -> f32 {
    if mode(a) == "hidden" { 0. } else { strip(a) }
}
/// A notch hangs on the edge with hollow corners at its foot.
fn notch(b: R, k: f32, round: f32) -> Option<tiny_skia::Path> {
    let (l, t, e, f) = (b.x, b.y, b.right(), b.bottom());
    let mut p = tiny_skia::PathBuilder::new();
    p.move_to(l - k, f);
    p.quad_to(l, f, l, f - k);
    p.line_to(l, t + round);
    p.quad_to(l, t, l + round, t);
    p.line_to(e - round, t);
    p.quad_to(e, t, e, t + round);
    p.line_to(e, f - k);
    p.quad_to(e, f, e + k, f);
    p.close();
    p.finish()
}
/// The styles in small, for the settings
pub fn miniature(ui: &mut Ui, b: R, style: &str) {
    let ink = ui.th.ink;
    let p = b.inset(6.);
    ui.c.rect(p, 7., ink.a(0.08));
    let (c, n) = (ink.a(0.28), 5);
    let (z, y) = (8., p.bottom() - 15.);
    let x = p.cx() - (n as f32 * (z + 3.) - 3.) / 2.;
    let row = r(x - 4., y - 4., n as f32 * (z + 3.) + 5., z + 8.);
    match style {
        "full" => ui.c.rect(r(p.x, row.y, p.w, p.bottom() - row.y), 3., c),
        "notch" => if let Some(q) = notch(r(row.x, row.y, row.w, p.bottom() - row.y), 5., 5.) { ui.c.path(&q, c) },
        "islands" => for q in [r(row.x - 2., row.y, 36., row.h), r(row.x + 37., row.y, row.w - 35., row.h)] { ui.c.rect(q, 5., c) },
        "tiles" => {}
        _ => ui.c.rect(row, 5., c),
    }
    for i in 0..n {
        let q = r(x + (z + 3.) * i as f32 + if style == "islands" && i > 2 { 2. } else if style == "islands" { -2. } else { 0. }, y, z, z);
        if style == "tiles" {
            ui.c.rect(r(q.x - 1., q.y - 3., z + 2., z + 6.), 3., c);
        }
        ui.c.rect(q.inset(if style == "tiles" { 1. } else { 0. }), 2.5, ui.th.primary);
    }
}
/// How much an icon grows under the pointer
fn peak(a: &App) -> f32 {
    // In the corner of the screen the row would grow out of it.
    let corner = style(a) == "full" && a.store.str("dock", "align", "center") == "left";
    if a.store.bool("dock", "magnify", true) && !a.theme.calm && !corner { a.store.num("dock", "zoom", 1.6) as f32 } else { 1. }
}
/// "covered": hides under windows, "always", or "hidden": only by the shortcut or the edge
fn mode(a: &App) -> &str {
    a.store.str("dock", "show", "covered")
}
pub fn pins(a: &App) -> Vec<String> {
    match a.store.get("dock", "pins").as_array() {
        Some(l) => l.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        None => ["org.gnome.Nautilus", "launchpad", "firefox", "brave-browser", "Alacritty", "discord", "steam", "cachyos-pi", "settings"].map(String::from).to_vec(),
    }
}
pub fn save_pins(a: &mut App, p: Vec<String>) {
    a.set("dock", "pins", json!(p));
}
/// The desktop entry id of a window, so it matches the pins
fn key_of(a: &mut App, w: &niri::Window) -> String {
    match w.app_id.as_str() {
        "macshell" => return if w.title.contains("Settings") { "settings".into() } else { String::new() },
        "" | "org.gnome.NautilusPreviewer" => return String::new(),
        _ => {}
    }
    let k = a.s.apps.lookup(&w.app_id).map_or(w.app_id.clone(), |e| e.id.clone());
    pins(a).into_iter().find(|p| p.eq_ignore_ascii_case(&k) || p.eq_ignore_ascii_case(&w.app_id)).unwrap_or(k)
}
fn windows(a: &App, key: &str) -> Vec<niri::Window> {
    a.s.niri.windows.iter().filter(|w| a.s.dock.keys.get(&w.id).is_some_and(|k| k == key)).cloned().collect()
}
/// Everything on the dock, left to right; "|" is a divider
fn slots(a: &App, pins: &[String]) -> Vec<String> {
    let open = a.store.bool("dock", "running", true);
    let mut run: Vec<String> = a.s.dock.keys.values().filter(|k| open && !k.is_empty() && !pins.contains(k)).cloned().collect();
    run.sort();
    run.dedup();
    let mut v = pins.to_vec();
    if !run.is_empty() {
        v.push("|".into());
        v.extend(run);
    }
    if a.store.bool("dock", "trash", true) {
        v.extend(["|".into(), "trash".into()]);
    }
    v
}
pub fn name_of(a: &mut App, key: &str) -> String {
    special(key).map(|s| s.0.to_string()).or_else(|| a.s.apps.lookup(key).map(|e| e.name.clone())).unwrap_or(key.into())
}

/// Whether a window of the visible workspace reaches into the dock's strip. niri doesn't say
/// where tiled windows are, but they always fill the height.
fn covered(a: &App, out: &str) -> bool {
    let h = a.out(out).h as f64 - (strip(a) + crate::bar::below()) as f64;
    let Some(ws) = a.s.niri.spaces.iter().find(|w| w.output == out && w.active) else { return false };
    a.s.niri.windows.iter().filter(|w| w.workspace == Some(ws.id)).any(|w| w.pos.map_or(!w.floating, |p| p.1 + w.size.1 > h))
}
pub fn niri_changed(a: &mut App, before: &[niri::Window]) {
    let ids = |l: &[niri::Window]| l.iter().map(|w| (w.id, w.app_id.clone(), w.app_id == "macshell" && w.title.contains("Settings"))).collect::<Vec<_>>();
    if ids(before) != ids(&a.s.niri.windows) || a.s.dock.keys.is_empty() {
        a.s.apps.refresh();
        let l = a.s.niri.windows.clone();
        a.s.dock.keys = l.iter().map(|w| (w.id, key_of(a, w))).collect();
        let n: Vec<String> = a.s.dock.launching.iter().filter(|(k, v)| windows(a, k).len() > v.0).map(|k| k.0.clone()).collect();
        for k in n {
            a.s.dock.launching.remove(&k);
        }
    }
    update(a);
}
/// Shows and hides the docks
pub fn update(a: &mut App) {
    let outs = a.outs.clone();
    a.s.dock.docks.retain(|k, _| outs.iter().any(|o| o.name == *k));
    let forced = a.s.dock.forced;
    let mode = mode(a).to_string();
    // Room kept free of windows
    let zone = if mode == "always" { strip(a) as i32 } else if crate::bar::at_bottom() { 0 } else { -1 };
    edges(a, &mode);
    for o in outs {
        let busy = a.s.dock.docks.get(&o.name).is_some_and(|d| d.menu || d.drag.is_some());
        let show = !crate::bar::hidden_on(a, "dock", &o.name) && (forced || busy || a.s.niri.overview || match mode.as_str() { "always" => true, "hidden" => false, _ => !covered(a, &o.name) });
        let open = a.s.dock.docks.get(&o.name).is_some_and(|d| a.is_open(d.win));
        if show && !open {
            a.s.dock.trash = std::fs::read_dir(format!("{}/.local/share/Trash/files", crate::sys::home())).map_or(0, |d| d.count());
            let win = a.open(Spec { layer: if forced { Layer::Overlay } else { Layer::Top }, anchor: Anchor::BOTTOM, size: (600, 175), zone, ..Spec::layer("Dock", &o.name, view) });
            let from = if a.theme.calm { 0. } else { 1. };
            a.s.dock.docks.insert(o.name.clone(), Dock { win, slide: Tween::new(from, 0., 260, Ease::Move), grow: Tween::still(0.), pointer: 0., pressed: None, drag: None, menu: false });
        } else if let (true, Some(d)) = (open, a.s.dock.docks.get_mut(&o.name)) {
            d.slide.go(if show { 0. } else { 1. }, 260, if show { Ease::Move } else { Ease::In });
            let win = d.win;
            if a.win(win).is_some_and(|w| w.spec.zone != zone) {
                a.place(win, |s| s.zone = zone);
            }
        }
    }
    a.redraw("Dock");
}
/// Opens them anew, for when the bar moved
pub fn restart(a: &mut App) {
    let edges: Vec<u32> = a.wins.iter().filter(|w| w.spec.name == "dock-edge").map(|w| w.id).collect();
    for w in a.s.dock.docks.drain().map(|d| d.1.win).chain(edges).collect::<Vec<_>>() {
        a.close(w);
    }
    update(a);
}
/// A line of one pixel at the bottom that brings the dock up, where that is wanted
fn edges(a: &mut App, mode: &str) {
    let want = mode != "always" && a.store.bool("dock", "edge", mode == "hidden");
    let have: Vec<(u32, String)> = a.wins.iter().filter(|w| w.spec.name == "dock-edge").map(|w| (w.id, w.spec.output.clone())).collect();
    if !want {
        return have.iter().for_each(|w| a.close(w.0));
    }
    for o in a.outs.clone() {
        if !have.iter().any(|w| w.1 == o.name) {
            a.open(Spec { layer: Layer::Top, anchor: Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT, size: (0, 1), zone: if crate::bar::at_bottom() { 0 } else { -1 }, ..Spec::layer("dock-edge", &o.name, |_, ui| {
                ui.enter(ui.all(), |a, on| if on && !a.s.dock.forced { force(a, true) });
            }) });
        }
    }
}
pub fn menu_closed(a: &mut App) {
    if a.s.dock.docks.values().any(|d| d.menu) {
        a.s.dock.docks.values_mut().for_each(|d| d.menu = false);
        release(a);
        update(a);
    }
}
/// A forced dock goes away soon after the pointer is off it.
fn release(a: &mut App) {
    let mut t = a.s.dock.timer.take();
    a.cancel(&mut t);
    if a.s.dock.forced {
        let wait = (a.store.num("dock", "leave", 2.5) * 1000.) as u64;
        a.s.dock.timer = Some(a.after(wait, |a| {
            a.s.dock.timer = None;
            let in_use = a.s.dock.docks.values().any(|d| d.grow.to > 0. || d.menu || d.drag.is_some());
            if in_use { release(a) } else { force(a, false) }
        }));
    }
}
fn force(a: &mut App, on: bool) {
    a.s.dock.forced = on;
    // The layer has to change, so a hidden or lower dock is opened again.
    if on {
        for d in a.s.dock.docks.values().map(|d| d.win).collect::<Vec<_>>() {
            a.place(d, |s| s.layer = Layer::Overlay);
        }
        release(a);
    }
    update(a);
}
pub fn ipc(a: &mut App, args: &[&str]) -> crate::ipc::Answer {
    let on = !a.s.dock.forced;
    (args == ["toggle"]).then(|| { force(a, on); String::new() })
}

fn launch(a: &mut App, key: &str) {
    let Some(e) = a.s.apps.by_id(key).or_else(|| a.s.apps.lookup(key)) else { return };
    let n = windows(a, key).len();
    a.s.dock.launching.insert(key.into(), (n, Instant::now()));
    a.launch(&e, None);
}
fn activate(a: &mut App, key: &str) {
    force(a, false);
    let w = windows(a, key);
    match key {
        "trash" => a.niri_spawn(&["nautilus", "trash:///"]),
        "launchpad" => crate::ipc::shell(a, &["spotlight", "toggle"]),
        _ if !w.is_empty() => {
            // Again on the focused app: its next window
            let n = w.iter().position(|w| w.focused).map_or(0, |i| (i + 1) % w.len());
            a.focus_window(w[n].id);
        }
        "settings" => crate::ipc::shell(a, &["settings", "toggle"]),
        _ => launch(a, key),
    }
}
fn menu_for(a: &mut App, key: &str) -> Vec<Item> {
    let k = key.to_string();
    let open = item("Open", move |a| activate(a, &k));
    if key == "trash" {
        let mut v = vec![open];
        if a.s.dock.trash > 0 {
            v.extend([line(), item("Empty Trash…", |a| crate::dialogs::show(a, "trash"))]);
        }
        return v;
    }
    let (wins, name) = (windows(a, key), name_of(a, key));
    let mut v: Vec<Item> = wins.iter().take(10).map(|w| {
        let id = w.id;
        item(if w.title.is_empty() { &name } else { &w.title }, move |a| a.focus_window(id)).check(w.focused)
    }).collect();
    let mut add = |l: Vec<Item>| {
        if !v.is_empty() && !l.is_empty() {
            v.push(line());
        }
        v.extend(l);
    };
    if let (None, Some(e)) = (special(key), a.s.apps.lookup(key)) {
        add(e.actions.iter().take(8).enumerate().map(|(i, x)| {
            let e = e.clone();
            item(&x.name, move |a| a.launch(&e, Some(i)))
        }).collect());
    }
    let (p, k) = (pins(a), key.to_string());
    let pinned = p.contains(&k);
    let p = std::cell::RefCell::new(p);
    add(vec![item(if pinned { "Remove from Dock" } else { "Keep in Dock" }, move |a| {
        if pinned { p.borrow_mut().retain(|x| *x != k) } else { p.borrow_mut().push(k.clone()) }
        let p = p.borrow().clone();
        save_pins(a, p);
    })]);
    add(if wins.is_empty() { vec![open] } else {
        let away = crate::scratch::parked(a);
        let here: Vec<u64> = wins.iter().map(|w| w.id).filter(|w| !away.contains(w)).collect();
        vec![item("Minimize", move |a| here.iter().for_each(|w| crate::scratch::minimize(a, *w))).off(wins.iter().all(|w| away.contains(&w.id))), item("Show All Windows", |a| a.niri("ToggleOverview", json!(null))), item("Quit", move |a| wins.iter().for_each(|w| a.close_window(w.id)))]
    });
    v
}

struct Row {
    x: Vec<f32>,
    w: Vec<f32>,
    k: Vec<f32>,
    left: f32,
    total: f32,
    rest: f32,
}
fn rest_width(key: &str, size: f32) -> f32 {
    if key == "|" { 15. } else { size + GAP }
}
/// Fisheye: each icon grows with its closeness to the pointer, and the row is shifted so that
/// whatever is under the pointer stays under it.
fn arrange(slots: &[String], size: f32, pointer: f32, grow: f32) -> Row {
    let rest: f32 = slots.iter().map(|k| rest_width(k, size)).sum();
    let p = pointer.clamp(0., rest);
    let (mut at, mut sum, mut anchor) = (0., 0., 0.);
    let mut o = Row { x: vec![], w: vec![], k: vec![], left: 0., total: 0., rest };
    for key in slots {
        let w = rest_width(key, size);
        // Counted from the pointer itself, which can be far away on a Dock over the full width
        let d = (at + w / 2. - pointer).abs();
        let k = if key == "|" || d >= REACH { 1. } else { 1. + grow * (std::f32::consts::PI * d / (2. * REACH)).cos().powi(2) };
        if p >= at {
            anchor = sum + ((p - at) / w).min(1.) * w * k;
        }
        o.w.push(w * k);
        o.k.push(k);
        at += w;
        sum += w * k;
    }
    o.left = p - anchor;
    o.total = sum;
    let mut x = o.left;
    for w in &o.w {
        o.x.push(x);
        x += w;
    }
    o
}
fn hit(slots: &[String], size: f32, pointer: f32) -> Option<usize> {
    let mut at = 0.;
    for (i, k) in slots.iter().enumerate() {
        at += rest_width(k, size);
        if pointer < at {
            return (pointer >= 0. && k != "|").then_some(i);
        }
    }
    None
}

fn view(a: &mut App, ui: &mut Ui) {
    let size = a.store.num("dock", "iconSize", 50.) as f32;
    let bar_h = size + PAD * 2. + 5.;
    let floor = floor(a);
    let peak = peak(a);
    let magnify = peak > 1.;
    let out = ui.out.clone();
    let Some(d) = a.s.dock.docks.get(&out) else { return };
    let (slide, grow, pointer, drag, menu_open) = (d.slide, d.grow, d.pointer, d.drag.clone(), d.menu);
    let s = ui.tween(&slide);
    if s >= 1. {
        let id = ui.win;
        a.after(0, move |a| {
            a.close(id);
            a.s.dock.docks.retain(|_, d| d.win != id);
        });
        return ui.input_only(vec![]);
    }
    let amount = ui.tween(&grow);
    let pin = drag.as_ref().map_or_else(|| pins(a), |d| d.3.clone());
    let keys = slots(a, &pin);
    let row = arrange(&keys, size, pointer, (peak - 1.) * amount);
    let style = style(a);
    let screen = a.out(&out).w as f32;
    ui.resize(if style == "full" { screen } else { row.rest + 2. * SIDE }, (size * peak + 75.).max(175.) + floor);
    let origin = match style {
        "full" if a.store.str("dock", "align", "center") == "left" => floor + PAD + 4.,
        "full" => ((ui.w - row.rest) / 2.).round(),
        _ => SIDE,
    };
    let th = ui.th;
    let top = ui.h - floor - bar_h + s * (bar_h + floor + 8.);
    let g = if style == "full" { r(floor, top, ui.w - 2. * floor, bar_h) } else { r(origin + row.left - PAD, top, row.total + PAD * 2., bar_h) };
    let (corner, thick) = (a.store.num("dock", "corner", 20.) as f32, a.store.num("dock", "opacity", 45.) as f32 / 100.);
    let c = if th.kit == Kit::Mac { if th.light { th.bar } else { th.glass } } else { th.base }.a(thick);
    let edge = if th.light && th.kit == Kit::Mac { Col::WHITE.a(0.6) } else { th.edge };
    if thick > 0. && style == "notch" {
        ui.blur(g, corner);
        if let Some(p) = notch(g, corner.clamp(6., 18.), corner.min(bar_h / 2.)) {
            ui.c.path(&p, c);
            ui.c.stroke(&p, th.line, edge);
        }
    } else if thick > 0. {
        let mut plates = vec![];
        match style {
            // One for the apps, one for those that only run, one for the Trash
            "islands" => {
                let mut from = 0;
                for i in 0..=keys.len() {
                    if i == keys.len() || keys[i] == "|" {
                        if i > from {
                            let (l, e) = (row.x[from], row.x[i - 1] + row.w[i - 1]);
                            plates.push(r(origin + l - PAD + 2., g.y, e - l + 2. * PAD - 4., bar_h));
                        }
                        from = i + 1;
                    }
                }
            }
            "tiles" => plates.extend((0..keys.len()).filter(|i| keys[*i] != "|").map(|i| r(origin + row.x[i] + 1., g.y, row.w[i] - 2., bar_h))),
            _ => plates.push(g),
        }
        let flat = style == "full" && floor == 0.;
        for g in plates {
            let corner = if flat { 0. } else { corner.min(g.w / 2.) };
            ui.c.shadow(g, corner, 14., 3., 0.22 * (1. - s));
            ui.blur(g, corner);
            // At the edge the lower corners are cut off.
            let g = if flat { r(g.x - 2., g.y, g.w + 4., g.h + 2.) } else if floor == 0. { r(g.x, g.y, g.w, g.h + corner + 2.) } else { g };
            ui.c.rect(g, corner, c);
            ui.c.border(g, corner, th.line, edge);
        }
    }

    // The pointer area reaches up over grown icons, and down to the screen edge.
    let up = if ui.mouse.is_some() && magnify { (peak - 1.) * size } else { 0. };
    let area = r(g.x, g.y - up, g.w, ui.h - g.y + up);
    ui.input_only(if slide.to > 0. { vec![] } else { vec![area] });
    let o = out.clone();
    ui.enter(area, move |a, on| {
        if let Some(d) = a.s.dock.docks.get_mut(&o) {
            d.grow.go(if on && !d.menu { 1. } else { 0. }, 140, Ease::Out);
        }
        if !on { release(a) }
        a.redraw("Dock");
    });
    let o = out.clone();
    ui.on(area, move |a, e| pointer_event(a, &o, e, origin, size));

    let hovered = if ui.mouse.is_some_and(|m| area.has(m)) && drag.is_none() && !menu_open { hit(&keys, size, pointer) } else { None };
    let focus = a.focused_window().and_then(|w| a.s.dock.keys.get(&w.id).cloned());
    let out_of = drag.as_ref().is_some_and(|d| d.2 < -70.);
    let round = match a.store.str("dock", "icons", "theme") { "circle" => true, "plain" => false, _ => matches!(th.style, "material" | "android17" | "chromeos") };
    let (set, tint) = (a.store.str("dock", "icons", "theme").to_string(), Tint::named(a.store.str("dock", "tint", "text")));
    let plates = match a.store.str("dock", "hover", "theme") { "plate" => true, "none" => false, _ => matches!(th.kit, Kit::Fluent | Kit::Gnome | Kit::Omarchy) };
    let mut label = None;
    for (i, key) in keys.iter().enumerate() {
        let (x, w) = (origin + row.x[i], row.w[i]);
        if key == "|" {
            if matches!(style, "islands" | "tiles") {
                continue;
            }
            ui.c.rect(r(x + w / 2. - 0.5, g.y + (bar_h - size) / 2. + 2., 1., size - 4.), 0., th.ink.a(0.28));
            continue;
        }
        let z = size * row.k[i];
        let mut b = r(x + (w - z) / 2., g.y + PAD + size - z, z, z);
        let dragged = drag.as_ref().filter(|d| d.0 == *key);
        if let Some(d) = dragged {
            (b.x, b.y) = (origin + d.1 - z / 2., (g.y + d.2 - z / 2.).min(g.y + PAD).max(0.));
        } else if let Some((_, since)) = a.s.dock.launching.get(key) {
            let t = since.elapsed().as_secs_f32();
            if t < 9. && !th.calm && a.store.bool("dock", "bounce", true) {
                let p = (t / 0.56).fract() * 2. - 1.;
                b.y -= 26. * (1. - p * p);
                ui.again();
            }
        }
        let icon = if key == "trash" && a.s.dock.trash > 0 { "user-trash-full".into() } else { special(key).map_or_else(|| a.s.apps.icon(key), |s| s.1.into()) };
        let op = if dragged.is_some() && out_of { 0.5 } else { 1. };
        // Exact at rest; grown icons are shrunk from one large copy.
        let px = if amount == 0. && drag.is_none() { (z * ui.c.s).round() } else { (size * 2. * ui.c.s).round() } as u32;
        let img = ui.g.icons.get(&icon, px, th.light).or_else(|| ui.g.icons.get("application-x-executable", px, th.light));
        if plates && dragged.is_none() {
            let k = ui.anim(r(x, g.y, w, bar_h), hovered == Some(i), 120).max(if focus.as_ref() == Some(key) { 0.6 } else { 0. });
            ui.c.rect(r(x + 1., g.y + 3., w - 2., bar_h - 6.), 8., th.ink.a(0.14 * k));
        }
        if round {
            // As Android shows icons that have no shape of their own
            let plate = b.inset(z * 0.02);
            ui.c.rect(plate, plate.w / 2., if th.light { Col::WHITE } else { th.base.mix(th.ink, 0.17) }.a(op));
        }
        if set == "nerd" || set == "mono" {
            ui.app_icon(b.inset(z * 0.04), if crate::nerd::app(key).is_some() { key } else { &icon }, px, &set, tint, op);
        } else if let Some(img) = img {
            if round {
                let b = b.inset(z * 0.04);
                ui.c.image(&img, b, b.w / 2., op);
            } else {
                ui.c.image(&img, b, 0., op);
            }
        }
        if ui.down.is_some() && hovered == Some(i) {
            ui.c.rect(b.inset(z * 0.06), z * 0.2, Col::BLACK.a(0.3));
        }
        if dragged.is_none() && a.s.dock.keys.values().any(|k| k == key) {
            let here = focus.as_ref() == Some(key);
            let long = match a.store.str("dock", "mark", "dot") { "none" => 0., "line" => if here { 18. } else { 8. }, _ => 4. };
            let c = if long > 4. && here { th.primary } else { th.ink.a(if here { 1. } else { 0.6 }) };
            ui.c.rect(r(x + w / 2. - long / 2., g.y + bar_h - if long > 4. { 5. } else { 8. }, long, if long > 4. { 3. } else { 4. }), 2., c);
        }
        if hovered == Some(i) && a.store.bool("dock", "names", true) && (amount > 0.6 || !magnify) {
            label = Some((name_of(a, key), x + w / 2., g.y + PAD + size - z - 40.));
        } else if dragged.is_some() && out_of {
            label = Some(("Remove".into(), b.cx(), b.y - 32.));
        }
    }
    if let Some((t, cx, y)) = label {
        let w = ui.width(&t, font(13.).medium()) + 24.;
        let b = r((cx - w / 2.).clamp(2., ui.w - w - 2.), y.max(2.), w, 27.);
        let c = th.raised;
        ui.c.shadow(b, 9., 8., 2., 0.3);
        let mut p = tiny_skia::PathBuilder::new();
        p.move_to(cx - 7., b.bottom() - 0.5);
        p.line_to(cx + 7., b.bottom() - 0.5);
        p.line_to(cx, b.bottom() + 6.);
        p.close();
        // Only the Dock of macOS points at the icon.
        if th.kit == Kit::Mac {
            ui.c.path(&p.finish().unwrap(), c);
        }
        ui.c.rect(b, 9., c);
        if th.kit != Kit::Mac {
            ui.c.border(b, 9., th.line, th.edge);
        }
        ui.text(b, &t, font(13.).medium(), Al::Center);
    }
}

fn pointer_event(a: &mut App, out: &str, e: Ev, origin: f32, size: f32) {
    let pin = pins(a);
    let keys = slots(a, &pin);
    let h = a.wins.iter().find(|w| w.id == e.win).map_or(175., |w| w.h as f32);
    let bottom = floor(a);
    let Some(d) = a.s.dock.docks.get_mut(out) else { return };
    let x = e.x - origin; // the arrangement keeps the point under the pointer in place
    let at = |p: f32| hit(&keys, size, p).map(|i| keys[i].clone());
    match e.what {
        What::Move => d.pointer = x,
        What::Press(n) => {
            d.pointer = x;
            d.pressed = at(x).map(|k| (k, e.x));
            if let (3, Some(i)) = (n, hit(&keys, size, x)) {
                let row = arrange(&keys, size, x, 0.);
                let cx = origin + row.x[i] + row.w[i] / 2.;
                (d.menu, d.pressed) = (true, None);
                d.grow.go(0., 140, Ease::Out);
                let items = menu_for(a, &keys[i]);
                let w = a.wins.iter().find(|w| w.id == e.win).map_or(0., |w| w.w as f32);
                let left = (a.out(out).w as f32 - w) / 2.;
                menu::open(a, "dock", out, At::Above(left + cx, size + 19. + floor(a) + 8. + crate::bar::below()), items);
                if let Some(d) = a.s.dock.docks.get_mut(out) {
                    d.menu = true;
                }
            }
        }
        What::Drag => {
            let y = e.y - (h - bottom - (size + 19.));
            if let (None, Some((k, from))) = (&d.drag, &d.pressed) {
                if pin.contains(k) && (e.x - from).abs() > 10. {
                    d.drag = Some((k.clone(), x, y, pin.clone()));
                    d.grow = Tween::still(0.);
                }
            }
            if let Some((k, dx, dy, order)) = &mut d.drag {
                (*dx, *dy) = (x, y);
                let to = ((x / (size + GAP)).floor().max(0.) as usize).min(order.len() - 1);
                order.retain(|o| o != k);
                order.insert(to, k.clone());
            } else {
                return;
            }
        }
        What::Release(n, _) => {
            if let Some((k, _, y, mut order)) = d.drag.take() {
                d.pressed = None;
                if y < -70. {
                    order.retain(|o| *o != k);
                }
                save_pins(a, order);
            } else if let Some((k, _)) = d.pressed.take() {
                if at(x) == Some(k.clone()) {
                    match n {
                        1 => activate(a, &k),
                        2 if special(&k).is_none() => match a.store.str("dock", "middle", "new") {
                            "close" => windows(a, &k).iter().for_each(|w| a.close_window(w.id)),
                            _ => launch(a, &k),
                        },
                        2 => activate(a, &k),
                        _ => {}
                    }
                }
            }
        }
        _ => return,
    }
    a.redraw("Dock");
}
