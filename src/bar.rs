//! The menu bar, with items at its left, in the middle and at its right
use crate::{app::{App, Spec}, gfx::*, menu, menus, ui::*};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, shell::wlr_layer::{Anchor, Layer}};

/// As it is without settings; draw with `height()`
pub const HEIGHT: f32 = 34.;
thread_local! {
    static NOW: std::cell::Cell<f32> = const { std::cell::Cell::new(HEIGHT) };
    /// At the bottom of the screen, and the free space around it
    static AT: std::cell::Cell<(bool, f32)> = const { std::cell::Cell::new((false, 0.)) };
}
/// How high the bar is: `bar.height` in the settings
pub fn height() -> f32 {
    NOW.get()
}
pub fn at_bottom() -> bool {
    AT.get().0
}
/// The room it takes at the bottom of the screen
pub fn below() -> f32 {
    if at_bottom() { AT.get().1 + height() } else { 0. }
}
/// Where a popup hangs on the bar: its left edge at `x`, `gap` away, with `pad` for the shadow
pub fn hang(x: f32, gap: f32, pad: f32) -> (Anchor, (i32, i32, i32, i32)) {
    let (bottom, margin) = AT.get();
    let (d, x) = ((margin + height() + gap - pad) as i32, (x - pad) as i32);
    if bottom { (Anchor::BOTTOM | Anchor::LEFT, (0, 0, d, x)) } else { (Anchor::TOP | Anchor::LEFT, (d, 0, 0, x)) }
}
fn floats(a: &App) -> bool {
    a.store.str("bar", "style", "full") != "full"
}
/// How large the app icons in it are
pub fn icon_size(a: &App) -> f32 {
    a.store.num("bar", "iconSize", 17.) as f32
}
#[derive(Default)]
pub struct State {
    pub clock: String,
    timer: Option<RegistrationToken>,
    minute: i64,
    /// Where the titles of the app's menus are, per output
    pub titles: std::collections::HashMap<String, Vec<f32>>,
    pub logo: std::collections::HashMap<String, f32>,
}

/// A time by strftime, e.g. "%H:%M"
pub fn time(format: &str, at: Option<i64>) -> String {
    unsafe {
        let t = at.unwrap_or_else(|| libc::time(std::ptr::null_mut()));
        let mut tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        let (f, mut out) = (std::ffi::CString::new(format).unwrap(), [0u8; 128]);
        let n = libc::strftime(out.as_mut_ptr().cast(), 128, f.as_ptr(), &tm);
        String::from_utf8_lossy(&out[..n]).into()
    }
}
pub fn start(a: &mut App) {
    // Wi-Fi and Bluetooth were part of the Control Center item; a saved bar gets them once.
    if !a.store.bool("bar", "split", false) {
        let have = items(a);
        if a.store.get("bar", "items").is_array() && have.iter().any(|i| i == "control") {
            let mut l = zone(a, "items");
            if let Some(at) = l.iter().position(|i| i == "control") {
                let new = ["wifi", "bluetooth"].into_iter().filter(|n| !have.iter().any(|h| h == n)).map(String::from);
                l.splice(at..at, new);
                a.set("bar", "items", serde_json::json!(l));
            }
        }
        a.set("bar", "split", true.into());
    }
    changed(a);
}
/// The settings of the bar or the clock changed.
pub fn changed(a: &mut App) {
    let h = a.store.num("bar", "height", HEIGHT as f64).clamp(26., 48.) as f32;
    let at = (a.store.str("bar", "position", "top") == "bottom", if floats(a) { a.store.num("bar", "margin", 6.) as f32 } else { 0. });
    let old = AT.replace(at);
    let moved = h != NOW.replace(h) || at != old;
    let bars: Vec<u32> = a.wins.iter().filter(|w| w.spec.name == "bar").map(|w| w.id).collect();
    if at.0 != old.0 && !bars.is_empty() {
        // The bar first, so it is the one at the edge when the Dock is there too
        a.close_popup();
        bars.into_iter().for_each(|w| a.close(w));
        outputs_changed(a);
        crate::dock::restart(a);
    } else if moved {
        for w in bars {
            let n = spec("");
            a.place(w, |s| (s.size, s.zone, s.margin) = (n.size, n.zone, n.margin));
        }
    }
    let mut t = a.s.bar.timer.take();
    a.cancel(&mut t);
    tick(a);
}
fn spec(out: &str) -> Spec {
    let (bottom, m) = AT.get();
    let (edge, margin) = if bottom { (Anchor::BOTTOM, (0, 0, m as i32, 0)) } else { (Anchor::TOP, (m as i32, 0, 0, 0)) };
    Spec { layer: Layer::Top, anchor: edge | Anchor::LEFT | Anchor::RIGHT, size: (0, height() as u32), zone: height() as i32, margin, ..Spec::layer("bar", out, view) }
}
fn tick(a: &mut App) {
    let seconds = seconds(a);
    let format = match (a.store.bool("clock", "hours24", true), seconds) {
        (true, false) => "%H:%M",
        (true, true) => "%H:%M:%S",
        (false, false) => "%-I:%M %p",
        _ => "%-I:%M:%S %p",
    };
    let day = match a.store.str("clock", "date", "full") { "none" => "", "day" => "%a  ", _ => "%a %-d %b  " };
    let own = a.store.str("clock", "format", "");
    let now = if own.is_empty() { time(&format!("{day}{format}"), None) } else { time(own, None) };
    if now != a.s.bar.clock {
        a.s.bar.clock = now;
        a.redraw("bar");
    }
    let minute = crate::wallpaper::unix_now() / 60;
    if minute != std::mem::replace(&mut a.s.bar.minute, minute) {
        a.redraw("lock");
        crate::settings::minute(a);
    }
    // Right after the next full minute. After sleep it is late by up to a minute, so the
    // lock screen and the center call `refresh_clock`.
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let step = if seconds { 1000 } else { 60_000 };
    a.s.bar.timer = Some(a.after(step - s % step + 20, |a| {
        a.s.bar.timer = None;
        tick(a);
    }));
}
pub fn outputs_changed(a: &mut App) {
    let open: Vec<String> = a.wins.iter().filter(|w| w.spec.name == "bar").map(|w| w.spec.output.clone()).collect();
    for o in a.outs.clone() {
        if !open.contains(&o.name) {
            a.open(spec(&o.name));
        }
    }
    if a.s.sys.awake {
        a.inhibit_idle(true);
    }
}

/// Does the clock change every second?
fn seconds(a: &App) -> bool {
    let own = a.store.str("clock", "format", "");
    if own.is_empty() { a.store.bool("clock", "seconds", false) } else { ["%S", "%T", "%r", "%c", "%X", "%s"].iter().any(|f| own.contains(f)) }
}
/// The highlight all items share; `f` gets the button, on press. True while hovered.
pub fn button(ui: &mut Ui, x: f32, w: f32, active: bool, f: impl Fn(&mut App, u8) + 'static) -> bool {
    let b = r(x, 0., w, height()).mid(w, 26.);
    // The whole height is the target, so the screen edge works.
    let over = ui.press(r(x, 0., w, height()), f);
    let (hot, on) = (ui.anim(b, over, 140), ui.anim(r(b.x, -1., b.w, 1.), active, 140));
    let c = ui.th.ink.a((0.1 * hot).max(0.22 * on));
    let round = match ui.th.kit { Kit::Material => 13., Kit::Omarchy => 0., _ => 6. };
    ui.c.rect(b, round, c);
    over
}
/// While a menu of the bar is open, moving onto another title opens that one.
fn slide(ui: &mut Ui, x: f32, w: f32, f: impl Fn(&mut App) + 'static) {
    ui.enter(r(x, 0., w, height()), move |a, on| {
        let o = &a.s.menu.owner;
        if on && (o == "logo" || o.starts_with("app:")) && a.popup() == "GlobalMenu" {
            f(a);
        }
    });
}

fn view(a: &mut App, ui: &mut Ui) {
    let th = ui.th;
    let color = a.store.str("bar", "color", "theme").to_string();
    let bg = match color.as_str() { "accent" => th.primary, "black" => Col::BLACK, _ => th.bar };
    let opacity = a.store.num("bar", "opacity", 43.) as f32 / 100.;
    let chosen = match a.store.str("bar", "ink", "auto") { "light" => Some(Col::WHITE), "dark" => Some(Col::hex(0x1d1d1f)), _ => None };
    // A thin tint hardly shows: then the wallpaper decides.
    let solid = opacity >= 0.5;
    let own = match color.as_str() { "accent" if solid => Some(th.on), "black" if solid => Some(Col::WHITE), _ => None };
    let out = ui.out.clone();
    let wide = ui.w;
    let inked = move |a: &App, x: f32| {
        let auto = || {
            let under = crate::wallpaper::behind(a, &out, x, wide, at_bottom()).filter(|_| !solid)?;
            let seen = under + (bg.brightness() - under) * opacity;
            Some(if seen > 0.55 { Col::hex(0x1d1d1f) } else { Col::WHITE })
        };
        let mut t = th;
        t.ink = chosen.or(own).or_else(auto).unwrap_or(th.ink);
        // Items pick their own colours by these.
        t.light = t.ink.brightness() < 0.5;
        if color == "accent" && solid {
            (t.primary, t.on) = (t.ink, bg);
        }
        t
    };
    let bg = bg.a(opacity);
    let style = a.store.str("bar", "style", "full").to_string();
    let gap = a.store.num("bar", "gap", 6.) as f32;
    let side = if style == "full" { 8. } else { 8. + a.store.num("bar", "margin", 6.) as f32 };

    // How wide everything is, and from that where it goes
    let mut zones = vec![];
    for z in ZONES {
        let mut l = vec![];
        for id in zone(a, z) {
            let n = ui.hits.len();
            ui.c.mute = true;
            let w = ui.w - one(a, ui, ui.w, &id);
            ui.c.mute = false;
            ui.hits.truncate(n);
            // Items without anything to show take no gap either.
            if w > 0. {
                l.push((id, w));
            }
        }
        let total = l.iter().map(|i| i.1 + gap).sum::<f32>() - if l.is_empty() { 0. } else { gap };
        zones.push((l, total));
    }
    let [left, center, right] = [zones[0].1, zones[1].1, zones[2].1];
    // The middle makes way for the sides.
    let mid = ((ui.w - center) / 2.).min(ui.w - side - right - 20. - center).max(side + left + 20.);
    let starts = [side, mid, ui.w - side - right];

    let corner = a.store.num("bar", "corner", 12.) as f32;
    let mut plates = vec![];
    match style.as_str() {
        "floating" => plates.push(r(side - 8., 0., ui.w - 2. * (side - 8.), ui.h)),
        "islands" => plates.extend(zones.iter().zip(starts).filter(|z| z.0.1 > 0.).map(|(z, x)| r(x - 6., 0., z.1 + 12., ui.h))),
        "pills" => for ((l, _), mut x) in zones.iter().zip(starts) {
            for (_, w) in l {
                plates.push(r(x - 2., 0., w + 4., ui.h));
                x += w + gap;
            }
        },
        _ => {
            ui.blur(ui.all(), 0.);
            ui.c.rect(ui.all(), 0., bg);
        }
    }
    for p in &plates {
        if bg.3 > 0. {
            ui.blur(*p, corner);
            ui.c.rect(*p, corner, bg);
            ui.c.border(*p, corner, th.line, th.edge);
        }
    }
    if style != "full" {
        ui.input_only(plates);
    }
    for ((l, _), mut x) in zones.into_iter().zip(starts) {
        for (id, w) in l {
            ui.th = inked(a, x + w / 2.);
            one(a, ui, x + w, &id);
            x += w + gap;
        }
    }
}
/// Draws one item that ends at `right`; returns where it starts.
fn one(a: &mut App, ui: &mut Ui, right: f32, id: &str) -> f32 {
    match id {
        "logo" => logo_item(a, ui, right),
        "menus" => app_menus(a, ui, right),
        "spaces" => crate::spaces::bar_item(a, ui, right),
        "tray" => crate::tray::bar_item(a, ui, right),
        "ai" => crate::ai::bar_item(a, ui, right),
        "battery" => crate::battery::bar_item(a, ui, right),
        "stats" => crate::stats::bar_item(a, ui, right),
        "wifi" => crate::control::wifi_item(a, ui, right),
        "bluetooth" => crate::control::bluetooth_item(a, ui, right),
        "control" => crate::control::bar_item(a, ui, right),
        "clock" => clock(a, ui, right),
        _ => match (id.strip_prefix("plugin:"), id.strip_prefix("sys:")) {
            (Some(p), _) => crate::plugins::bar_item(a, ui, right, p),
            (_, Some(p)) => crate::extras::bar_item(a, ui, right, p),
            _ => right,
        },
    }
}
fn logo_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let (out, x) = (ui.out.clone(), right - 30.);
    a.s.bar.logo.insert(out.clone(), x);
    let on = menu::is_open(a, "logo");
    let o = out.clone();
    button(ui, x, 30., on, move |a, n| match (n, menu::is_open(a, "logo")) {
        (3, _) => crate::ipc::shell(a, &["spotlight", "toggle"]),
        (_, true) => a.close_popup(),
        _ => menus::open_logo(a, &o),
    });
    slide(ui, x, 30., move |a| if !menu::is_open(a, "logo") { menus::open_logo(a, &out) });
    let px = (20. * ui.c.s) as u32;
    let b = r(x + 5., ((height() - 20.) / 2.).round(), 20., 20.);
    let glyph = match a.store.str("bar", "logo", "logo") { "search" => "search", "apps" => "apps", "menu" => "menu", "power" => "power_settings_new", _ => "" };
    if !glyph.is_empty() {
        ui.glyph(b, glyph, 19., ui.th.ink);
    } else if let Some(p) = logo(px, ui.th.ink.brightness() < 0.5) {
        ui.c.image(&p, b, 0., 1.);
    }
    x
}
fn app_menus(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let out = ui.out.clone();
    let mut titles = menus::titles(a, &out);
    titles.truncate(match a.store.str("bar", "menus", "all") { "none" => 0, "name" => 1, _ => 99 });
    let f = |i: usize| if i == 0 { font(13.).bold() } else { font(13.).medium() };
    let widths: Vec<f32> = titles.iter().enumerate().map(|(i, t)| ui.width(t, f(i)).min(180.)).collect();
    let left = right - widths.iter().map(|w| w + 18.).sum::<f32>();
    let (mut x, mut at) = (left, vec![]);
    for (i, (t, tw)) in titles.iter().zip(widths).enumerate() {
        let owner = format!("app:{i}:{out}");
        let on = menu::is_open(a, &owner);
        let (o, own) = (out.clone(), owner.clone());
        button(ui, x, tw + 18., on, move |a, _| if menu::is_open(a, &own) { a.close_popup() } else { menus::open_app(a, &o, i) });
        let o = out.clone();
        slide(ui, x, tw + 18., move |a| if !menu::is_open(a, &owner) { menus::open_app(a, &o, i) });
        ui.text(r(x + 9., 0., tw + 1., height()), t, f(i), Al::Left);
        at.push(x);
        x += tw + 18.;
    }
    a.s.bar.titles.insert(out, at);
    left
}

/// The plugins the bar starts with: id, name, glyph, what it does. `plugins::all` has every one.
pub const ITEMS: [(&str, &str, &str, &str); 11] = [
    ("logo", "Logo Menu", "apps", "Settings, updates and power"),
    ("menus", "App Menus", "menu", "Name and menus of the active app"),
    ("stats", "System Monitor", "monitoring", "Processor, memory and more; click for details"),
    ("spaces", "Workspaces", "select_window", "Click or scroll to change workspace"),
    ("tray", "App Icons", "widgets", "Apps that run in the background"),
    ("ai", "AI Usage", "auto_awesome", "Limits of Claude, Copilot and OpenCode"),
    ("battery", "Battery", "battery_full", "Charge and power mode"),
    ("wifi", "Wi-Fi", "wifi", "Networks; click to choose one"),
    ("bluetooth", "Bluetooth", "bluetooth", "Devices; click to connect"),
    ("control", "Control Center", "toggle_on", "Wi-Fi, sound, brightness and other switches"),
    ("clock", "Clock", "schedule", "Date and time; click for notifications"),
];
/// Left, middle and right: lists of ids in the settings, `bar.items` being the right one.
/// Plugins are "plugin:NAME", built-in ones "sys:NAME".
pub const ZONES: [&str; 3] = ["left", "center", "items"];
pub fn zone(a: &App, zone: &str) -> Vec<String> {
    match a.store.get("bar", zone).as_array() {
        Some(l) => l.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        None => ITEMS.iter().enumerate().filter(|(i, _)| match zone { "left" => *i < 2, "center" => false, _ => *i >= 2 }).map(|(_, i)| i.0.to_string()).collect(),
    }
}
/// All ids in the bar
pub fn items(a: &App) -> Vec<String> {
    ZONES.iter().flat_map(|z| zone(a, z)).collect()
}
/// Moves an item to a zone, or out of the bar. One that is there already keeps its place.
pub fn put(a: &mut App, id: &str, to: Option<&str>) {
    for z in ZONES {
        let mut l = zone(a, z);
        let there = l.iter().any(|i| i == id);
        if there == (to == Some(z)) {
            continue;
        }
        l.retain(|i| i != id);
        if to == Some(z) {
            // Towards the middle of the screen; the logo belongs in the corner
            let at = if z == "items" || id == "logo" { 0 } else { l.len() };
            l.insert(at, id.into());
        }
        a.set("bar", z, serde_json::json!(l));
    }
}
fn clock(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let f = font(13.).medium();
    let text = a.s.bar.clock.clone();
    // Digits differ in width; the bar should not twitch every second.
    let widest = if seconds(a) { text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect() } else { text.clone() };
    let w = ui.width(&widest, f) + 16.;
    let on = a.popup() == "notifications";
    button(ui, right - w, w, on, |a, _| crate::ipc::shell(a, &["notifications", "toggle"]));
    ui.text(r(right - w + 8., 0., w, height()), &text, f, Al::Left);
    right - w
}

const LOGO: &[u8] = include_bytes!("../assets/logo.svg"); // black
pub fn logo(px: u32, light: bool) -> Option<Img> {
    thread_local!(static L: std::cell::RefCell<Option<(u32, bool, Img)>> = const { std::cell::RefCell::new(None) });
    L.with(|l| {
        if let Some((p, li, i)) = &*l.borrow() {
            if (*p, *li) == (px, light) {
                return Some(i.clone());
            }
        }
        let mut p = svg(LOGO, px, px)?;
        if !light {
            p.data_mut().chunks_exact_mut(4).for_each(|c| (c[0], c[1], c[2]) = (c[3], c[3], c[3]));
        }
        let i: Img = std::rc::Rc::new(p);
        *l.borrow_mut() = Some((px, light, i.clone()));
        Some(i)
    })
}
