//! Control Center: the panel and its pages, and the Wi-Fi, Bluetooth and Control Center icons in the bar
use crate::{app::{App, Spec}, audio, bar, bright, dbus::{self, Props, get}, gfx::*, ipc::Answer, media, net, panel, sys, ui::*};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym as K};
use std::{collections::HashMap, rc::Rc};

#[derive(Default)]
pub struct State {
    /// Right edge of each icon in the bar, by item and output
    at: HashMap<(&'static str, String), f32>,
    /// Opened from its own icon: that page alone, with no way back
    solo: bool,
    /// At the right (or left) side of the screen instead of on the bar
    side: Option<bool>,
    /// "", "wifi", "bluetooth" or "sound"
    page: String,
    /// Network waiting for its password, and whether the last one was wrong
    asking: Option<(String, bool)>,
    password: Option<Input>,
    scroll: f32,
    /// App whose devices are listed
    unfold: Option<(u64, bool)>,
    tints: HashMap<&'static str, Tween>,
    drag: Option<Drag>,
    scans: Option<RegistrationToken>,
    /// "power-saver", "balanced", "performance"; empty without a power daemon
    pub profile: String,
    profiles: Vec<String>,
}
#[derive(Clone, Copy)]
struct Drag {
    x: f32,
    moved: bool,
    icon: bool,
}
const NAME: &str = "controlCenter";

// ---- power mode
const PPD: (&str, &str, &str) = ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles", "net.hadess.PowerProfiles");
pub fn start(a: &mut App) {
    let Some(c) = a.s.dbus.system.clone() else { return };
    let conn = c.clone();
    let wish = dbus::reader(&a.tx, 20, move |_| dbus::all(&conn, PPD.0, PPD.1, PPD.2).unwrap_or_default(), |a, p| {
        a.s.control.profile = get(&p, "ActiveProfile").unwrap_or_default();
        a.s.control.profiles = get::<Vec<Props>>(&p, "Profiles").unwrap_or_default().iter().filter_map(|p| get(p, "Profile")).collect();
        a.redraw(NAME);
        a.redraw("settings");
    });
    let _ = wish.send(1);
    dbus::watch(&c, &a.tx, &format!("type='signal',interface='org.freedesktop.DBus.Properties',path='{}'", PPD.1), move |_, _| wish.send(1).is_ok());
}
fn next_profile(a: &mut App) {
    let s = &a.s.control;
    let i = s.profiles.iter().position(|p| *p == s.profile).map_or(0, |i| i + 1);
    let (Some(p), Some(c)) = (s.profiles.get(i % s.profiles.len().max(1)).cloned(), a.s.dbus.system.clone()) else { return };
    a.bg(move || dbus::set(&c, PPD.0, PPD.1, PPD.2, "ActiveProfile", p.into()), |_, r| if let Err(e) = r { eprintln!("power profile: {e}") });
}

// ---- opening and pages
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["toggle"] if a.popup() == NAME => a.close_popup(),
        ["toggle"] => open(a, "", "", "control"),
        ["open", p @ ("main" | "wifi" | "bluetooth" | "sound")] => open(a, "", if *p == "main" { "" } else { p }, "control"),
        ["close"] => if a.popup() == NAME { a.close_popup() },
        _ => return None,
    }
    Some(String::new())
}
/// `from`: the bar item it hangs under
fn open(a: &mut App, output: &str, page: &str, from: &'static str) {
    if a.popup() != NAME {
        let out = if output.is_empty() { a.focused_output() } else { output.into() };
        // Its right edge under the icon, wherever that is in the bar
        let screen = a.out(&out).w as f32;
        let right = if bar::items(a).iter().any(|i| i == from) { a.s.control.at.get(&(from, out.clone())).copied() } else { None }.unwrap_or(screen - 8.);
        let (anchor, margin) = bar::hang((right - W).min(screen - W - 8.).max(8.), 6., PAD);
        // The icons of Wi-Fi and the like keep their small popups.
        a.s.control.side = if from == "control" { panel::place(a, "control") } else { None };
        let (spec, dim) = match a.s.control.side {
            Some(s) => (panel::spec(a, "control", s, NAME, &out, view), panel::dim(a, "control")),
            None => (Spec { anchor, margin, fade: 120, size: ((W + 2. * PAD) as u32, 400), ..Spec::layer(NAME, &out, view) }, 0.),
        };
        a.open_popup(spec.keys(key), dim, Some(|a| {
            go(a, "");
            a.s.control.drag = None;
            a.redraw("bar");
        }));
        a.s.control.tints.clear();
        media::want_art(a);
        a.redraw("bar");
    }
    a.s.control.solo = from != "control";
    go(a, page);
}
/// A click on an icon of the bar: its popup, or closed when that one is showing
fn click(a: &mut App, out: &str, page: &str, from: &'static str) {
    let same = a.popup() == NAME && a.s.control.solo == (from != "control") && (page.is_empty() || a.s.control.page == page);
    a.close_popup();
    if !same {
        open(a, out, page, from);
    }
}
fn go(a: &mut App, page: &str) {
    let s = &mut a.s.control;
    let old = std::mem::replace(&mut s.page, page.into());
    (s.scroll, s.unfold) = (0., None);
    forget_password(a);
    let mut t = a.s.control.scans.take();
    a.cancel(&mut t);
    if page == "wifi" {
        scans(a);
    }
    // Look for new devices only while they are showing.
    if old != page && (old == "bluetooth" || page == "bluetooth") {
        net::discover(a, page == "bluetooth");
    }
    a.redraw(NAME);
}
fn scans(a: &mut App) {
    net::scan(a);
    a.s.control.scans = Some(a.after(15_000, scans));
}
pub fn bt_started(a: &mut App) {
    if a.s.control.page == "bluetooth" {
        net::discover(a, true);
    }
}
/// Asks for a password if the panel is open
pub fn ask(a: &mut App, ssid: &str, wrong: bool) -> bool {
    if a.popup() != NAME {
        return false;
    }
    if a.s.control.page != "wifi" {
        go(a, "wifi");
    }
    a.s.control.asking = Some((ssid.into(), wrong));
    a.s.control.password = Some(Input::secret());
    a.redraw(NAME);
    true
}
fn forget_password(a: &mut App) {
    a.s.control.asking = None;
    if let Some(mut i) = a.s.control.password.take() {
        i.clear();
    }
    a.redraw(NAME);
}
fn long_enough(a: &App) -> bool {
    a.s.control.password.as_ref().is_some_and(|i| i.text.chars().count() >= 8)
}
fn submit(a: &mut App) {
    if !long_enough(a) {
        return;
    }
    if let (Some((ssid, _)), Some(mut i)) = (a.s.control.asking.take(), a.s.control.password.take()) {
        net::join(a, &ssid, Some(&i.text));
        i.clear();
    }
}
fn key(a: &mut App, _: u32, k: &Key) {
    let asking = a.s.control.asking.is_some();
    match k.sym {
        K::Escape if asking => forget_password(a),
        K::Escape if !a.s.control.page.is_empty() && !a.s.control.solo => go(a, ""),
        K::Escape => a.close_popup(),
        K::Return | K::KP_Enter if asking => submit(a),
        _ => if let Some(i) = &mut a.s.control.password {
            i.key(k);
        },
    }
}
/// Closes the panel and does something once it is out of sight
fn leave_to(a: &mut App, args: &'static [&'static str]) {
    a.close_popup();
    a.after(170, move |a| crate::ipc::shell(a, args));
}

// ---- bar
pub fn wifi_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let n = &a.s.net;
    let icon = if n.wired { "lan" } else if !n.wifi_on { "wifi_off" } else if n.ssid.is_empty() { "wifi_find" } else { net::wifi_icon(n.signal) };
    status(a, ui, right, "wifi", "wifi", icon)
}
pub fn bluetooth_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let n = &a.s.net;
    if !n.bt_present {
        return right;
    }
    let icon = if !n.bt_on { "bluetooth_disabled" } else if n.devices.iter().any(|d| d.connected) { "bluetooth_connected" } else { "bluetooth" };
    status(a, ui, right, "bluetooth", "bluetooth", icon)
}
fn status(a: &mut App, ui: &mut Ui, right: f32, id: &'static str, page: &'static str, icon: &str) -> f32 {
    let (left, w) = (right - 27., 27.);
    let out = ui.out.clone();
    a.s.control.at.insert((id, out.clone()), right);
    let active = is_alone(a, page);
    bar::button(ui, left, w, active, move |a, _| click(a, &out, page, id));
    ui.glyph(r(left + 5., 0., 17., bar::height()), icon, 17., ui.th.ink);
    left
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let w = 29.;
    let left = right - w;
    let out = ui.out.clone();
    a.s.control.at.insert(("control", out.clone()), right);
    let active = a.popup() == NAME && !a.s.control.solo;
    bar::button(ui, left, w, active, move |a, _| click(a, &out, "", "control"));
    ui.scroll(r(left, 0., w, bar::height()), |a, dy| audio::step(a, -dy / 48. * 0.02));
    let (ink, x) = (ui.th.ink, left + 7.);
    // The macOS glyph: two switches, one on and one off
    let hole = if ui.th.light { Col::WHITE } else { Col::hex(0x2a1512) };
    let (top, low) = (r(x, bar::height() / 2. - 8., 15., 7.), r(x, bar::height() / 2. + 1., 15., 7.));
    ui.c.border(top, 3.5, 1.2, ink);
    ui.c.rect(r(x + 2., top.cy() - 1.7, 3.4, 3.4), 1.7, ink);
    ui.c.rect(low, 3.5, ink);
    ui.c.rect(r(x + 9.6, low.cy() - 1.7, 3.4, 3.4), 1.7, hole);
    left
}

// ---- panel
const PAD: f32 = 26.; // room for the shadow
const W: f32 = 330.;
const GAP: f32 = 10.;
thread_local! {
    /// Left edge and width of what is on the panel; it is wider at the side of the screen
    static AT: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((PAD + 12., W - 24.)) };
}
fn left() -> f32 {
    AT.get().0
}
fn inner() -> f32 {
    AT.get().1
}
fn half() -> f32 {
    (inner() - GAP) / 2.
}
fn quarter() -> f32 {
    (inner() - 3. * GAP) / 4.
}

fn view(a: &mut App, ui: &mut Ui) {
    if let Some(s) = a.s.control.side {
        return side(a, ui, s);
    }
    AT.set((PAD + 12., W - 24.));
    let (x, y) = (PAD + 12., PAD + 12.);
    let page = a.s.control.page.clone();
    let asking = a.s.control.asking.clone();
    let rows = if asking.is_some() { vec![] } else { rows(a, &page) };
    let h = 24. + match (&asking, page.as_str()) {
        (Some(q), _) => ask_height(ui, q),
        (_, "") => main_height(a),
        (_, "sound") => 38. + sound_height(a).min(sound_most(a, ui)) + 42.,
        _ => 30. + 8. + list_height(rows.len()) + 42.,
    };
    ui.resize(W + 2. * PAD, h + 2. * PAD);
    let b = r(PAD, PAD, W, h);
    ui.input_only(vec![b]);
    ui.panel(b, 24.);
    match (asking, page.as_str()) {
        (Some(q), _) => ask_view(a, ui, x, y, &q),
        (_, "") => main(a, ui, x, y),
        (_, "sound") => sound(a, ui, x, y),
        _ => list(a, ui, x, y, &page, rows),
    }
}
/// As high as the screen: who is here, the switches, and all of the sound below
fn side(a: &mut App, ui: &mut Ui, right: bool) {
    let old = ui.th;
    let (b, _) = panel::frame(a, ui, "control", right);
    let (x, mut y) = (b.x + 16., b.y + 16.);
    AT.set((x, b.w - 32.));
    let name = crate::settings::user_name();
    crate::settings::draw_avatar(a, ui, r(x, y, 40., 40.), &name);
    let th = ui.th;
    ui.text(r(x + 52., y + 2., b.w - 210., 20.), &name, font(15.).bold(), Al::Left);
    ui.text(r(x + 52., y + 22., b.w - 210., 16.), &bar::time("%A, %-d %B", None), font(12.).color(th.dim()), Al::Left);
    let keys: [(&str, fn(&mut App)); 3] = [("settings", |a| leave_to(a, &["settings", "open", "control"])), ("lock", |a| leave_to(a, &["lock", "lock"])), ("power_settings_new", |a| { a.close_popup(); crate::dialogs::show(a, "shutdown") })];
    for (i, (icon, f)) in keys.into_iter().enumerate() {
        let k = r(x + inner() - 34. * (3 - i) as f32 + 2., y + 4., 32., 32.);
        ui.c.rect(k.inset(1.), 15., th.ink.a(0.08));
        ui.icon_button(k, icon, 18., true, f);
    }
    y += 56.;
    let page = a.s.control.page.clone();
    match (a.s.control.asking.clone(), page.as_str()) {
        (Some(q), _) => ask_view(a, ui, x, y, &q),
        (_, "") if main_height(a) > b.bottom() - 12. - y => {
            // More than fits on a small screen: it scrolls, and there is no room for the mixer.
            let area = r(b.x, y, b.w, b.bottom() - 12. - y);
            a.s.control.scroll = a.s.control.scroll.clamp(0., main_height(a) - area.h);
            ui.list(area, |a, dy| {
                a.s.control.scroll += dy;
                a.redraw(NAME);
            });
            ui.set_clip(Some((area, 0.)));
            let from = a.s.control.scroll;
            main(a, ui, x, y - from);
            ui.set_clip(None);
        }
        (_, "") => {
            main(a, ui, x, y);
            y += main_height(a) + GAP;
            // Devices and apps, where there is room for more than a glimpse
            let room = b.bottom() - 16. - y;
            if a.store.bool("control", "mixer", true) && room > 170. {
                mixer(a, ui, x, y, room);
            }
        }
        (_, "sound") => sound(a, ui, x, y),
        _ => {
            let rows = rows(a, &page);
            list(a, ui, x, y, &page, rows)
        }
    }
    ui.th = old;
}
/// 0..1, following a switch
fn tint(a: &mut App, ui: &mut Ui, id: &'static str, on: bool) -> f32 {
    let to = on as u8 as f32;
    let t = a.s.control.tints.entry(id).or_insert(Tween::still(to));
    t.go(to, 150, Ease::Out);
    let t = *t;
    ui.tween(&t)
}

struct Toggle {
    id: &'static str,
    icon: &'static str,
    status: String,
    on: bool,
    /// Page behind the text
    page: &'static str,
    flip: fn(&mut App),
}
/// Round icon with title and status. The icon switches, the text opens the details.
fn toggle(a: &mut App, ui: &mut Ui, x: f32, y: f32, w: f32, t: Toggle) {
    let (th, b) = (ui.th, r(x, y, w, 34.));
    let (page, flip) = (t.page, t.flip);
    let over = ui.click(b, move |a| if page.is_empty() { flip(a) } else { go(a, page) });
    let d = r(x, y + 1., 32., 32.);
    let hot = ui.click(d, flip);
    let k = tint(a, ui, t.id, t.on);
    let c = th.ink.a(if hot { 0.24 } else { 0.15 }).mix(th.primary, k);
    ui.c.rect(if hot && ui.held(d) { d.inset(1.3) } else { d }, 16., c);
    ui.glyph(d, t.icon, 18., th.ink.mix(th.on, k));
    let tw = w - 41. - if page.is_empty() { 0. } else { 14. };
    ui.text(r(x + 41., y + 1., tw, 17.), t.id, font(13.).semi(), Al::Left);
    ui.text(r(x + 41., y + 18., tw, 14.), &t.status, font(11.).color(th.ink.a(0.55)), Al::Left);
    if !page.is_empty() {
        ui.glyph(r(b.right() - 16., y, 16., 34.), "chevron_right", 16., th.ink.a(if over { 0.9 } else { 0.35 }));
    }
}
fn square(a: &mut App, ui: &mut Ui, b: R, id: &'static str, icon: &str, on: bool, f: fn(&mut App)) {
    let th = ui.th;
    let over = ui.click(b, f);
    let s = if over && ui.held(b) { b.inset(1.7) } else { b };
    ui.card(s, 16.);
    let k = tint(a, ui, id, on);
    ui.c.rect(s, 16., th.ink.a(if over { 0.08 } else { 0. }).mix(th.primary, k));
    let ink = th.ink.mix(th.on, k);
    let f = font(10.).medium().line(11.).color(ink);
    // With large text a long word would break in the middle.
    let widest = id.split(' ').map(|s| ui.width(s, f)).fold(0., f32::max);
    let f = Font { size: f.size * ((b.w - 9.) / widest).min(1.), ..f };
    let h = ui.height(id, f, b.w - 8., 2);
    let y = b.cy() - (23. + h) / 2.;
    ui.glyph(r(b.x, y, b.w, 20.), icon, 20., ink);
    ui.para(b.x + 4., y + 23., b.w - 8., id, f, 2, Al::Center);
}
/// A thick slider with its icon inside
fn slider(ui: &mut Ui, y: f32, title: &str, icon: &str, v: f32, page: &'static str, set: fn(&mut App, f32), tap: Option<fn(&mut App)>) {
    let (th, b) = (ui.th, r(left(), y, inner(), 66.));
    ui.card(b, 16.);
    ui.text(r(b.x + 13., y + 8., 200., 18.), title, font(13.).semi(), Al::Left);
    if !page.is_empty() {
        let over = ui.click(r(b.x, y, b.w, 29.), move |a| go(a, page));
        ui.glyph(r(b.right() - 25., y + 9., 16., 16.), "chevron_right", 16., th.ink.a(if over { 0.9 } else { 0.35 }));
    }
    let t = r(b.x + 12., y + 33., b.w - 24., 22.);
    ui.c.rect(t, 11., th.ink.a(0.13));
    let fill = r(t.x, t.y, 22. + (t.w - 22.) * v.clamp(0., 1.), 22.);
    let m = matches!(th.kit, Kit::Material | Kit::Omarchy);
    ui.c.rect(fill, 11., if m { th.primary } else { Col::WHITE });
    ui.c.border(fill, 11., 1., Col::BLACK.a(if m { 0. } else { 0.12 }));
    ui.glyph(r(t.x + 4., t.y, 14., 22.), icon, 14., if m { th.on } else { Col::hex(0x5b5b60) });
    let at = move |x: f32| ((x - t.x - 11.) / (t.w - 22.)).clamp(0., 1.);
    ui.on(t.inset(-4.), move |a, e| match e.what {
        What::Press(1) => {
            // The icon mutes on a plain click; dragging from it still slides.
            let icon = tap.is_some() && e.x < t.x + 22.;
            a.s.control.drag = Some(Drag { x: e.x, moved: false, icon });
            if !icon {
                set(a, at(e.x));
            }
        }
        What::Drag => if let Some(d) = &mut a.s.control.drag {
            d.moved |= (e.x - d.x).abs() > 3.;
            if d.moved || !d.icon {
                set(a, at(e.x));
            }
        },
        What::Release(1, _) => if let (Some(Drag { moved: false, icon: true, .. }), Some(f)) = (a.s.control.drag.take(), tap) {
            f(a);
        },
        What::Scroll(_, dy) => set(a, (v - dy / 48. * 0.02).clamp(0., 1.)),
        _ => {}
    });
}
/// `v`: where on the slider
fn set_volume(a: &mut App, v: f32) {
    if v > 0. && a.s.audio.muted {
        audio::set_mute(a, false, false);
    }
    audio::set_volume(a, v * audio::full(a), false);
}

/// `control.tiles` in the settings; all of them by default
fn shown(a: &App, id: &str) -> bool {
    a.store.get("control", "tiles").as_array().is_none_or(|l| l.iter().any(|t| t == id))
}
/// Layouts of the first page
pub const LOOKS: [(&str, &str); 4] = [("cards", "Cards"), ("tiles", "Wide tiles"), ("buttons", "Buttons"), ("circles", "Circles")];
fn look(a: &App) -> &'static str {
    let own = a.store.str("control", "look", "theme");
    LOOKS.iter().find(|l| l.0 == own).map_or(match a.theme.style {
        "android17" | "material" | "chromeos" | "gnome" | "ubuntu" | "elementary" => "tiles",
        "fluent" | "windows10" | "plasma" => "buttons",
        _ => "cards",
    }, |l| l.0)
}
/// Columns, and the height of one with the space below it
fn grid(look: &str) -> (usize, f32) {
    match look { "tiles" => (2, 60.), "buttons" => (3, 76.), _ => (4, 80.) }
}
fn player_height(art: bool) -> f32 {
    if art { 118. } else { 64. }
}
fn art(a: &App) -> bool {
    a.store.str("control", "player", "row") == "art"
}
fn main_height(a: &App) -> f32 {
    let (on, n) = (|id| shown(a, id), |l: &[&str]| l.iter().filter(|i| shown(a, i)).count() as f32);
    let left = n(&["wifi", "bluetooth", "power"]);
    let focus = if on("focus") { 65. } else { 0. };
    let squares = if n(&["dark", "night"]) > 0. { 65. } else { 0. };
    let gap = if focus > 0. && squares > 0. { GAP } else { 0. };
    let top = (if left > 0. { 14. + 42. * left } else { 0. }).max(focus + gap + squares);
    let mut h = if top > 0. { top + GAP } else { 0. };
    let look = look(a);
    if look != "cards" {
        let (cols, row) = grid(look);
        h = toggles(a).len().div_ceil(cols) as f32 * row;
    }
    for (is, size) in [(on("display") && a.s.bright.present, 66.), (on("sound"), 66.), (on("media"), player_height(art(a)))] {
        h += if is { size + GAP } else { 0. };
    }
    if look == "cards" { h + 62. } else { h - GAP }
}
/// Every switch, in their order; those switched off in the settings are left out.
fn toggles(a: &App) -> Vec<Toggle> {
    let n = &a.s.net;
    let status = if !n.wifi_on { "Off".into() } else if n.ssid.is_empty() { "Not Connected".into() } else { n.ssid.clone() };
    let wifi = Toggle { id: "Wi-Fi", icon: if n.wifi_on { "wifi" } else { "wifi_off" }, status, on: n.wifi_on, page: "wifi", flip: |a| net::set_wifi(a, !a.s.net.wifi_on) };
    let linked: Vec<&net::Bt> = n.devices.iter().filter(|d| d.connected).collect();
    let status = match linked.len() {
        _ if !n.bt_present => "Unavailable".into(),
        _ if !n.bt_on => "Off".into(),
        0 => "On".into(),
        1 => linked[0].name.clone(),
        n => format!("{n} devices"),
    };
    let bt = Toggle { id: "Bluetooth", icon: if n.bt_on { "bluetooth" } else { "bluetooth_disabled" }, status, on: n.bt_on, page: "bluetooth", flip: |a| net::set_bt(a, !a.s.net.bt_on) };
    let p = a.s.control.profile.as_str();
    let (icon, status) = match p {
        "power-saver" => ("energy_savings_leaf", "Low Power"),
        "performance" => ("bolt", "High Power"),
        "" => ("balance", "Unavailable"),
        _ => ("balance", "Automatic"),
    };
    let power = Toggle { id: "Power Mode", icon, status: status.into(), on: !matches!(p, "" | "balanced"), page: "", flip: next_profile };
    let plain = |id, icon, on, flip| Toggle { id, icon, status: if on { "On" } else { "Off" }.into(), on, page: "", flip };
    let once = |id, icon, flip| Toggle { id, icon, status: String::new(), on: false, page: "", flip };
    let focus = a.store.bool("notifications", "focus", false);
    let focus = Toggle { id: "Focus", icon: "bedtime", status: if focus { "Do Not Disturb" } else { "Off" }.into(), on: focus, page: "", flip: |a| {
        let on = !a.store.bool("notifications", "focus", false);
        a.set("notifications", "focus", on.into());
    } };
    [
        ("wifi", wifi), ("bluetooth", bt), ("power", power), ("focus", focus),
        ("dark", plain("Dark Mode", "contrast", !a.theme.light, |a| sys::set_light(a, !a.theme.light))),
        ("night", plain("Night Shift", "wb_twilight", a.s.sys.night.is_some(), |a| {
            sys::set_night(a, a.s.sys.night.is_none());
            a.redraw(NAME);
        })),
        ("awake", plain("Keep Awake", "coffee", a.s.sys.awake, |a| sys::set_awake(a, !a.s.sys.awake))),
        ("screenshot", once("Screenshot", "screenshot_region", |a| leave_to(a, &["screenshot", "toolbar"]))),
        ("", once("Lock", "lock", |a| leave_to(a, &["lock", "lock"]))),
        ("", once("Settings", "settings", |a| leave_to(a, &["settings", "toggle"]))),
    ].into_iter().filter(|t| t.0.is_empty() || shown(a, t.0)).map(|t| t.1).collect()
}
/// All switches alike, in 2, 3 or 4 columns; returns where they end.
fn switches(a: &mut App, ui: &mut Ui, x: f32, y: f32, look: &str) -> f32 {
    let th = ui.th;
    let (cols, row) = grid(look);
    let w = (inner() - 8. * (cols - 1) as f32) / cols as f32;
    let list = toggles(a);
    let rows = list.len().div_ceil(cols);
    for (i, t) in list.into_iter().enumerate() {
        let b = r(x + (i % cols) as f32 * (w + 8.), y + (i / cols) as f32 * row, w, row);
        let k = tint(a, ui, t.id, t.on);
        let (page, flip) = (t.page, t.flip);
        let fill = |over: bool| th.ink.a(if over { 0.2 } else { 0.12 }).mix(th.primary, k);
        let ink = th.ink.mix(th.on, k);
        if look == "tiles" {
            let b = r(b.x, b.y, b.w, 52.);
            let over = ui.click(b, flip);
            let s = if over && ui.held(b) { b.inset(1.5) } else { b };
            // Android and GNOME: round while off, squarer when on
            ui.c.rect(s, if th.bold { 26. - 10. * k } else { 26. }, fill(over));
            ui.glyph(r(b.x + 12., b.y, 22., b.h), t.icon, 20., ink);
            let tw = b.w - 42. - if page.is_empty() { 8. } else { 30. };
            let two = !t.status.is_empty();
            ui.text(r(b.x + 42., b.y + if two { 9. } else { 17. }, tw, 18.), t.id, font(12.5).semi().color(ink), Al::Left);
            ui.text(r(b.x + 42., b.y + 27., tw, 14.), &t.status, font(10.5).color(ink.a(0.7)), Al::Left);
            if !page.is_empty() {
                let q = r(b.right() - 30., b.y, 30., b.h);
                let over = ui.click(q, move |a| go(a, page));
                ui.glyph(q, "chevron_right", 16., ink.a(if over { 1. } else { 0.6 }));
            }
            continue;
        }
        let round = look == "circles";
        let c = if round { r(b.cx() - 24., b.y, 48., 48.) } else { r(b.x, b.y, b.w, 44.) };
        let split = !page.is_empty() && !round;
        let part = if split { r(c.x, c.y, c.w - 32., c.h) } else { c };
        let over = ui.click(part, flip);
        ui.c.rect(if over && ui.held(part) { c.inset(1.5) } else { c }, if round { 24. } else { 8. }, fill(over));
        if !round {
            ui.c.border(c, 8., 1., th.ink.a(0.08));
        }
        ui.glyph(part, t.icon, if round { 22. } else { 19. }, ink);
        if split {
            let q = r(part.right(), c.y, 32., c.h);
            let over = ui.click(q, move |a| go(a, page));
            ui.c.rect(r(q.x, q.y + 8., 1., q.h - 16.), 0., ink.a(0.2));
            ui.glyph(q, "chevron_right", 16., ink.a(if over { 1. } else { 0.7 }));
        }
        let l = r(b.x - 3., c.bottom() + 4., b.w + 6., 15.);
        let over = !page.is_empty() && ui.click(l, move |a| go(a, page));
        let name = if matches!(t.page, "wifi" | "bluetooth") && t.on && !matches!(t.status.as_str(), "On" | "Not Connected") { &t.status } else { t.id };
        ui.text(l, name, font(10.5).medium().color(th.ink.a(if over { 1. } else { 0.8 })), Al::Center);
    }
    y + rows as f32 * row
}
fn main(a: &mut App, ui: &mut Ui, x: f32, mut y: f32) {
    let bottom = y + main_height(a);
    let look = look(a);
    if look != "cards" {
        y = switches(a, ui, x, y, look);
        return sliders(a, ui, x, y);
    }
    let mut list = toggles(a);
    let mut rest = list.split_off(list.iter().take_while(|t| matches!(t.id, "Wi-Fi" | "Bluetooth" | "Power Mode")).count());
    let x2 = if list.is_empty() { x } else { x + half() + GAP };
    let left = if list.is_empty() { 0. } else { 14. + 42. * list.len() as f32 };
    if left > 0. {
        ui.card(r(x, y, half(), left), 16.);
    }
    for (i, t) in list.into_iter().enumerate() {
        toggle(a, ui, x + 11., y + 11. + 42. * i as f32, half() - 20., t);
    }

    let mut right = 0.;
    if rest.first().is_some_and(|t| t.id == "Focus") {
        ui.card(r(x2, y, half(), 65.), 16.);
        toggle(a, ui, x2 + 11., y + 15.5, half() - 20., rest.remove(0));
        right = 65. + GAP;
    }
    let mut sx = x2;
    while rest.first().is_some_and(|t| matches!(t.id, "Dark Mode" | "Night Shift")) {
        let t = rest.remove(0);
        square(a, ui, r(sx, y + right, quarter(), 65.), t.id, t.icon, t.on, t.flip);
        sx += quarter() + GAP;
    }
    if sx > x2 {
        right += 65. + GAP;
    }
    y += left.max(right - GAP).max(0.) + if left.max(right) > 0. { GAP } else { 0. };

    sliders(a, ui, x, y);
    for (n, t) in rest.into_iter().enumerate() {
        square(a, ui, r(x + n as f32 * (quarter() + GAP), bottom - 62., quarter(), 62.), t.id, t.icon, t.on, t.flip);
    }
}
fn sliders(a: &mut App, ui: &mut Ui, x: f32, mut y: f32) {
    if shown(a, "display") && a.s.bright.present {
        slider(ui, y, "Display", "light_mode", a.s.bright.level, "", |a, v| bright::set(a, v, false), None);
        y += 76.;
    }
    if shown(a, "sound") {
    let v = if a.s.audio.muted { 0. } else { a.s.audio.volume / audio::full(a) };
    slider(ui, y, "Sound", audio::icon(a), v, "sound", set_volume, Some(|a| audio::set_mute(a, !a.s.audio.muted, false)));
    y += 76.;
    }
    if shown(a, "media") {
        let art = art(a);
        player(a, ui, r(x, y, inner(), player_height(art)), art);
    }
}
/// What plays in a card; `art`: larger, in the colours of the cover
pub fn player(a: &mut App, ui: &mut Ui, b: R, art: bool) {
    if art {
        return large_player(a, ui, b);
    }
    let th = ui.th;
    ui.card(b, 16.);
    let p = media::active(a);
    // Beside the buttons: the cover and lyrics in large
    let more = r(b.x, b.y, b.w - 104., b.h);
    if ui.click(more, |a| { a.close_popup(); crate::playing::toggle(a, "", None) }) {
        ui.c.rect(more, 16., th.ink.a(0.05));
    }
    crate::playing::cover(a, ui, r(b.x + 11., b.y + 11., 42., 42.), 9.);
    let title = p.map_or("", |p| p.title.as_str());
    let artist = p.map_or("", |p| p.artist.as_str());
    let (tx, tw) = (b.x + 63., b.w - 63. - 108.);
    let ty = if artist.is_empty() { b.cy() - 9. } else { b.y + 16. };
    ui.text(r(tx, ty, tw, 18.), if title.is_empty() { "Not Playing" } else { title }, font(13.).semi(), Al::Left);
    ui.text(r(tx, ty + 18., tw, 14.), artist, font(11.).color(th.ink.a(0.55)), Al::Left);
    let keys: [(&str, f32, bool, fn(&mut App)); 3] = [
        ("fast_rewind", 21., p.is_some_and(|p| p.can_previous), media::previous),
        (if p.is_some_and(|p| p.playing) { "pause" } else { "play_arrow" }, 27., p.is_some(), media::play_pause),
        ("fast_forward", 21., p.is_some_and(|p| p.can_next), media::next),
    ];
    for (i, (icon, size, ok, f)) in keys.into_iter().enumerate() {
        let k = r(b.right() - 8. - 96. + 32. * i as f32, b.y + 14., 32., 36.);
        let held = ok && ui.click(k, f) && ui.held(k);
        ui.glyph_filled(k, icon, if held { size * 0.85 } else { size }, th.ink.a(if ok { 1. } else { 0.3 }));
    }
}

fn large_player(a: &mut App, ui: &mut Ui, b: R) {
    let old = ui.th;
    crate::playing::glow(a, ui, b, 16.);
    let th = ui.th;
    ui.click(b, |a| { a.close_popup(); crate::playing::toggle(a, "", None) });
    let p = media::active(a).cloned().unwrap_or_default();
    crate::playing::cover(a, ui, r(b.x + 12., b.y + 12., 56., 56.), 10.);
    let (tx, tw) = (b.x + 80., b.w - 92.);
    ui.text(r(tx, b.y + 20., tw, 19.), if p.title.is_empty() { "Not Playing" } else { &p.title }, font(14.).bold(), Al::Left);
    ui.text(r(tx, b.y + 40., tw, 16.), &p.artist, font(12.).color(th.dim()), Al::Left);
    let y = b.y + 74.;
    let keys: [(&str, f32, bool, fn(&mut App)); 3] = [("fast_rewind", 22., p.can_previous, media::previous), (if p.playing { "pause" } else { "play_arrow" }, 30., !p.title.is_empty(), media::play_pause), ("fast_forward", 22., p.can_next, media::next)];
    for (i, (icon, size, ok, f)) in keys.into_iter().enumerate() {
        ui.icon_button(r(b.cx() - 57. + 40. * i as f32, y, 34., 34.), icon, size, ok, f);
    }
    ui.th = old;
}

// ---- lists
struct Row {
    title: String,
    status: String,
    icon: &'static str,
    on: bool,
    lock: bool,
    act: Rc<dyn Fn(&mut App)>,
}
fn rows(a: &App, page: &str) -> Vec<Row> {
    let n = &a.s.net;
    match page {
        "wifi" => n.networks.iter().map(|w| {
            let k = w.clone();
            Row {
                title: w.ssid.clone(),
                status: if n.joining == w.ssid { "Connecting…" } else if w.active { "Connected" } else if w.known { "Saved" } else { "" }.into(),
                icon: net::wifi_icon(w.signal),
                on: w.active,
                lock: w.secure,
                act: Rc::new(move |a| if k.active {
                    net::leave(a)
                } else if k.secure && !k.known {
                    ask(a, &k.ssid, false);
                } else {
                    net::join(a, &k.ssid, None)
                }),
            }
        }).collect(),
        "bluetooth" if n.bt_on => n.devices.iter().map(|d| {
            let (address, on) = (d.address.clone(), !d.connected);
            let status = if n.bt_busy.contains(&d.address) {
                "Working…".into()
            } else if d.connected {
                d.battery.map_or("Connected".into(), |b| format!("Connected, {b}%"))
            } else {
                if d.paired { "Not Connected" } else { "New, click to pair" }.into()
            };
            Row { title: d.name.clone(), status, icon: net::bt_icon(&d.icon), on: d.connected, lock: false, act: Rc::new(move |a| net::bt_connect(a, &address, on)) }
        }).collect(),
        _ => vec![],
    }
}
fn list_height(rows: usize) -> f32 {
    (rows as f32 * 40. + 12.).clamp(46., 330.)
}
fn list(a: &mut App, ui: &mut Ui, x: f32, mut y: f32, page: &str, rows: Vec<Row>) {
    let th = ui.th;
    let dim = th.ink.a(0.55);
    let (title, more, target, on) = match page {
        "wifi" => ("Wi-Fi", "Wi-Fi Settings…", "wifi", a.s.net.wifi_on),
        _ => ("Bluetooth", "Bluetooth Settings…", "bluetooth", a.s.net.bt_on),
    };
    heading(a, ui, x, y, title);
    match page {
        "wifi" => ui.switch(x + inner() - 42., y + 4., on, move |a| net::set_wifi(a, !on)),
        "bluetooth" => ui.switch(x + inner() - 42., y + 4., on, move |a| net::set_bt(a, !on)),
        _ => {}
    }
    y += 38.;

    let b = r(x, y, inner(), list_height(rows.len()));
    ui.card(b, 16.);
    if rows.is_empty() {
        let t = match page {
            _ if !on => format!("{title} is off"),
            "wifi" => "Looking for networks…".into(),
            _ => "Looking for devices…".into(),
        };
        ui.text(b, &t, font(12.).color(dim), Al::Center);
    }
    let area = b.inset(6.);
    let most = (rows.len() as f32 * 40. - area.h).max(0.);
    a.s.control.scroll = a.s.control.scroll.clamp(0., most);
    let top = area.y - a.s.control.scroll;
    ui.set_clip(Some((area, 10.)));
    for (i, row) in rows.into_iter().enumerate() {
        let k = r(area.x, top + 40. * i as f32, area.w, 40.);
        if k.bottom() <= area.y || k.y >= area.bottom() {
            continue;
        }
        let act = row.act;
        if ui.click(k, move |a| act(a)) {
            ui.c.rect(k, 10., th.ink.a(0.09));
        }
        let d = r(k.x + 6., k.y + 6., 28., 28.);
        ui.c.rect(d, 14., if row.on { th.primary } else { th.ink.a(0.13) });
        ui.glyph(d, row.icon, 16., if row.on { th.on } else { th.ink });
        let (tx, tw) = (k.x + 43., k.w - 43. - 28.);
        let ty = if row.status.is_empty() { k.y + 11. } else { k.y + 4. };
        ui.text(r(tx, ty, tw, 18.), &row.title, font(13.), Al::Left);
        ui.text(r(tx, ty + 17., tw, 14.), &row.status, font(11.).color(dim), Al::Left);
        if row.lock {
            ui.glyph(r(k.right() - 21., k.y, 13., 40.), "lock", 13., th.ink.a(0.5));
        }
    }
    ui.set_clip(None);
    ui.list(b, |a, dy| {
        a.s.control.scroll += dy;
        a.redraw(NAME);
    });
    y = b.bottom() + 8.;
    settings_row(ui, x, y, more, target);
}
/// Title of a page, with the way back
fn heading(a: &App, ui: &mut Ui, x: f32, y: f32, title: &str) {
    let th = ui.th;
    if a.s.control.solo {
        ui.text(r(x + 6., y, 180., 30.), title, font(15.).bold(), Al::Left);
    } else {
        let back = r(x, y, 150., 30.);
        let over = ui.click(back, |a| go(a, ""));
        ui.glyph(r(x, y, 20., 30.), "chevron_left", 20., th.ink.a(if over { 1. } else { 0.8 }));
        ui.text(r(x + 26., y, 160., 30.), title, font(15.).bold(), Al::Left);
    }
}
fn settings_row(ui: &mut Ui, x: f32, y: f32, label: &str, page: &'static str) {
    let k = r(x, y, inner(), 34.);
    ui.card(k, 12.);
    let over = ui.click(k, move |a| {
        a.close_popup();
        crate::ipc::shell(a, &["settings", "open", page]);
    });
    ui.c.rect(k, 12., ui.th.ink.a(if over { 0.08 } else { 0. }));
    ui.text(r(x + 13., y, inner() - 26., 34.), label, font(12.), Al::Left);
}

// ---- sound: devices, and each app with its own volume and device
const DEV: f32 = 34.;
const LEVEL: f32 = 34.;
const APP: f32 = 62.;
const HEAD: f32 = 26.;
fn sound_height(a: &App) -> f32 {
    let s = &a.s.audio;
    let part = |n: usize| HEAD + LEVEL + DEV * n as f32 + 8.;
    let open = s.apps.iter().find(|x| Some((x.id, x.input)) == a.s.control.unfold).map_or(0, |x| audio::devices_of(a, x).0.len());
    12. + part(s.outputs.len()) + part(s.inputs.len()) + HEAD + if s.apps.is_empty() { 30. } else { APP * s.apps.len() as f32 } + DEV * open as f32
}
fn sound_most(a: &App, ui: &Ui) -> f32 {
    (a.out(&ui.out).h as f32 - bar::height() - 160.).clamp(200., 560.)
}
/// Mute button and slider
fn level(ui: &mut Ui, b: R, icon: &str, v: f32, full: f32, muted: bool, number: bool, set: impl Fn(&mut App, f32) + 'static, mute: impl Fn(&mut App) + 'static) {
    ui.icon_button(r(b.x, b.cy() - 13., 26., 26.), icon, 17., true, mute);
    let t = r(b.x + 34., b.cy() - 9., b.w - 34. - if number { 40. } else { 4. }, 18.);
    let v = if muted { 0. } else { (v / full).clamp(0., 1.) };
    let knob = ui.slider_look(t, v);
    ui.slide_area(t, v, knob, move |a, k, _| set(a, k));
    // The wheel scrolls the page.
    ui.hits.pop();
    if number {
        let c = ui.th.dim();
        ui.text(r(b.right() - 36., b.y, 36., b.h), &format!("{:.0}%", v * full * 100.), font(11.).color(c), Al::Right);
    }
}
fn device(ui: &mut Ui, k: R, d: &audio::Device, input: bool, on: bool, f: impl Fn(&mut App) + 'static) {
    let th = ui.th;
    if ui.click(k, f) {
        ui.c.rect(k, 9., th.ink.a(0.09));
    }
    let c = r(k.x + 4., k.cy() - 12., 24., 24.);
    ui.c.rect(c, 12., if on { th.primary } else { th.ink.a(0.13) });
    ui.glyph(c, match audio::device_icon(d) { "speaker" if input => "mic", i => i }, 14., if on { th.on } else { th.ink });
    ui.text(r(k.x + 36., k.y, k.w - 42., k.h), &d.label, font(12.5), Al::Left);
}
fn sound(a: &mut App, ui: &mut Ui, x: f32, y: f32) {
    heading(a, ui, x, y, "Sound");
    let most = sound_most(a, ui);
    let bottom = mixer(a, ui, x, y + 38., most);
    settings_row(ui, x, bottom + 8., "Sound Settings…", "sound");
}
/// Devices and apps in a card of at most this height; returns where it ends.
fn mixer(a: &mut App, ui: &mut Ui, x: f32, y: f32, most: f32) -> f32 {
    let number = a.store.bool("sound", "numbers", true);
    let full = sound_height(a);
    let b = r(x, y, inner(), full.min(most));
    ui.card(b, 16.);
    a.s.control.scroll = a.s.control.scroll.clamp(0., full - b.h);
    ui.list(b, |a, dy| {
        a.s.control.scroll += dy;
        a.redraw(NAME);
    });
    ui.set_clip(Some((b.inset(1.), 15.)));
    let (l, w) = (b.x + 10., b.w - 20.);
    let mut y = b.y + 6. - a.s.control.scroll;
    let head = |ui: &mut Ui, y: f32, t: &str| {
        let c = ui.th.dim();
        ui.text(r(l + 4., y, w, HEAD), t, font(11.5).semi().color(c), Al::Left)
    };
    let s = &a.s.audio;
    let (outs, ins, apps) = (s.outputs.clone(), s.inputs.clone(), s.apps.clone());
    head(ui, y, "Output");
    level(ui, r(l, y + HEAD, w, LEVEL), audio::icon(a), s.volume, audio::full(a), s.muted, number, set_volume, |a| audio::set_mute(a, !a.s.audio.muted, false));
    y += HEAD + LEVEL;
    for d in &outs {
        let n = d.name.clone();
        device(ui, r(l, y, w, DEV), d, false, d.current, move |a| audio::choose_output(a, &n));
        y += DEV;
    }
    y += 8.;
    head(ui, y, "Input");
    level(ui, r(l, y + HEAD, w, LEVEL), if s.mic_muted { "mic_off" } else { "mic" }, s.mic, 1., s.mic_muted, number, audio::set_mic, |a| audio::set_mic_mute(a, !a.s.audio.mic_muted, false));
    y += HEAD + LEVEL;
    for d in &ins {
        let n = d.name.clone();
        device(ui, r(l, y, w, DEV), d, true, d.current, move |a| audio::choose_input(a, &n));
        y += DEV;
    }
    y += 8.;
    head(ui, y, "Apps");
    y += HEAD;
    if apps.is_empty() {
        let c = ui.th.dim();
        ui.text(r(l + 4., y, w, 22.), "No app plays or records right now", font(12.).color(c), Al::Left);
    }
    for s in apps {
        let id = (s.id, s.input);
        let open = a.s.control.unfold == Some(id);
        let (devices, at) = audio::devices_of(a, &s);
        let top = r(l, y, w, 30.);
        if ui.click(top, move |a| {
            a.s.control.unfold = (!open).then_some(id);
            a.redraw(NAME);
        }) {
            ui.c.rect(top, 9., ui.th.ink.a(0.09));
        }
        stream_icon(ui, r(l + 3., y + 4., 22., 22.), &s);
        let where_ = at.map_or("", |i| &devices[i].label);
        let (f, small) = (font(12.5).semi(), font(11.).color(ui.th.dim()));
        let nw = ui.width(&s.name, f).min(w * 0.42);
        ui.text(r(l + 34., y, nw + 1., 30.), &s.name, f, Al::Left);
        ui.text(r(l + 42. + nw, y, w - nw - 66., 30.), where_, small, Al::Right);
        ui.glyph(r(l + w - 20., y, 16., 30.), if open { "expand_less" } else { "expand_more" }, 16., ui.th.dim());
        let icon = match (s.input, s.muted) { (true, true) => "mic_off", (true, _) => "mic", (_, true) => "volume_off", _ => "volume_up" };
        let on = !s.muted;
        level(ui, r(l, y + 28., w, 30.), icon, s.volume, 1., s.muted, number, move |a, v| audio::app_volume(a, id, v), move |a| audio::app_mute(a, id, on));
        y += APP;
        for (i, d) in devices.iter().enumerate().filter(|_| open) {
            let n = d.name.clone();
            device(ui, r(l + 14., y, w - 14., DEV), d, s.input, at == Some(i), move |a| audio::app_device(a, id, &n));
            y += DEV;
        }
    }
    ui.set_clip(None);
    b.bottom()
}
pub fn stream_icon(ui: &mut Ui, b: R, s: &audio::Stream) {
    if !s.icons.iter().any(|i| ui.icon(b, i, 1.)) {
        let c = ui.th.ink;
        ui.glyph(b, if s.input { "mic" } else { "music_note" }, b.w * 0.8, c);
    }
}
/// The audio icon in the bar was clicked: the sound page alone
pub fn sound_click(a: &mut App, out: &str, right: f32) {
    a.s.control.at.insert(("sys:volume", out.into()), right);
    click(a, out, "sound", "sys:volume");
}
/// Its page hangs under an icon of its own.
pub fn is_alone(a: &App, page: &str) -> bool {
    a.popup() == NAME && a.s.control.solo && a.s.control.page == page
}

// ---- password
fn ask_title(q: &(String, bool)) -> String {
    format!("{} “{}”", if q.1 { "Wrong password for" } else { "Enter the password for" }, q.0)
}
fn ask_height(ui: &mut Ui, q: &(String, bool)) -> f32 {
    4. + ui.height(&ask_title(q), font(14.).bold(), inner() - 8., 3) + 10. + 34. + 10. + 28.
}
fn ask_view(a: &mut App, ui: &mut Ui, x: f32, y: f32, q: &(String, bool)) {
    let mut y = y + 4.;
    y += ui.para(x + 4., y, inner() - 8., &ask_title(q), font(14.).bold(), 3, Al::Left) + 10.;
    if let Some(i) = &a.s.control.password {
        ui.input(r(x, y, inner(), 34.), i, "Password", true, |_| {});
    }
    y += 44.;
    let (jw, cw) = (ui.button_width("Join"), ui.button_width("Cancel"));
    let ok = long_enough(a);
    ui.button(r(x + inner() - jw, y, jw, 28.), "Join", true, ok, submit);
    ui.button(r(x + inner() - jw - 8. - cw, y, cw, 28.), "Cancel", false, true, forget_password);
}
