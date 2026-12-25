//! Screens: resolution, scale, rotation, place. A change goes back on its own unless kept.
//! Written to displays.kdl, which niri includes.
use crate::{app::App, kdl, niri};
use serde_json::{Map, Value, json};

#[derive(Default)]
pub struct State {
    /// As niri tells them, left to right
    pub list: Vec<Value>,
    /// The saved settings to go back to, while a change is on trial
    before: Option<Value>,
    pub seconds: u32,
    /// The screen that shows a copy, and the program doing it
    mirror: Option<(String, std::process::Child)>,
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

pub fn read(a: &mut App) {
    a.bg(|| niri::request(&json!("Outputs")), |a, v| {
        let mut l: Vec<Value> = v.and_then(|v| v["Outputs"].as_object().map(|o| o.values().cloned().collect())).unwrap_or_default();
        #[cfg(debug_assertions)]
        if std::env::var("MACSHELL_FAKE").is_ok() {
            l.push(json!({"name": "HDMI-A-1", "make": "Samsung", "model": "LS24C36x", "current_mode": 0, "vrr_supported": true, "vrr_enabled": false,
                "modes": [{"width": 1920, "height": 1080, "refresh_rate": 60000}, {"width": 1920, "height": 1080, "refresh_rate": 74973}, {"width": 1280, "height": 720, "refresh_rate": 60000}],
                "logical": {"x": 1272, "y": 0, "width": 1920, "height": 1080, "scale": 1.0, "transform": "Normal"}}));
        }
        l.sort_by_key(|o| if on(o) { place(o).0 } else { i64::MAX });
        a.s.display.list = l;
        a.redraw("settings");
    });
}
fn state_of(o: &Value) -> Value {
    if !on(o) {
        return json!({ "off": true });
    }
    let p = place(o);
    json!({ "mode": mode_name(mode(o)), "scale": o["logical"]["scale"], "transform": turn(o), "x": p.0, "y": p.1, "vrr": o["vrr_enabled"] })
}
/// Tries these values for one screen, e.g. `json!({"scale": 1.5})`
pub fn change(a: &mut App, screen: &str, what: Value) {
    let mut all = Map::new();
    for o in &a.s.display.list {
        let mut s = state_of(o);
        if name(o) == screen {
            what.as_object().unwrap().iter().for_each(|(k, v)| s[k] = v.clone());
        }
        all.insert(name(o).into(), s);
    }
    // Never leave the desk without a screen.
    if all.values().all(|s| s["off"] == true) {
        return;
    }
    let trying = a.s.display.before.is_some();
    if !trying {
        let old = a.store.data["displays"].clone();
        a.s.display.before = Some(if old.is_object() { old } else { json!({}) });
    }
    apply(a, Value::Object(all));
    a.s.display.seconds = 15;
    if !trying {
        a.after(1000, countdown);
    }
}
pub fn turn_on(a: &mut App, o: &Value) {
    let right = a.s.display.list.iter().filter(|o| on(o)).map(|o| place(o).0 + place(o).2).max().unwrap_or(0);
    let best = o["modes"].as_array().and_then(|m| m.iter().find(|m| m["is_preferred"] == true)).unwrap_or(&o["modes"][0]);
    let what = json!({ "off": false, "mode": mode_name(best), "scale": 1, "transform": "normal", "x": right, "y": 0, "vrr": false });
    change(a, &name(o).to_string(), what);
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
