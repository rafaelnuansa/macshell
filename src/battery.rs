//! The battery: its bar item in several styles, its menu, power modes and the charge limit
use crate::{app::App, bar, dbus, gfx::*, menu::{self, At, info, item, line}, ui::*};
use serde_json::json;
use std::{collections::HashMap, path::PathBuf};
use tiny_skia::{BlendMode, Color, FillRule, GradientStop, LinearGradient, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Point, SpreadMode, Transform};
use zbus::{blocking::Connection, zvariant::OwnedValue};

#[derive(Default, Clone, PartialEq, Debug)]
pub struct State {
    pub present: bool,
    pub level: u8,
    pub charging: bool,
    pub plugged: bool,
    /// Seconds, 0 when unknown
    pub to_empty: i64,
    pub to_full: i64,
    /// "power-saver", "balanced" or "performance"; empty without power-profiles-daemon
    pub profile: String,
    pub profiles: Vec<String>,
    /// Percent of the capacity it had when new, and charge cycles
    pub health: Option<u8>,
    pub cycles: Option<u32>,
    /// What the firmware stops at; None when it can't
    pub limit: Option<u8>,
    /// Charging past the limit until it is full or unplugged
    pub once: bool,
}

const UPOWER: &str = "org.freedesktop.UPower";
const PROFILES: &str = "org.freedesktop.UPower.PowerProfiles";
const PROFILES_PATH: &str = "/org/freedesktop/UPower/PowerProfiles";

fn all(c: &Connection, dest: &str, path: &str, face: &str) -> HashMap<String, OwnedValue> {
    c.call_method(Some(dest), path, Some("org.freedesktop.DBus.Properties"), "GetAll", &(face,)).ok().and_then(|m| m.body().deserialize().ok()).unwrap_or_default()
}
fn read(c: &Connection) -> State {
    let d = all(c, UPOWER, "/org/freedesktop/UPower/devices/DisplayDevice", "org.freedesktop.UPower.Device");
    let u = all(c, UPOWER, "/org/freedesktop/UPower", UPOWER);
    let p = all(c, PROFILES, PROFILES_PATH, PROFILES);
    let int = |k: &str| d.get(k).and_then(|v| i64::try_from(v).ok()).unwrap_or(0);
    let state = d.get("State").and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
    let list: Vec<HashMap<String, OwnedValue>> = p.get("Profiles").and_then(|v| v.try_clone().ok()).and_then(|v| v.try_into().ok()).unwrap_or_default();
    State {
        present: d.get("IsPresent").and_then(|v| bool::try_from(v).ok()).unwrap_or(false) && d.get("Type").and_then(|v| u32::try_from(v).ok()) == Some(2),
        level: d.get("Percentage").and_then(|v| f64::try_from(v).ok()).unwrap_or(0.).round() as u8,
        charging: state == 1,
        plugged: !u.get("OnBattery").and_then(|v| bool::try_from(v).ok()).unwrap_or(false),
        to_empty: int("TimeToEmpty"),
        to_full: int("TimeToFull"),
        profile: p.get("ActiveProfile").and_then(|v| <&str>::try_from(v).ok()).unwrap_or("").into(),
        profiles: list.iter().filter_map(|m| <&str>::try_from(m.get("Profile")?).ok().map(String::from)).collect(),
        ..State::default()
    }
}
/// "57", "57+" (charging) or "57=" (plugged in) in MACSHELL_BATTERY, to see any state in a test
#[cfg(debug_assertions)]
fn faked(s: State) -> State {
    let Ok(f) = std::env::var("MACSHELL_BATTERY") else { return s };
    State { present: true, level: f.trim_end_matches(['+', '=']).parse().unwrap_or(50), charging: f.ends_with('+'), plugged: f.ends_with(['+', '=']), to_empty: 7620, to_full: 2700, ..s }
}
#[cfg(not(debug_assertions))]
fn faked(s: State) -> State {
    s
}

pub fn start(a: &mut App) {
    let num = |f: &str| supply(f).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| t.trim().parse::<f64>().ok());
    let part = |x: &str| Some((num(&format!("{x}_full"))? / num(&format!("{x}_full_design"))? * 100.).round().min(100.) as u8);
    let s = &mut a.s.battery;
    s.health = part("energy").or_else(|| part("charge"));
    s.cycles = num("cycle_count").filter(|n| *n > 0.).map(|n| n as u32);
    s.limit = read_limit();
    if s.limit.is_some() && a.store.bool("battery", "limitOn", false) {
        apply_limit(a);
    }
    let Some(c) = a.s.dbus.system.clone() else { return };
    let tx = a.tx.clone();
    let conn = c.clone();
    std::thread::spawn(move || {
        let s = read(&conn);
        tx.send(|a| update(a, s));
    });
    // Covers UPower and the power profiles
    let conn = c.clone();
    dbus::watch(&c, &a.tx, "type='signal',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',path_namespace='/org/freedesktop/UPower'", move |tx, _| {
        let s = read(&conn);
        tx.send(|a| update(a, s))
    });
}
fn update(a: &mut App, s: State) {
    let old = a.s.battery.clone();
    let mut new = State { health: old.health, cycles: old.cycles, limit: old.limit, once: old.once, ..faked(s) };
    if new.once && ((old.plugged && !new.plugged) || (new.plugged && new.level >= 100)) {
        new.once = false;
    }
    if new == old {
        return;
    }
    let again = old.once && !new.once;
    a.s.battery = new;
    if again {
        apply_limit(a);
    }
    if old.plugged != a.s.battery.plugged {
        saver_changed(a);
    }
    a.redraw("bar");
    crate::desktop::redraw(a, &["battery"]);
    a.redraw("settings");
    a.redraw("control");
}

/// What only looks nice rests now
pub fn saving(a: &App) -> bool {
    a.s.battery.present && !a.s.battery.plugged && a.store.bool("battery", "saver", false)
}
pub fn saver_changed(a: &mut App) {
    crate::wave::update(a);
    crate::desktop::wake(a);
}

// ---- power modes and charge limit
pub const MODES: [(&str, &str); 3] = [("power-saver", "Low Power"), ("balanced", "Automatic"), ("performance", "High Power")];
pub fn set_profile(a: &mut App, name: &str) {
    let (Some(c), name) = (a.s.dbus.system.clone(), name.to_string()) else { return };
    std::thread::spawn(move || {
        let v = zbus::zvariant::Value::from(name.as_str());
        if let Err(e) = c.call_method(Some(PROFILES), PROFILES_PATH, Some("org.freedesktop.DBus.Properties"), "Set", &(PROFILES, "ActiveProfile", v)) {
            eprintln!("power profile: {e}");
        }
    });
}
fn supply(file: &str) -> Option<PathBuf> {
    let mut l: Vec<PathBuf> = std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("BAT")).map(|e| e.path().join(file)).filter(|p| p.exists()).collect();
    l.sort();
    l.into_iter().next()
}
fn limit_file() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Ok(p) = std::env::var("MACSHELL_THRESHOLD") {
        return Some(p.into());
    }
    supply("charge_control_end_threshold")
}
fn read_limit() -> Option<u8> {
    std::fs::read_to_string(limit_file()?).ok()?.trim().parse().ok()
}
/// The limit chosen in the settings
pub fn wanted(a: &App) -> u8 {
    a.store.num("battery", "limit", 80.).clamp(50., 100.) as u8
}
fn apply_limit(a: &mut App) {
    let to = if a.store.bool("battery", "limitOn", false) && !a.s.battery.once { wanted(a) } else { 100 };
    let Some(f) = limit_file() else { return };
    a.s.battery.limit = Some(to);
    a.bg(move || {
        if let Err(e) = std::fs::write(&f, to.to_string()) {
            eprintln!("{}: {e}", f.display());
        }
        // Some firmware rounds to steps of its own.
        read_limit()
    }, |a, l| {
        a.s.battery.limit = l;
        a.redraw("settings");
    });
}
pub fn set_limit(a: &mut App, on: bool, percent: u8) {
    a.s.battery.once = false;
    a.set("battery", "limit", percent.into());
    a.set("battery", "limitOn", on.into());
    apply_limit(a);
}
pub fn charge_full(a: &mut App, on: bool) {
    a.s.battery.once = on;
    apply_limit(a);
    a.redraw_all();
}

fn duration(s: i64) -> String {
    let m = (s + 30) / 60;
    if m >= 60 { format!("{}h {}m", m / 60, m % 60) } else { format!("{m}m") }
}
/// "1h 5m remaining", or empty
pub fn estimate(s: &State) -> String {
    match s {
        s if s.charging && s.to_full > 0 => duration(s.to_full) + " until full",
        s if !s.plugged && s.to_empty > 0 => duration(s.to_empty) + " remaining",
        s if s.plugged && s.level > 97 => "Fully charged".into(),
        s if s.plugged && !s.charging && s.limit.is_some_and(|l| l < 100 && s.level + 2 >= l) => "Held at the charge limit".into(),
        _ => String::new(),
    }
}
fn open(a: &mut App, out: &str, x: f32) {
    let s = a.s.battery.clone();
    let mut v = vec![info("Battery").hint(format!("{}%", s.level)), info(format!("Power Source: {}", if s.plugged { "Power Adapter" } else { "Battery" }))];
    let e = estimate(&s);
    if !e.is_empty() {
        v.push(info(e));
    }
    if !s.profiles.is_empty() {
        v.push(line());
        for (id, name) in MODES.iter().filter(|m| s.profiles.iter().any(|p| p == m.0)) {
            v.push(item(*name, |a| set_profile(a, id)).check(s.profile == *id));
        }
    }
    if s.limit.is_some() {
        let (on, n) = (a.store.bool("battery", "limitOn", false), wanted(a));
        v.push(line());
        v.push(item(format!("Charge Limit: {n}%"), move |a| set_limit(a, !on, n)).check(on));
        if on {
            v.push(item("Charge to Full Once", move |a| charge_full(a, !s.once)).check(s.once));
        }
    }
    v.extend([line(), item("Battery Settings…", |a| crate::ipc::shell(a, &["settings", "open", "battery"]))]);
    menu::open(a, "battery", out, At::Below(x), v);
}
/// Draws itself in the bar, ending at `right`; returns where it starts.
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    if !a.s.battery.present {
        return right;
    }
    let (look, s) = (Look::of(a), Sample::of(&a.s.battery));
    let w = (width(ui, &look, &s) + 14.).ceil();
    let (x, out, on) = (right - w, ui.out.clone(), menu::is_open(a, "battery"));
    bar::button(ui, x, w, on, move |a, _| if menu::is_open(a, "battery") { a.close_popup() } else { open(a, &out, x) });
    draw(ui, &look, &s, x + 7., bar::height() / 2.);
    x
}

// ---- how it looks
pub struct Style {
    pub id: &'static str,
    pub name: &'static str,
    /// What suits it best: where the percentage goes, and the colour
    pub percent: &'static str,
    pub color: &'static str,
    /// Has room for the number
    pub holds: bool,
}
const fn style(id: &'static str, name: &'static str, percent: &'static str, color: &'static str, holds: bool) -> Style {
    Style { id, name, percent, color, holds }
}
pub const STYLES: [Style; 10] = [
    style("macos", "macOS", "beside", "theme", true),
    style("pill", "Pill", "inside", "cream", true),
    style("ios", "iOS", "inside", "theme", true),
    style("capsule", "Capsule", "inside", "green", true),
    style("outline", "Outline", "inside", "theme", true),
    style("ring", "Ring", "inside", "theme", true),
    style("bars", "Bars", "beside", "theme", false),
    style("vertical", "Vertical", "beside", "theme", false),
    style("icon", "Icon", "beside", "theme", false),
    style("text", "Text", "beside", "theme", false),
];
pub const COLORS: [(&str, &str); 4] = [("theme", "Automatic"), ("cream", "Cream"), ("green", "Green"), ("accent", "Accent")];
#[derive(Clone)]
pub struct Look {
    pub style: String,
    pub percent: String, // inside, beside or hidden
    pub color: String,
    pub scale: f32,
    /// Red at and below this level
    pub low: u8,
    /// Number and bolt are holes in the body
    pub clear: bool,
}
/// Styles filled enough for that
pub fn can_clear(style: &str) -> bool {
    matches!(style, "pill" | "ios" | "capsule")
}
impl Look {
    pub fn of(a: &App) -> Look {
        let id = a.store.str("battery", "style", "macos");
        let st = STYLES.iter().find(|s| s.id == id).unwrap_or(&STYLES[0]);
        Look {
            style: st.id.into(),
            // No room beside it in a bar at the side
            percent: match a.store.str("battery", "percent", st.percent) { "beside" if crate::bar::side().is_some() => "hidden", p => p }.into(),
            color: a.store.str("battery", "color", st.color).into(),
            scale: match a.store.str("battery", "size", "medium") { "small" => 0.88, "large" => 1.12, _ => 1. },
            low: a.store.num("battery", "low", 20.) as u8,
            clear: a.store.bool("battery", "clear", true),
        }
    }
    fn holds(&self) -> bool {
        STYLES.iter().any(|s| s.id == self.style && s.holds)
    }
    fn inside(&self) -> bool {
        self.percent == "inside" && self.holds()
    }
    fn beside(&self) -> bool {
        self.style == "text" || self.percent == "beside" || (self.percent == "inside" && !self.holds())
    }
    /// Width and height of the body, and of the tip
    fn body(&self) -> (f32, f32, f32) {
        let k = |v: f32| (v * self.scale).round();
        match self.style.as_str() {
            "pill" => (k(36.), k(18.), k(3.)),
            "capsule" => (k(38.), k(18.), 0.),
            "ios" => (k(29.), k(15.), 2.5),
            "outline" => (k(31.), k(16.), 2.5),
            "ring" => (k(20.), k(20.), 0.),
            "bars" => (k(28.), k(14.), 2.5),
            "vertical" => (k(11.), k(19.), 0.),
            "icon" => (k(16.), k(19.), 0.),
            "text" => (0., k(18.), 0.),
            _ if self.inside() => (k(28.), k(14.), 2.5),
            _ => (k(24.), k(13.), 2.5),
        }
    }
    fn font(&self) -> Font {
        font((12. * self.scale).round()).medium()
    }
}
/// What is shown; the settings page draws several
#[derive(Clone, Copy, PartialEq)]
pub struct Sample {
    pub level: u8,
    pub charging: bool,
    pub plugged: bool,
    pub saver: bool,
}
impl Sample {
    pub fn of(s: &State) -> Sample {
        Sample { level: s.level.min(100), charging: s.charging, plugged: s.plugged, saver: s.profile == "power-saver" }
    }
    fn low(&self, at: u8) -> bool {
        self.level <= at && !self.charging
    }
}
/// Room for the bolt left of the body, for styles that have no place for it inside
fn bolt_room(l: &Look, s: &Sample) -> f32 {
    if s.plugged && matches!(l.style.as_str(), "bars" | "text") { 10. } else { 0. }
}
pub fn width(ui: &mut Ui, l: &Look, s: &Sample) -> f32 {
    let (w, _, tip) = l.body();
    let text = if l.beside() { ui.width(&format!("{}%", s.level), l.font()) + if w > 0. { 6. } else { 0. } } else { 0. };
    text + bolt_room(l, s) + w + tip
}

fn bolt(ui: &mut Ui, b: R, c: Col) {
    let mut p = PathBuilder::new();
    for (i, (x, y)) in [(0.62, 0.), (0.04, 0.57), (0.44, 0.57), (0.36, 1.), (0.96, 0.41), (0.56, 0.41)].into_iter().enumerate() {
        let (x, y) = (b.x + b.w * x, b.y + b.h * y);
        if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) }
    }
    p.close();
    ui.c.path(&p.finish().unwrap(), c);
}
/// A box filled up to `t`, from the left or the bottom, with a sharp straight edge
fn meter(ui: &mut Ui, b: R, radius: f32, t: f32, up: bool, fill: Col, track: Col) {
    // This fills the pixels itself, so it has to heed the measuring pass.
    if ui.c.mute {
        return;
    }
    let s = ui.c.s;
    let col = |c: Col| Color::from_rgba(c.2, c.1, c.0, c.3).unwrap(); // the buffer is BGRA
    // On whole pixels
    let at = if up { ((1. - t) * b.h * s).round() / (b.h * s) } else { (t * b.w * s).round() / (b.w * s) };
    let (first, second) = if up { (track, fill) } else { (fill, track) };
    if at <= 0. || at >= 1. {
        return ui.c.rect(b, radius, if at <= 0. { second } else { first });
    }
    let d = r(b.x * s, b.y * s, b.w * s, b.h * s);
    let to = if up { Point::from_xy(d.x, d.bottom()) } else { Point::from_xy(d.right(), d.y) };
    let stops = vec![GradientStop::new(0., col(first)), GradientStop::new(at, col(first)), GradientStop::new(at, col(second)), GradientStop::new(1., col(second))];
    if let (Some(p), Some(shader)) = (rrect(d, radius * s), LinearGradient::new(Point::from_xy(d.x, d.y), to, stops, SpreadMode::Pad, Transform::identity())) {
        ui.c.px.fill_path(&p, &Paint { shader, anti_alias: true, ..Paint::default() }, FillRule::Winding, Transform::identity(), None);
    }
}
pub fn arc(cx: f32, cy: f32, rad: f32, t: f32) -> Option<Path> {
    let mut p = PathBuilder::new();
    let n = (64. * t).ceil().max(1.) as i32;
    for i in 0..=n {
        let a = std::f32::consts::TAU * t * i as f32 / n as f32;
        let (x, y) = (cx + rad * a.sin(), cy - rad * a.cos());
        if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) }
    }
    p.finish()
}

/// Draws it with its left edge at `x`, around the line `cy`
pub fn draw(ui: &mut Ui, l: &Look, s: &Sample, x: f32, cy: f32) {
    let th = ui.th;
    let dark = Col::hex(0x22282f);
    let cream = l.color == "cream";
    let fill = match l.color.as_str() {
        _ if s.low(l.low) => if cream { Col::hex(0xe87b7f) } else { th.red },
        "cream" => Col::hex(if th.light { 0xc7b288 } else { 0xd6c8ab }),
        "green" => th.green,
        "accent" => th.primary,
        _ if s.charging => th.green,
        _ if s.saver => th.yellow,
        _ => th.ink,
    };
    let track = fill.a(0.42);
    // Digits and bolt on top of the fill
    let over = if cream { dark } else { crate::skins::on(fill) };
    // Everything lies on whole pixels: between them it looks bent on screens below 100%.
    let px = ui.c.s;
    let snap = |v: f32| (v * px).round() / px;
    let hair = 1f32.max(1. / px);
    let (w, h, tip) = l.body();
    let (w, h, tip) = (snap(w), snap(h), if tip > 0. { snap(tip).max(2. / px) } else { 0. });
    let (mut x, cy) = (snap(x), snap(cy - h / 2.) + h / 2.);
    if l.beside() {
        let text = format!("{}%", s.level);
        let tw = ui.width(&text, l.font());
        let bx = x + bolt_room(l, s);
        let only = l.style == "text";
        let c = if only { fill } else { th.ink };
        let f = if only { l.font().semi() } else { l.font() };
        if let Some(i) = ink(ui, tw + 4., |ui, b| ui.text(b, &text, f.color(c), Al::Left)) {
            ui.c.image(&i, r(snap(bx), snap(cy - i.height() as f32 / px / 2.), i.width() as f32 / px, i.height() as f32 / px), 0., 1.);
        }
        if only {
            if s.plugged {
                bolt(ui, r(x, cy - 5.5, 7.5, 11.), c);
            }
            return;
        }
        x = snap(x + tw + 6.);
    }
    if bolt_room(l, s) > 0. {
        bolt(ui, r(x, cy - 5.5, 7.5, 11.), fill);
        x += 10.;
    }
    if ui.c.mute {
        return;
    }
    let at = r(snap(x), snap(cy - h / 2.), w, h);
    if l.style == "icon" && th.icons == Icons::Nerd {
        return ui.nerd(at, crate::nerd::battery(s), 17. * l.scale, fill);
    }
    // The body is a picture of its own, so that numbers can be cut out of it.
    let m = 2. / px;
    let size = ((w + tip + 2. * m) * px, (h + 2. * m) * px);
    let Some(mut body) = Pixmap::new(size.0.round() as u32, size.1.round() as u32) else { return };
    let mut sub = ui.part(body.as_mut(), px, size.0 / px, size.1 / px);
    let number = shape(&mut sub, l, s, r(m, m, w, h), tip, hair, (fill, track, over));
    drop(sub);
    if let Some((z, c)) = number {
        content(ui, &mut body, r(m, m, w, h), l, s, z, c);
    }
    ui.c.image(&body, r(at.x - m, at.y - m, body.width() as f32 / px, body.height() as f32 / px), 0., 1.);
}
/// What `f` draws, cut to the pixels it touched, so that it can be set in the middle of something
fn ink(ui: &mut Ui, w: f32, f: impl FnOnce(&mut Ui, R)) -> Option<Pixmap> {
    if ui.c.mute {
        return None;
    }
    let s = ui.c.s;
    let mut p = Pixmap::new((w * s).ceil() as u32 + 2, (28. * s).ceil() as u32)?;
    f(&mut ui.part(p.as_mut(), s, w, 28.), r(0., 0., w, 28.));
    let (pw, ph) = (p.width() as usize, p.height() as usize);
    let used = |x: usize, y: usize| p.data()[(y * pw + x) * 4 + 3] > 50;
    let xs: Vec<usize> = (0..pw).filter(|x| (0..ph).any(|y| used(*x, y))).collect();
    let ys: Vec<usize> = (0..ph).filter(|y| (0..pw).any(|x| used(x, *y))).collect();
    let (x, y) = (*xs.first()? as i32, *ys.first()? as i32);
    p.clone_rect(tiny_skia::IntRect::from_xywh(x, y, (*xs.last()? as i32 - x + 1) as u32, (*ys.last()? as i32 - y + 1) as u32)?)
}
/// Number and bolt in the middle of the body, on top of it or cut out of it
fn content(ui: &mut Ui, body: &mut Pixmap, b: R, l: &Look, s: &Sample, size: f32, c: Col) {
    let px = ui.c.s;
    let text = if l.inside() { s.level.to_string() } else { String::new() };
    let number = if text.is_empty() { None } else {
        // The body does not grow with the text of the bar.
        let f = font(size / ui.zoom).bold().color(c);
        let w = ui.width(&text, f) + 4.;
        ink(ui, w, |ui, b| ui.text(b, &text, f, Al::Left))
    };
    let bh = (size * 1.02 * px).round();
    let bw = if s.plugged && text.len() < 3 { (bh * 0.68).round() } else { 0. };
    let nw = number.as_ref().map_or(0., |n| n.width() as f32);
    let gap = if nw > 0. && bw > 0. { px.round().max(1.) } else { 0. };
    let (cx, cy) = (b.cx() * px, b.cy() * px);
    let x = (cx - (nw + gap + bw) / 2.).round();
    let Some(mut over) = Pixmap::new(body.width(), body.height()) else { return };
    if let Some(n) = number {
        over.draw_pixmap(x as i32, (cy - n.height() as f32 / 2.).round() as i32, n.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    if bw > 0. {
        let mut o = ui.part(over.as_mut(), 1., 0., 0.);
        bolt(&mut o, r(x + nw + gap, (cy - bh / 2.).round(), bw, bh), c);
    }
    let paint = PixmapPaint { blend_mode: if l.clear && can_clear(&l.style) { BlendMode::DestinationOut } else { BlendMode::SourceOver }, ..PixmapPaint::default() };
    body.draw_pixmap(0, 0, over.as_ref(), &paint, Transform::identity(), None);
}
/// Draws the body into `b`; returns size and colour of what belongs in its middle.
fn shape(ui: &mut Ui, l: &Look, s: &Sample, b: R, tip: f32, hair: f32, (fill, track, over): (Col, Col, Col)) -> Option<(f32, Col)> {
    let th = ui.th;
    let px = ui.c.s;
    let snap = |v: f32| (v * px).round() / px;
    let (w, h, t) = (b.w, b.h, s.level as f32 / 100.);
    let line = th.ink.a(0.5);
    let nub = |ui: &mut Ui, h: f32, gap: f32, c: Col| {
        let (g, h) = (if gap < 1. { gap } else { snap(gap).max(1. / px) }, snap(h));
        ui.c.rect(r(b.right() + g, snap(b.cy() - h / 2.), tip - g, h), (tip - g) / 2., c)
    };
    let mut number = None;
    let mut content = |_: &mut Ui, size: f32, c: Col| number = Some((size, c));
    let k = l.scale;
    match l.style.as_str() {
        "pill" => {
            meter(ui, b, 6. * k, t, false, fill, track);
            nub(ui, (7. * k).round(), 0.5, track);
            content(ui, (13. * k).round(), over);
        }
        "capsule" => {
            meter(ui, b, h / 2., t, false, fill, track);
            content(ui, (13. * k).round(), over);
        }
        "ios" => {
            meter(ui, b, 4.5 * k, t, false, fill, track);
            nub(ui, (5. * k).round(), 1., track);
            content(ui, (11. * k).round(), over);
        }
        "outline" => {
            let c = if fill == th.ink { th.ink.a(0.75) } else { fill };
            if l.inside() {
                meter(ui, b, 5. * k, t, false, fill.a(0.3), Col::CLEAR);
            } else {
                meter(ui, b.inset(3.), 2.5 * k, t, false, fill, Col::CLEAR);
            }
            ui.c.border(b, 5. * k, 1.5f32.max(hair), c);
            nub(ui, (5. * k).round(), 1., c);
            content(ui, (11. * k).round(), if l.inside() || t < 0.5 { th.ink } else { over });
        }
        "ring" => {
            let rad = w / 2. - 1.5;
            if let Some(p) = arc(b.cx(), b.cy(), rad, 1.) { ui.c.stroke(&p, 2.4, fill.a(0.25)) }
            if let Some(p) = arc(b.cx(), b.cy(), rad, t.max(0.02)) { ui.c.stroke(&p, 2.4, fill) }
            if s.charging || (s.plugged && !l.inside()) {
                bolt(ui, b.mid(7.5 * k, 11. * k), fill);
            } else if l.inside() {
                content(ui, if s.level > 99 { 7. } else { 9. } * k, th.ink);
            }
        }
        "vertical" => {
            let b = r(b.x, b.y + 2., b.w, b.h - 2.);
            ui.c.rect(r(snap(b.cx() - 2.5), b.y - 2., 5., 1.5), 0.7, line);
            ui.c.border(b, 3., hair, line);
            meter(ui, b.inset(2.), 1.5, t.max(0.06), true, fill, Col::CLEAR);
            if s.plugged {
                bolt(ui, b.mid(7., 10.), if t > 0.5 { over } else { th.ink });
            }
        }
        "bars" => {
            ui.c.border(b, 4., hair, line);
            nub(ui, 4., 1., line);
            let lit = (s.level as f32 / 25.).ceil().max(1.) as i32;
            let each = (b.w - 4. - 4.5) / 4.;
            for i in 0..4 {
                ui.c.rect(r(b.x + 2. + i as f32 * (each + 1.5), b.y + 2., each, b.h - 4.), 1.5, if i < lit { fill } else { th.ink.a(0.13) });
            }
        }
        "icon" => {
            let names = ["battery_0_bar", "battery_1_bar", "battery_2_bar", "battery_3_bar", "battery_4_bar", "battery_5_bar", "battery_6_bar", "battery_full"];
            let n = if s.plugged { "battery_charging_full" } else { names[(t * 7.).round() as usize] };
            ui.glyph_filled(b, n, h, fill);
        }
        _ => {
            ui.c.border(b, 4. * k, hair, line);
            nub(ui, 4., 1., line);
            let inner = b.inset(snap(2.).max(2. / px));
            if l.inside() {
                meter(ui, inner, 2.5, t, false, fill.a(0.4), Col::CLEAR);
                content(ui, (10. * k).round(), th.ink);
            } else {
                ui.c.rect(r(inner.x, inner.y, (inner.w * t).max(2.), inner.h), 2.5, fill);
                if s.plugged {
                    content(ui, (11. * k).round(), if t > 0.5 { over } else { th.ink });
                }
            }
        }
    }
    number
}
/// Picks a style along with the percentage and colour that suit it
pub fn choose(a: &mut App, st: &Style) {
    a.set("battery", "style", json!(st.id));
    a.set("battery", "percent", json!(st.percent));
    a.set("battery", "color", json!(st.color));
}
