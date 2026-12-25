//! Screens: resolution, scale, rotation, place. A change goes back on its own unless kept.
//! Written to displays.kdl, which niri includes.
use crate::{app::{App, Spec, output}, gfx::*, ipc::Answer, kdl, niri, ui::*};
use serde_json::{Map, Value, json};
use smithay_client_toolkit::{seat::keyboard::Keysym as K, shell::wlr_layer::Anchor};

#[derive(Default)]
pub struct State {
    /// As niri tells them, left to right
    pub list: Vec<Value>,
    /// The saved settings to go back to, while a change is on trial
    before: Option<Value>,
    pub seconds: u32,
    /// The screen that shows a copy, and the program doing it
    mirror: Option<(String, std::process::Child)>,
    /// Chosen entry of the Win+P panel
    current: usize,
}
pub fn name(o: &Value) -> &str {
    o["name"].as_str().unwrap_or("")
}
pub fn label(o: &Value) -> String {
    let s = format!("{} {}", o["make"].as_str().unwrap_or(""), o["model"].as_str().unwrap_or(""));
    if built_in(o) { "Built-in Display".into() } else if s.trim().is_empty() { name(o).into() } else { s.trim().into() }
}
pub fn built_in(o: &Value) -> bool {
    name(o).starts_with("eDP") || name(o).starts_with("LVDS")
}
pub fn on(o: &Value) -> bool {
    o["logical"].is_object()
}
/// x, y, width, height
pub fn place(o: &Value) -> (i64, i64, i64, i64) {
    let n = |k: &str| o["logical"][k].as_i64().unwrap_or(0);
    (n("x"), n("y"), n("width"), n("height"))
}
pub fn mode_name(m: &Value) -> String {
    format!("{}x{}@{:.3}", m["width"], m["height"], m["refresh_rate"].as_f64().unwrap_or(0.) / 1000.)
}
pub fn mode(o: &Value) -> &Value {
    let m = &o["modes"];
    o["current_mode"].as_u64().map(|i| &m[i as usize]).unwrap_or(&m[0])
}
/// "Flipped90" from niri is "flipped-90" in its config
pub fn turn(o: &Value) -> String {
    let t = o["logical"]["transform"].as_str().unwrap_or("Normal").to_lowercase().replace('_', "");
    match t.strip_prefix("flipped") {
        Some(n) if !n.is_empty() => format!("flipped-{n}"),
        _ => t,
    }
}

fn outputs() -> Vec<Value> {
    niri::request(&json!("Outputs")).and_then(|v| v["Outputs"].as_object().map(|o| o.values().cloned().collect())).unwrap_or_default()
}
/// After niri read its config or a screen came or went. Of several blocks for one screen niri takes
/// the first, so one in the user's own config beats ours: what differs is told directly.
pub fn sync(a: &mut App) {
    let want = a.store.data["displays"].as_object().cloned().unwrap_or_default();
    a.bg(move || {
        let now = outputs();
        let lit = now.iter().any(|o| want.get(name(o)).map_or(on(o), |w| w["off"] != true));
        for o in &now {
            let Some(w) = want.get(name(o)) else { continue };
            let tell = |l: &[&str]| {
                let (e, ok) = output(&[&["niri", "msg", "output", name(o)], l].concat());
                if !ok {
                    eprintln!("display: {e}");
                }
            };
            if w["off"] == true {
                if on(o) && lit { tell(&["off"]) }
                continue;
            }
            if !on(o) {
                tell(&["on"]);
            }
            let is = state_of(o);
            let text = |k: &str| w[k].as_str().unwrap_or("").to_string();
            if is["mode"] != w["mode"] { tell(&["mode", &text("mode")]) }
            if (is["scale"].as_f64().unwrap_or(0.) - w["scale"].as_f64().unwrap_or(1.)).abs() > 0.01 { tell(&["scale", &w["scale"].to_string()]) }
            if is["transform"] != w["transform"] { tell(&["transform", &text("transform")]) }
            if (&is["x"], &is["y"]) != (&w["x"], &w["y"]) { tell(&["position", "set", "--", &w["x"].to_string(), &w["y"].to_string()]) }
            if is["vrr"].as_bool().unwrap_or(false) != (w["vrr"] == true) { tell(&["vrr", if w["vrr"] == true { "on" } else { "off" }]) }
        }
    }, |a, _| {
        rescue(a);
        read(a);
    });
}
/// The last lit screen was unplugged while the others are switched off
fn rescue(a: &mut App) {
    a.bg(outputs, |a, l| {
        if !l.is_empty() && !l.iter().any(on) {
            a.s.display.list = l;
            project(a, "extend");
            keep(a);
        }
    });
}
pub fn read(a: &mut App) {
    a.bg(outputs, |a, l| {
        #[allow(unused_mut)]
        let mut l = l;
        #[cfg(debug_assertions)]
        if std::env::var("MACSHELL_FAKE").is_ok() {
            l.push(json!({"name": "HDMI-A-1", "make": "Samsung", "model": "LS24C36x", "current_mode": 0, "vrr_supported": true, "vrr_enabled": false,
                "modes": [{"width": 1920, "height": 1080, "refresh_rate": 60000}, {"width": 1920, "height": 1080, "refresh_rate": 74973}, {"width": 1280, "height": 720, "refresh_rate": 60000}],
                "logical": {"x": 1272, "y": 0, "width": 1920, "height": 1080, "scale": 1.0, "transform": "Normal"}}));
        }
        l.sort_by_key(|o| if on(o) { place(o).0 } else { i64::MAX });
        a.s.display.list = l;
        a.redraw("settings");
        a.redraw("project");
    });
}
fn state_of(o: &Value) -> Value {
    if !on(o) {
        return json!({ "off": true });
    }
    let p = place(o);
    json!({ "mode": mode_name(mode(o)), "scale": o["logical"]["scale"], "transform": turn(o), "x": p.0, "y": p.1, "vrr": o["vrr_enabled"] })
}
/// Width and height on the desktop of a saved state
fn size_of(s: &Value) -> (i64, i64) {
    let mode = s["mode"].as_str().unwrap_or("").split('@').next().unwrap_or("");
    let Some((w, h)) = mode.split_once('x').and_then(|(w, h)| Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?))) else { return (0, 0) };
    let k = s["scale"].as_f64().unwrap_or(1.);
    let turned = s["transform"].as_str().is_some_and(|t| t.ends_with("90") || t.ends_with("270"));
    let (w, h) = ((w / k).round() as i64, (h / k).round() as i64);
    if turned { (h, w) } else { (w, h) }
}
/// Tries these values for one screen, e.g. `json!({"scale": 1.5})`
pub fn change(a: &mut App, screen: &str, what: Value) {
    let mut all: Map<String, Value> = a.s.display.list.iter().map(|o| (name(o).to_string(), state_of(o))).collect();
    let Some(me) = all.get_mut(screen) else { return };
    let old = me.clone();
    what.as_object().unwrap().iter().for_each(|(k, v)| me[k] = v.clone());
    let (from, to) = (size_of(&old), size_of(me));
    // What stands right of it or below keeps touching it.
    if old["off"] != true && me["off"] != true && from != to {
        let n = |v: &Value| v.as_i64().unwrap_or(0);
        for (_, o) in all.iter_mut().filter(|o| o.0 != screen && o.1["off"] != true) {
            if n(&o["x"]) >= n(&old["x"]) + from.0 {
                o["x"] = json!(n(&o["x"]) + to.0 - from.0);
            } else if n(&o["y"]) >= n(&old["y"]) + from.1 {
                o["y"] = json!(n(&o["y"]) + to.1 - from.1);
            }
        }
    }
    // Only what can leave a dark or unreadable screen goes back by itself.
    let safe = what.as_object().unwrap().keys().all(|k| matches!(k.as_str(), "scale" | "x" | "y"));
    set_all(a, all, !safe);
}
fn set_all(a: &mut App, new: Map<String, Value>, on_trial: bool) {
    // Never leave the desk without a screen.
    if new.values().all(|s| s["off"] == true) {
        return;
    }
    // Screens that are not connected now keep theirs.
    let mut all = a.store.data["displays"].as_object().cloned().unwrap_or_default();
    let mut before = all.clone();
    all.extend(new);
    let trying = a.s.display.before.is_some();
    if on_trial && !trying {
        before.extend(a.s.display.list.iter().map(|o| (name(o).to_string(), state_of(o))));
        a.s.display.before = Some(Value::Object(before));
        a.after(1000, countdown);
    }
    if on_trial {
        a.s.display.seconds = 15;
        crate::settings::to_top(a);
    }
    apply(a, Value::Object(all));
}
/// How a screen that was off comes on, with its left edge here
fn fresh(o: &Value, x: i64) -> Value {
    let best = o["modes"].as_array().and_then(|m| m.iter().find(|m| m["is_preferred"] == true)).unwrap_or(&o["modes"][0]);
    json!({ "off": false, "mode": mode_name(best), "scale": 1, "transform": "normal", "x": x, "y": 0, "vrr": false })
}
fn right_edge(l: &[Value]) -> i64 {
    l.iter().filter(|o| on(o)).map(|o| place(o).0 + place(o).2).max().unwrap_or(0)
}
pub fn turn_on(a: &mut App, o: &Value) {
    let what = fresh(o, right_edge(&a.s.display.list));
    change(a, name(o), what);
}
/// Where a screen dropped at `at` goes: against the nearest edge of another one, in line with
/// it when nearly so, and never on top of one
pub fn snap(size: (i64, i64), at: (i64, i64), others: &[(i64, i64, i64, i64)]) -> (i64, i64) {
    let (w, h) = size;
    // Along an edge: lined up at either end or the middle when close, and always touching
    let along = |v: i64, len: i64, o: i64, olen: i64| {
        let v = [o, o + olen - len, o + (olen - len) / 2].into_iter().find(|t| (t - v).abs() < 80).unwrap_or(v);
        v.clamp(o - len + 100.min(len), o + olen - 100.min(olen))
    };
    let mut l: Vec<(i64, i64)> = vec![];
    for o in others {
        let (x, y) = (along(at.0, w, o.0, o.2), along(at.1, h, o.1, o.3));
        l.extend([(o.0 - w, y), (o.0 + o.2, y), (x, o.1 - h), (x, o.1 + o.3)]);
    }
    l.retain(|p| !others.iter().any(|o| p.0 < o.0 + o.2 && o.0 < p.0 + w && p.1 < o.1 + o.3 && o.1 < p.1 + h));
    l.into_iter().min_by_key(|p| (p.0 - at.0).pow(2) + (p.1 - at.1).pow(2)).unwrap_or(at)
}
/// Puts one screen on a side of the other
pub fn put(a: &mut App, screen: &str, side: &str) {
    let l = &a.s.display.list;
    let (Some(me), Some(o)) = (l.iter().find(|o| name(o) == screen).map(place), l.iter().find(|o| on(o) && name(o) != screen).map(place)) else { return };
    let (x, y) = match side {
        "left" => (o.0 - me.2, o.1),
        "above" => (o.0, o.1 - me.3),
        "below" => (o.0, o.1 + o.3),
        _ => (o.0 + o.2, o.1),
    };
    change(a, screen, json!({ "x": x, "y": y }));
}
fn countdown(a: &mut App) {
    if a.s.display.before.is_none() {
        return;
    }
    a.s.display.seconds -= 1;
    if a.s.display.seconds == 0 {
        return revert(a);
    }
    a.redraw("settings");
    a.after(1000, countdown);
}
pub fn on_trial(a: &App) -> bool {
    a.s.display.before.is_some()
}
pub fn keep(a: &mut App) {
    a.s.display.before = None;
    a.redraw("settings");
}
/// Also when the settings window closes
pub fn revert(a: &mut App) {
    if let Some(b) = a.s.display.before.take() {
        apply(a, b);
    }
}
fn apply(a: &mut App, all: Value) {
    let mut t = String::from("// Written by macshell, see Settings, Displays\n");
    for (name, d) in all.as_object().unwrap() {
        t += &format!("output {} {{\n", kdl::quote(name));
        if d["off"] == true {
            t += "    off\n";
        } else {
            t += &format!("    mode {}\n    scale {}\n    transform {}\n    position x={} y={}\n", d["mode"], d["scale"], d["transform"], d["x"], d["y"]);
            if d["vrr"] == true {
                t += "    variable-refresh-rate\n";
            }
        }
        t += "}\n";
    }
    a.store.data["displays"] = all;
    a.store.save();
    kdl::write(a, "displays.kdl", t, |a, _| {
        // niri needs a moment
        a.after(500, read);
    });
}

pub fn mirrored(a: &mut App, screen: &str) -> bool {
    let m = &mut a.s.display.mirror;
    if m.as_mut().is_some_and(|m| !matches!(m.1.try_wait(), Ok(None))) {
        *m = None;
    }
    m.as_ref().is_some_and(|m| m.0 == screen)
}
/// Shows a copy of the other screen on this one, by wl-mirror
pub fn mirror(a: &mut App, screen: &str, on: bool) {
    if let Some((_, mut c)) = a.s.display.mirror.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    let other = a.s.display.list.iter().map(name).find(|n| *n != screen).map(String::from);
    if let (true, Some(o)) = (on, other) {
        a.s.display.mirror = std::process::Command::new("wl-mirror").args(["--fullscreen-output", screen, "--fullscreen", &o]).spawn().ok().map(|c| (screen.into(), c));
    }
    a.redraw("settings");
}

// ---- Win+P
/// Id, name, glyph
const MODES: [(&str, &str, &str); 4] = [("internal", "This Screen Only", "laptop_chromebook"), ("mirror", "Duplicate", "content_copy"), ("extend", "Extend", "dual_screen"), ("external", "Second Screen Only", "desktop_windows")];
/// The screen of this computer, or else the first
fn main_screen(l: &[Value]) -> String {
    l.iter().find(|o| built_in(o)).or(l.first()).map_or(String::new(), |o| name(o).into())
}
fn mode_now(a: &mut App) -> usize {
    let l = a.s.display.list.clone();
    let main = main_screen(&l);
    let lit = |own: bool| l.iter().any(|o| on(o) && (name(o) == main) == own);
    let id = match (lit(true), lit(false)) {
        (_, true) if l.iter().any(|o| mirrored(a, name(o))) => "mirror",
        (true, true) => "extend",
        (false, true) => "external",
        _ => "internal",
    };
    MODES.iter().position(|m| m.0 == id).unwrap_or(0)
}
pub fn project(a: &mut App, mode: &str) {
    let l = a.s.display.list.clone();
    let main = main_screen(&l);
    let mut x = right_edge(&l);
    let mut all = Map::new();
    for o in &l {
        let lit = match mode { "internal" => name(o) == main, "external" => name(o) != main, _ => true };
        let s = if !lit { json!({ "off": true }) } else if on(o) { state_of(o) } else {
            // As it was the last time it was on, but beside the others
            let s = fresh(o, x);
            x += size_of(&s).0;
            s
        };
        all.insert(name(o).into(), s);
    }
    mirror(a, "", false);
    set_all(a, all, false);
    if mode == "mirror" {
        // Once niri has switched the screens on
        a.after(1500, move |a| {
            let other = a.s.display.list.iter().map(name).find(|n| *n != main).map(String::from);
            if let Some(o) = other {
                mirror(a, &o, true);
            }
        });
    }
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        // Again while it is open: the next one, as on Windows
        ["project"] if a.popup() == "project" => step(a, 1),
        ["project"] => {
            // What is connected now, before anything is chosen
            a.bg(outputs, |a, l| {
                a.s.display.list = l;
                a.s.display.current = mode_now(a);
                a.open_popup(Spec { anchor: Anchor::empty(), ..Spec::layer("project", "", view).keys(key) }, 0., None);
            });
        }
        ["project", mode] if MODES.iter().any(|m| m.0 == *mode) => project(a, mode),
        _ => return None,
    }
    Some(String::new())
}
fn step(a: &mut App, d: i32) {
    if a.s.display.list.len() > 1 {
        a.s.display.current = (a.s.display.current as i32 + d).rem_euclid(MODES.len() as i32) as usize;
    }
    a.redraw("project");
}
fn choose(a: &mut App, i: usize) {
    a.close_popup();
    if a.s.display.list.len() > 1 {
        project(a, MODES[i].0);
    }
}
fn key(a: &mut App, _: u32, k: &Key) {
    match k.sym {
        K::Escape => a.close_popup(),
        K::Return | K::KP_Enter | K::space => choose(a, a.s.display.current),
        K::Left | K::Up | K::ISO_Left_Tab => step(a, -1),
        K::Right | K::Down | K::Tab => step(a, 1),
        _ => {}
    }
}
fn view(a: &mut App, ui: &mut Ui) {
    const PAD: f32 = 26.;
    let (w, h) = (4. * 138. + 32., 196.);
    ui.resize(w + 2. * PAD, h + 2. * PAD);
    let b = r(PAD, PAD, w, h);
    ui.input_only(vec![b]);
    ui.panel(b, 24.);
    let th = ui.th;
    ui.text(r(b.x, b.y + 12., b.w, 20.), "Display Mode", font(14.).bold(), Al::Center);
    let several = a.s.display.list.len() > 1;
    for (i, (_, name, glyph)) in MODES.into_iter().enumerate() {
        let c = r(b.x + 16. + i as f32 * 138., b.y + 42., 134., 112.);
        let can = several || i == 0;
        let over = can && ui.click(c, move |a| choose(a, i));
        let on = a.s.display.current == i;
        ui.c.rect(c, 14., if on { th.primary } else { th.ink.a(if over { 0.12 } else { 0.05 }) });
        let ink = if on { th.on } else { th.ink.a(if can { 1. } else { 0.3 }) };
        ui.glyph(r(c.x, c.y + 18., c.w, 44.), glyph, 40., ink);
        ui.text(r(c.x + 4., c.y + 78., c.w - 8., 18.), name, font(12.).medium().color(ink), Al::Center);
    }
    let note = if several { "Arrows to choose, Enter to use it" } else { "Connect another display for the other modes" };
    ui.text(r(b.x, b.bottom() - 32., b.w, 18.), note, font(11.5).color(th.dim()), Al::Center);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places() {
        let one = [(0, 0, 1920, 1080)];
        assert_eq!(snap((1280, 720), (1900, 30), &one), (1920, 0));
        assert_eq!(snap((1280, 720), (2100, 500), &one), (1920, 500));
        assert_eq!(snap((1280, 720), (300, -900), &one), (320, -720));
        // Far away still touches
        assert_eq!(snap((1280, 720), (5000, 5000), &one), (1820, 1080));
        // The place between is taken
        let two = [(0, 0, 1920, 1080), (1920, 0, 1920, 1080)];
        assert!(two.iter().all(|o| { let p = snap((1920, 1080), (1500, 10), &two); p.0 >= o.0 + o.2 || o.0 >= p.0 + 1920 || p.1 >= o.1 + o.3 || o.1 >= p.1 + 1080 }));
        assert_eq!(size_of(&json!({ "mode": "1920x1080@60.000", "scale": 1.5, "transform": "90" })), (720, 1280));
    }
}
