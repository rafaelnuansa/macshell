//! The keyboard: its layouts (niri) and input methods (fcitx5), and a keyboard on the screen
use crate::{app::{App, Spec, run}, dbus, gfx::*, ipc::{Answer, shell}, menu::{self, At, info, item, line}, ui::*};
use serde_json::json;
use smithay_client_toolkit::shell::wlr_layer::Anchor;
use std::{collections::HashMap, fs::File, io::Write, os::fd::{AsFd, FromRawFd}, sync::mpsc, time::Instant};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1;
use xkbcommon::xkb;
use zbus::blocking::Connection;

/// Id for fcitx, name, short label
type Method = (String, String, String);
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Fcitx {
    group: String,
    layout: String,
    /// In use, with the layout of each
    pub items: Vec<(String, String)>,
    current: String,
}
#[derive(Default)]
pub struct State {
    /// niri's layouts and the active one
    pub layouts: Vec<String>,
    layout: usize,
    /// None: it does not run
    pub fcitx: Option<Fcitx>,
    /// Every method there is
    pub methods: Vec<Method>,
    wish: Option<mpsc::Sender<u32>>,
    /// The keymap niri told us
    map: String,
    screen: Option<Screen>,
}
struct Screen {
    win: u32,
    board: ZwpVirtualKeyboardV1,
    /// Label of each key: alone, with Shift, with AltGr, with both
    labels: HashMap<u32, [String; 4]>,
    of: usize,
    since: Instant,
    /// Modifiers for the next key, and Caps Lock
    mods: u32,
    caps: bool,
    /// Held down
    down: Option<u32>,
}

// ---- layouts and input methods
const F: (&str, &str, &str) = ("org.fcitx.Fcitx5", "/controller", "org.fcitx.Fcitx.Controller1");
const METHODS: u32 = 2;
fn fcitx(c: &Connection) -> Option<Fcitx> {
    // Asking it directly would start it.
    let on: bool = dbus::call(c, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner", &(F.0,)).ok()?.body().deserialize().ok()?;
    if !on {
        return None;
    }
    let group: String = dbus::call(c, F.0, F.1, F.2, "CurrentInputMethodGroup", &()).ok()?.body().deserialize().ok()?;
    let (layout, items) = dbus::call(c, F.0, F.1, F.2, "InputMethodGroupInfo", &(&group,)).ok()?.body().deserialize().ok()?;
    let mut current: String = dbus::call(c, F.0, F.1, F.2, "CurrentInputMethod", &()).ok()?.body().deserialize().ok()?;
    let items: Vec<(String, String)> = items;
    // Nothing to type into has the focus: the first one counts then.
    if current.is_empty() {
        current = items.first().map_or(String::new(), |i| i.0.clone());
    }
    Some(Fcitx { group, layout, items, current })
}
fn methods(c: &Connection) -> Option<Vec<Method>> {
    type Row = (String, String, String, String, String, String, bool);
    let l: Vec<Row> = dbus::call(c, F.0, F.1, F.2, "AvailableInputMethods", &()).ok()?.body().deserialize().ok()?;
    let mut l: Vec<Method> = l.into_iter().map(|m| (m.0, m.1.strip_prefix("Keyboard - ").unwrap_or(&m.1).to_string(), m.4)).collect();
    // Real input methods first; there are hundreds of plain keyboards.
    l.sort_by_key(|m| (m.0.starts_with("keyboard-"), m.1.clone()));
    Some(l)
}
/// Looks at fcitx again; follows it from the first time on
pub fn read(a: &mut App, every: bool) {
    if a.s.keys.wish.is_none() {
        let Some(c) = a.s.dbus.session.clone() else { return };
        let conn = c.clone();
        let w = dbus::reader(&a.tx, 60, move |bits| {
            let f = fcitx(&conn);
            let m = if f.is_some() && bits & METHODS != 0 { methods(&conn) } else { None };
            (f, m)
        }, |a, (f, m)| {
            a.s.keys.fcitx = f;
            if let Some(m) = m {
                a.s.keys.methods = m;
            }
            a.redraw("bar");
            a.redraw("settings");
        });
        // It has no signal for a change of method, but its tray icon changes with it.
        for rule in ["type='signal',interface='org.kde.StatusNotifierItem'", "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.fcitx.Fcitx5'"] {
            let w = w.clone();
            dbus::watch(&c, &a.tx, rule, move |_, _| w.send(1).is_ok());
        }
        a.s.keys.wish = Some(w);
    }
    let first = a.s.keys.methods.is_empty();
    if let Some(w) = &a.s.keys.wish {
        let _ = w.send(if every || first { 1 | METHODS } else { 1 });
    }
}
/// For the plugin, when the bar changed
pub fn update(a: &mut App) {
    if a.s.keys.wish.is_none() && crate::extras::is_on(a, "keyboard") {
        read(a, true);
    }
}
pub fn layouts(a: &mut App, names: Option<Vec<String>>, at: usize) {
    if let Some(n) = names {
        a.s.keys.layouts = n;
    }
    a.s.keys.layout = at;
    a.redraw("bar");
    a.redraw("keyboard");
}
pub fn name(a: &App, id: &str) -> String {
    a.s.keys.methods.iter().find(|m| m.0 == id).map_or(id.strip_prefix("keyboard-").unwrap_or(id).into(), |m| m.1.clone())
}
/// "English (US)" is US, "German" GE
fn code(name: &str) -> String {
    let inner = name.rsplit_once('(').map(|p| p.1.trim_end_matches(')')).filter(|s| s.len() <= 3);
    inner.map_or_else(|| name.chars().take(2).collect::<String>(), String::from).to_uppercase()
}
/// What the bar says: the method when there is a choice of them, else the layout
pub fn short(a: &App) -> String {
    let s = &a.s.keys;
    if let Some(f) = s.fcitx.as_ref().filter(|f| f.items.len() > 1) {
        if let Some(l) = f.current.strip_prefix("keyboard-") {
            return l.split('-').next().unwrap_or(l).to_uppercase();
        }
        let label = s.methods.iter().find(|m| m.0 == f.current).map_or("", |m| m.2.as_str());
        return if label.is_empty() { code(&f.current) } else { label.chars().take(3).collect() };
    }
    s.layouts.get(s.layout).map_or(String::new(), |n| code(n))
}
fn tell<B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType + Send + 'static>(a: &mut App, method: &'static str, body: B) {
    let Some(c) = a.s.dbus.session.clone() else { return };
    a.bg(move || dbus::call(&c, F.0, F.1, F.2, method, &body).err().map(|e| e.to_string()), |a, e| {
        if let Some(e) = e {
            crate::osd::toast(a, "fcitx5 did not answer", &e, true);
        }
        read(a, false);
    });
}
/// Adds a method to those in use, or takes it out
pub fn put(a: &mut App, id: &str, on: bool) {
    let Some(mut f) = a.s.keys.fcitx.clone() else { return };
    f.items.retain(|i| i.0 != id);
    if on {
        f.items.push((id.into(), String::new()));
    }
    // Without any it would be stuck.
    if !f.items.is_empty() {
        tell(a, "SetInputMethodGroupInfo", (f.group, f.layout, f.items));
    }
}
pub fn configure(a: &mut App) {
    // "fcitx5-configtool" is only a script that looks for this one.
    if crate::apps::on_path("fcitx5-config-qt") {
        run(&["fcitx5-config-qt"]);
    } else {
        crate::osd::toast(a, "No settings app for fcitx5", "Install the package fcitx5-configtool", true);
    }
}
/// The menu of the bar item
pub fn open(a: &mut App, owner: &str, out: &str, x: f32) {
    let mut v = vec![];
    if let Some(f) = a.s.keys.fcitx.clone() {
        v.push(info("Input Method"));
        for (id, _) in f.items {
            let on = id == f.current;
            v.push(item(name(a, &id), move |a| tell(a, "SetCurrentIM", (id.clone(),))).check(on));
        }
        v.push(line());
    }
    if a.s.keys.layouts.len() > 1 || v.is_empty() {
        v.push(info("Layout"));
        for (i, n) in a.s.keys.layouts.clone().into_iter().enumerate() {
            v.push(item(n, move |a| a.niri("SwitchLayout", json!({ "layout": { "Index": i } }))).check(i == a.s.keys.layout));
        }
        v.push(line());
    }
    let on = shown(a);
    v.push(item(if on { "Hide On-Screen Keyboard" } else { "Show On-Screen Keyboard" }, toggle_screen).icon(if on { "keyboard_hide" } else { "keyboard" }));
    v.push(line());
    if a.s.keys.fcitx.is_some() {
        v.push(item("Input Method Settings…", configure).icon("translate"));
    }
    v.push(item("Keyboard Settings…", |a| shell(a, &["settings", "open", "keyboard"])).icon("settings"));
    menu::open(a, owner, out, At::Below(x), v);
}

// ---- keyboard on the screen
/// Key code of evdev and width; the labels come from the keymap.
const ROWS: [&[(u32, f32)]; 5] = [
    &[(41, 1.), (2, 1.), (3, 1.), (4, 1.), (5, 1.), (6, 1.), (7, 1.), (8, 1.), (9, 1.), (10, 1.), (11, 1.), (12, 1.), (13, 1.), (14, 1.8)],
    &[(15, 1.4), (16, 1.), (17, 1.), (18, 1.), (19, 1.), (20, 1.), (21, 1.), (22, 1.), (23, 1.), (24, 1.), (25, 1.), (26, 1.), (27, 1.), (43, 1.4)],
    &[(58, 1.7), (30, 1.), (31, 1.), (32, 1.), (33, 1.), (34, 1.), (35, 1.), (36, 1.), (37, 1.), (38, 1.), (39, 1.), (40, 1.), (28, 2.1)],
    &[(42, 2.2), (44, 1.), (45, 1.), (46, 1.), (47, 1.), (48, 1.), (49, 1.), (50, 1.), (51, 1.), (52, 1.), (53, 1.), (54, 2.6)],
    &[(1, 1.2), (29, 1.3), (56, 1.3), (57, 4.7), (100, 1.3), (105, 1.), (108, 1.), (103, 1.), (106, 1.), (0, 1.)],
];
const UNITS: f32 = 14.8;
const SHIFT: u32 = 1;
const LOCK: u32 = 2;
const CTRL: u32 = 4;
const ALT: u32 = 8;
const ALTGR: u32 = 128;
fn modifier(code: u32) -> u32 {
    match code { 42 | 54 => SHIFT, 29 => CTRL, 56 => ALT, 100 => ALTGR, _ => 0 }
}
/// Glyph or word of the keys that write nothing
fn sign(code: u32) -> &'static str {
    match code {
        0 => "keyboard_hide", 1 => "esc", 14 => "backspace", 15 => "keyboard_tab", 28 => "keyboard_return", 29 => "ctrl", 42 | 54 => "shift", 56 => "alt", 58 => "keyboard_capslock", 100 => "alt gr",
        103 => "keyboard_arrow_up", 105 => "keyboard_arrow_left", 106 => "keyboard_arrow_right", 108 => "keyboard_arrow_down", _ => "",
    }
}
pub fn keymap(a: &mut App, map: String) {
    a.s.keys.map = map;
}
fn labels(map: &str, group: usize) -> HashMap<u32, [String; 4]> {
    let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    let Some(k) = xkb::Keymap::new_from_string(&ctx, map.to_string(), xkb::KEYMAP_FORMAT_TEXT_V1, xkb::KEYMAP_COMPILE_NO_FLAGS) else { return HashMap::new() };
    let mut s = xkb::State::new(&k);
    let mut all: HashMap<u32, [String; 4]> = HashMap::new();
    for (i, m) in [0, SHIFT, ALTGR, SHIFT | ALTGR].into_iter().enumerate() {
        s.update_mask(m, 0, 0, 0, 0, group as u32);
        for (c, _) in ROWS.iter().flat_map(|r| r.iter()).filter(|k| k.0 > 0 && sign(k.0).is_empty()) {
            let sym = s.key_get_one_sym((c + 8).into());
            // A dead key shows its accent.
            let t = xkb::keysym_get_name(sym).strip_prefix("dead_").map(|n| match n { "acute" => "´", "grave" => "`", "circumflex" => "^", "tilde" => "~", "diaeresis" => "¨", "cedilla" => "¸", "abovering" => "°", _ => "◌" }.to_string());
            all.entry(*c).or_default()[i] = t.unwrap_or_else(|| s.key_get_utf8((c + 8).into())).chars().filter(|c| !c.is_control()).collect();
        }
    }
    all
}
pub fn shown(a: &App) -> bool {
    a.s.keys.screen.is_some()
}
pub fn toggle_screen(a: &mut App) {
    if shown(a) { hide(a) } else { show(a) }
}
fn show(a: &mut App) {
    if shown(a) {
        return;
    }
    let Some(board) = a.virtual_keyboard() else {
        return crate::osd::toast(a, "No on-screen keyboard here", "The compositor does not let apps type", true);
    };
    let map = &a.s.keys.map;
    // The keymap travels in a file without a name.
    let fd = unsafe { libc::memfd_create(c"keymap".as_ptr(), libc::MFD_CLOEXEC) };
    if map.is_empty() || fd < 0 {
        board.destroy();
        return crate::osd::toast(a, "No on-screen keyboard here", "No keyboard layout is known", true);
    }
    let mut f = unsafe { File::from_raw_fd(fd) };
    if f.write_all(map.as_bytes()).and_then(|_| f.write_all(&[0])).is_err() {
        return board.destroy();
    }
    board.keymap(1, f.as_fd(), map.len() as u32 + 1);
    let (of, labels) = (a.s.keys.layout, labels(map, a.s.keys.layout));
    let out = a.focused_output();
    let h = a.store.num("keyboard", "size", 46.) as f32;
    let w = (h * 1.32 * UNITS).min(a.out(&out).w as f32 - 16.);
    let size = ((w + 16.) as u32, (h * 5. + 16.) as u32);
    let push = a.store.bool("keyboard", "push", true);
    let win = a.open(Spec { anchor: Anchor::BOTTOM, size, margin: (0, 0, 8, 0), zone: if push { size.1 as i32 + 8 } else { -1 }, fade: 140, ..Spec::layer("keyboard", &out, view) });
    a.s.keys.screen = Some(Screen { win, board, labels, of, since: Instant::now(), mods: 0, caps: false, down: None });
    a.redraw("bar");
}
fn hide(a: &mut App) {
    up(a);
    if let Some(s) = a.s.keys.screen.take() {
        s.board.modifiers(0, 0, 0, s.of as u32);
        s.board.destroy();
        a.close(s.win);
    }
    a.redraw("bar");
}
fn press(a: &mut App, code: u32) {
    up(a);
    if code == 0 {
        // Not while the click that does it is still being handled.
        a.after(0, hide);
        return;
    }
    let group = a.s.keys.layout;
    let Some(s) = &mut a.s.keys.screen else { return };
    let m = modifier(code);
    if code == 58 {
        s.caps = !s.caps;
    } else if m > 0 {
        s.mods ^= m;
    }
    s.board.modifiers(s.mods, 0, if s.caps { LOCK } else { 0 }, group as u32);
    if m == 0 && code != 58 {
        s.board.key(s.since.elapsed().as_millis() as u32, code, 1);
        s.down = Some(code);
    }
    a.redraw("keyboard");
}
/// Lets go of the key; Shift and the others only count for one.
fn up(a: &mut App) {
    let group = a.s.keys.layout;
    let Some(s) = &mut a.s.keys.screen else { return };
    if let Some(c) = s.down.take() {
        s.board.key(s.since.elapsed().as_millis() as u32, c, 0);
        s.mods = 0;
        s.board.modifiers(0, 0, if s.caps { LOCK } else { 0 }, group as u32);
        a.redraw("keyboard");
    }
}
fn view(a: &mut App, ui: &mut Ui) {
    let th = ui.th;
    let (group, map) = (a.s.keys.layout, a.s.keys.map.clone());
    let Some(s) = &mut a.s.keys.screen else { return };
    if s.of != group {
        (s.of, s.labels) = (group, labels(&map, group));
    }
    let b = ui.all();
    ui.panel(b, 18.);
    let area = b.inset(8.);
    let (u, h) = (area.w / UNITS, area.h / 5.);
    let level = (s.mods & SHIFT != 0) as usize + 2 * (s.mods & ALTGR != 0) as usize;
    for (n, row) in ROWS.iter().enumerate() {
        let mut x = area.x;
        for (code, w) in row.iter().copied() {
            let cell = r(x, area.y + n as f32 * h, w * u, h);
            x += w * u;
            let k = cell.inset(2.5);
            // Between the keys nothing is lost: the whole cell takes the click.
            let over = ui.on(cell, move |a, e| match e.what {
                What::Press(1) => press(a, code),
                What::Release(1, _) => up(a),
                _ => {}
            });
            let on = s.down == Some(code) || modifier(code) & s.mods != 0 || code == 58 && s.caps;
            let extra = !sign(code).is_empty();
            let c = if on { th.primary } else { th.ink.a(if over { 0.2 } else if extra { 0.07 } else { 0.13 }) };
            ui.c.rect(k, 8., c);
            let ink = if on { th.on } else { th.ink };
            match sign(code) {
                "" => {
                    let l = s.labels.get(&code);
                    let get = |i: usize| l.map_or("", |l| l[i].as_str());
                    let mut t = get(level).to_string();
                    let letter = get(0).chars().all(char::is_alphabetic);
                    if s.caps && letter {
                        t = get(level ^ 1).into();
                    }
                    ui.text(k, &t, font(h * 0.37).medium().color(ink), Al::Center);
                    // What Shift would write, on keys where that is not the capital
                    if !letter && level == 0 {
                        ui.text(r(k.x, k.y + 3., k.w - 6., h * 0.26), get(1), font(h * 0.21).color(ink.a(0.5)), Al::Right);
                    }
                }
                t if t.len() <= 6 && t != "shift" => ui.text(k, t, font(h * 0.26).medium().color(ink), Al::Center),
                g => ui.glyph(k, g, h * 0.42, ink),
            }
        }
    }
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["toggle"] => toggle_screen(a),
        ["show"] => show(a),
        ["hide"] => hide(a),
        _ => return None,
    }
    Some(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes() {
        assert_eq!(["English (US)", "German", "Arabic (Morocco)"].map(code), ["US", "GE", "AR"]);
        assert!(ROWS.iter().all(|r| (r.iter().map(|k| k.1).sum::<f32>() - UNITS).abs() < 0.01));
    }
    #[test]
    fn german() {
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let Some(k) = xkb::Keymap::new_from_names(&ctx, "", "", "us,de", "", None, xkb::KEYMAP_COMPILE_NO_FLAGS) else { return };
        let map = k.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1);
        assert_eq!(labels(&map, 0)[&21][..2], ["y", "Y"]);
        assert_eq!(labels(&map, 1)[&21][..2], ["z", "Z"]);
        assert_eq!((labels(&map, 1)[&16][2].as_str(), labels(&map, 1)[&13][0].as_str()), ("@", "´"));
    }
}
