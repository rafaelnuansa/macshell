//! Pages about hardware: Wi-Fi, Bluetooth, network, sound, battery, displays
use super::{Page, pictures::{TH, TW, draw_thumb}};
use crate::{app::{App, output}, audio, battery::{self, Look, Sample}, bright, display, gfx::*, net, sys, ui::*};
use serde_json::{Value, json};
use std::{path::Path, rc::Rc};

/// A saved network whose password is shown
pub struct Share {
    ssid: String,
    /// None: still being read, or there is none to show
    found: Option<(Input, qrcodegen::QrCode)>,
    failed: bool,
}
fn share(a: &mut App, ssid: &str) {
    let open = a.s.settings.data.share.take().is_some_and(|s| s.ssid == ssid);
    if open {
        return;
    }
    let id = ssid.to_string();
    a.s.settings.data.share = Some(Share { ssid: id.clone(), found: None, failed: false });
    net::password(a, ssid, move |a, k| {
        let code = k.and_then(|(text, kind)| Some((qrcodegen::QrCode::encode_text(&net::qr_text(&id, kind, &text), qrcodegen::QrCodeEcc::Medium).ok()?, text)));
        if let Some(s) = a.s.settings.data.share.as_mut().filter(|s| s.ssid == id) {
            s.failed = code.is_none();
            s.found = code.map(|(qr, text)| (Input { text, ..Input::secret() }, qr));
        }
        a.redraw("settings");
    });
}
impl Drop for Share {
    fn drop(&mut self) {
        // Wipes the password
        if let Some((i, _)) = &mut self.found { i.clear() }
    }
}
const QR: f32 = 168.;
fn share_row(p: &mut Page, ssid: &str) {
    if p.a.s.settings.data.share.as_ref().is_some_and(|s| s.ssid == ssid) {
        p.custom("", |_, _| QR + 28., draw_share).under();
    }
}
fn draw_share(a: &mut App, ui: &mut Ui, b: R) {
    let th = ui.th;
    let Some(s) = &a.s.settings.data.share else { return };
    let Some((key, qr)) = &s.found else {
        let t = if s.failed { "There is no password to share for this network" } else { "Reading the password…" };
        return ui.text(b, t, font(13.).color(th.dim()), Al::Center);
    };
    // White with a wide edge in every theme: cameras need it. Whole pixels keep it sharp.
    let n = qr.size();
    let dot = (QR * ui.c.s / (n + 8) as f32).floor().max(1.) / ui.c.s;
    let side = dot * (n + 8) as f32;
    let at = |v: f32| (v * ui.c.s).round() / ui.c.s;
    let w = r(at(b.x + 14.), at(b.cy() - side / 2.), side, side);
    ui.c.rect(w, 0., Col::WHITE);
    for y in 0..n {
        for x in (0..n).filter(|x| qr.get_module(*x, y)) {
            ui.c.rect(r(w.x + (x + 4) as f32 * dot, w.y + (y + 4) as f32 * dot, dot, dot), 0., Col::BLACK);
        }
    }
    let x = w.right() + 22.;
    let wide = b.right() - x - 14.;
    ui.text(r(x, b.y + 24., wide, 20.), &format!("Join “{}”", s.ssid), font(14.).semi(), Al::Left);
    ui.para(x, b.y + 46., wide, "Point the camera of a phone at the code. Anyone who can see it can join.", font(12.).color(th.dim()), 3, Al::Left);
    if key.text.is_empty() {
        return ui.text(r(x, b.y + 108., wide, 18.), "This network needs no password", font(12.), Al::Left);
    }
    ui.text(r(x, b.y + 102., wide, 16.), "Password", font(11.5).color(th.dim()), Al::Left);
    let f = r(x, b.y + 121., wide.min(300.), 32.);
    ui.c.rect(f, 8., th.ink.a(0.07));
    let hidden = key.secret;
    ui.input_text(r(f.x + 11., f.y, f.w - 50., f.h), key, "", font(13.).mono(), false);
    ui.icon_button(r(f.right() - 31., f.y + 2., 28., 28.), if hidden { "visibility" } else { "visibility_off" }, 17., true, |a| {
        if let Some((k, _)) = a.s.settings.data.share.as_mut().and_then(|s| s.found.as_mut()) { k.secret = !k.secret }
        a.redraw("settings");
    });
}
/// Forget and Share, for a network with a saved password
fn saved(ssid: &str) -> Vec<(&'static str, bool, super::Do<()>)> {
    let (f, s) = (ssid.to_string(), ssid.to_string());
    vec![("Forget", false, Rc::new(move |a, _| net::forget(a, &f))), ("Share", false, Rc::new(move |a, _| share(a, &s)))]
}
pub fn wifi(p: &mut Page) {
    let s = &p.a.s.net;
    let (on, ssid, error, joining, scanning, list) = (s.wifi_on, s.ssid.clone(), s.error.clone(), s.joining.clone(), s.scanning, s.networks.clone());
    p.group("");
    p.switch_by("Wi-Fi", on, net::set_wifi).icon("wifi");
    if !error.is_empty() {
        p.foot(error);
    }
    if !on {
        return;
    }
    if !ssid.is_empty() {
        let known = list.iter().any(|w| w.ssid == ssid && w.known);
        let mut l = if known { saved(&ssid) } else { vec![] };
        l.push(("Disconnect", false, Rc::new(|a, _| net::leave(a))));
        p.group("");
        p.buttons(ssid.clone(), l).note("Connected").icon("wifi").words("password qr code share");
        share_row(p, &ssid);
    }
    p.group("Networks");
    for w in list.iter().filter(|w| w.ssid != ssid) {
        let (id, bars) = (w.ssid.clone(), match w.signal { 67.. => "Strong", 34.. => "Medium", _ => "Weak" });
        let about = format!("{bars} signal{}{}", if w.secure { ", secured" } else { "" }, if w.known { ", saved" } else { "" });
        let icon = net::wifi_icon(w.signal);
        if joining == w.ssid {
            p.text(&w.ssid, "Connecting…").note(about).icon(icon);
        } else if w.secure && !w.known {
            if p.a.s.settings.data.join == w.ssid {
                p.field(&w.ssid, "", "Password", move |a, t| {
                    a.s.settings.data.join.clear();
                    net::join(a, &id, Some(&t));
                }).secret().note(about).icon(icon);
            } else {
                p.button(&w.ssid, "Connect", move |a| {
                    a.s.settings.data.join = id.clone();
                    super::edit(a, format!("Networks/{id}"), "", true);
                }).note(about).icon(icon);
            }
        } else {
            let mut l = if w.known { saved(&w.ssid) } else { vec![] };
            l.push(("Connect", false, Rc::new(move |a, _| net::join(a, &id, None))));
            p.buttons(&w.ssid, l).note(about).icon(icon);
            share_row(p, &w.ssid);
        }
    }
    p.button(if scanning { "Looking for networks…" } else { "Other networks" }, "Scan", net::scan);
}

pub fn bluetooth(p: &mut Page) {
    let s = &p.a.s.net;
    let (present, on, looking, list) = (s.bt_present, s.bt_on, s.discovering, s.devices.clone());
    p.group("");
    if !present {
        p.text("Bluetooth", "No adapter found");
        return;
    }
    p.switch_by("Bluetooth", on, net::set_bt).icon("bluetooth");
    if !on {
        return;
    }
    for (paired, title) in [(true, "My Devices"), (false, "Nearby Devices")] {
        p.group(title);
        for d in list.iter().filter(|d| d.paired == paired) {
            let (id, f, con) = (d.address.clone(), d.address.clone(), d.connected);
            let mut l: Vec<(&str, bool, super::Do<()>)> = vec![(if con { "Disconnect" } else if paired { "Connect" } else { "Pair" }, false, Rc::new(move |a, _| net::bt_connect(a, &id, !con)))];
            if paired {
                l.insert(0, ("Forget", false, Rc::new(move |a, _| net::bt_forget(a, &f))));
            }
            let icon = match d.icon.as_str() { i if i.contains("head") => "headphones", i if i.contains("audio") => "speaker", i if i.contains("mouse") => "mouse", i if i.contains("keyboard") => "keyboard", i if i.contains("gam") => "sports_esports", _ => "bluetooth" };
            let state = if con { "Connected" } else { "Not connected" };
            let note = d.battery.map_or(state.to_string(), |b| format!("{state}, {b}% battery"));
            p.buttons(if d.name.is_empty() { &d.address } else { &d.name }, l).note(if paired { note } else { String::new() }).icon(icon);
        }
        if !paired && looking {
            p.foot("Looking for devices. Make sure yours is in pairing mode.");
        }
    }
}

/// Connections as `ip` tells them, while the page is open
pub fn load_network(a: &mut App, on: bool) {
    if !on {
        return;
    }
    a.bg(|| {
        let ask = |l: &[&str]| serde_json::from_str::<Value>(&output(l).0).unwrap_or_default();
        let (links, routes) = (ask(&["ip", "-j", "addr"]), ask(&["ip", "-j", "route"]));
        let dns: Vec<String> = ["/run/systemd/resolve/resolv.conf", "/etc/resolv.conf"].iter().find_map(|f| std::fs::read_to_string(f).ok()).unwrap_or_default().lines().filter_map(|l| l.strip_prefix("nameserver ").map(|s| s.trim().to_string())).collect();
        let mut v = vec![];
        for l in links.as_array().into_iter().flatten().filter(|l| l["link_type"] != "loopback") {
            let dev = l["ifname"].as_str().unwrap_or("").to_string();
            let sys = format!("/sys/class/net/{dev}");
            let kind = if std::path::Path::new(&format!("{sys}/wireless")).exists() { "Wi-Fi" } else if std::path::Path::new(&format!("{sys}/device")).exists() { "Ethernet" } else { "Virtual" };
            let up = l["operstate"] == "UP" || (kind == "Virtual" && l["operstate"] == "UNKNOWN");
            if kind == "Virtual" && !up {
                continue;
            }
            let addr = |f: &str| l["addr_info"].as_array().into_iter().flatten().filter(|a| a["family"] == f && a["scope"] == "global").filter_map(|a| a["local"].as_str()).next().unwrap_or("").to_string();
            let router = routes.as_array().into_iter().flatten().find(|r| r["dst"] == "default" && r["dev"] == dev.as_str()).and_then(|r| r["gateway"].as_str()).unwrap_or("").to_string();
            let rows = [("IP address", addr("inet")), ("IPv6 address", addr("inet6")), ("Router", router.clone()), ("DNS servers", if router.is_empty() { String::new() } else { dns.join(", ") }), ("Hardware address", l["address"].as_str().unwrap_or("").into())];
            v.push((format!("{kind} ({dev})"), up, rows.into_iter().filter(|r| !r.1.is_empty()).map(|r| (r.0.to_string(), r.1)).collect()));
        }
        v.sort_by_key(|n: &(String, bool, Vec<(String, String)>)| (!n.1, n.0.starts_with("Virtual")));
        v
    }, |a, v| {
        a.s.settings.data.net = v;
        a.redraw("settings");
    });
}
pub fn network(p: &mut Page) {
    for (name, up, rows) in p.a.s.settings.data.net.clone() {
        p.group("");
        let wired = name.starts_with("Ethernet");
        p.text(&name, if up { "Connected" } else { "Not connected" }).icon(if wired { "lan" } else if name.starts_with("Wi-Fi") { "wifi" } else { "language" });
        if up {
            for (k, v) in rows {
                p.text(k, v);
            }
        }
    }
    p.group("");
    p.link("Wi-Fi networks", "", |a| super::go(a, "wifi"));
    if crate::apps::on_path("nm-connection-editor") {
        p.button("Proxies, VPN and fixed addresses", "Advanced…", |a| a.niri_spawn(&["nm-connection-editor"]));
    }
}

pub fn sound(p: &mut Page) {
    let s = &p.a.s.audio;
    let (vol, muted, mic, mic_muted, outs, ins) = (s.volume, s.muted, s.mic, s.mic_muted, s.outputs.clone(), s.inputs.clone());
    let names = |l: &[audio::Device]| l.iter().map(|d| d.label.clone()).collect::<Vec<_>>();
    p.group("Output");
    let full = audio::full(p.a) * 100.;
    p.slide_by("Output volume", (vol * 100.).round(), (0., full, 1.), "%", |a, v| audio::set_volume(a, v / 100., false));
    p.switch_by("Mute", muted, |a, on| audio::set_mute(a, on, false));
    if !outs.is_empty() {
        let l = outs.clone();
        p.choice_by("Output device", names(&outs), outs.iter().position(|d| d.current), move |a, i| audio::choose_output(a, &l[i].name)).words("speaker headphones");
    }
    const STEPS: [(f64, &str); 5] = [(0., "As the key says"), (1., "1%"), (2., "2%"), (5., "5%"), (10., "10%")];
    p.pick("Step of the volume keys", "sound.step", 0., &STEPS).words("keyboard amount");
    p.slide("Loudest allowed", "sound.limit", 100., (30., 150., 5.), "%").words("limit maximum hearing boost amplify 150").note("For the keys and sliders of macshell. Above 100% it may distort");
    p.group("Input");
    p.slide_by("Input volume", (mic * 100.).round(), (0., 100., 1.), "%", |a, v| audio::set_mic(a, v / 100.)).words("microphone");
    p.switch_by("Mute microphone", mic_muted, |a, on| audio::set_mic_mute(a, on, false));
    if !ins.is_empty() {
        let l = ins.clone();
        p.choice_by("Input device", names(&ins), ins.iter().position(|d| d.current), move |a, i| audio::choose_input(a, &l[i].name)).words("microphone");
    }
    p.group("Apps");
    for s in p.a.s.audio.apps.clone() {
        let id = (s.id, s.input);
        let kind = if s.input { "Records" } else { "Plays" };
        let v = if s.muted { 0. } else { (s.volume * 100.).round() };
        p.slide_by(&s.name, v, (0., 100., 1.), "%", move |a, v| audio::app_volume(a, id, v / 100.)).note(if s.title.is_empty() { kind.into() } else { format!("{kind} {}", s.title) }).words("app volume mixer");
        p.switch_by("Mute", s.muted, move |a, on| audio::app_mute(a, id, on)).under();
        let (l, at) = audio::devices_of(p.a, &s);
        p.choice_by(if s.input { "Records from" } else { "Plays on" }, names(&l), at, move |a, i| audio::app_device(a, id, &l[i].name)).under().words("app output input device");
    }
    p.foot(if p.a.s.audio.apps.is_empty() { "Apps show here while they play or record, each with its own volume and device." } else { "The sound server remembers volume and device for each app." });
    p.group("Bar");
    let on = crate::bar::items(p.a).iter().any(|i| i == "sys:volume");
    p.switch_by("Icon in the bar", on, |a, on| crate::bar::put(a, "sys:volume", on.then_some("items"))).words("audio volume plugin").note("Click it for devices and apps, scroll for the volume, right click to mute");
    let text = crate::extras::texts(p.a, "volume");
    p.switch_by("Percentage in the bar", text, |a, on| crate::extras::set_text(a, "volume", on)).off(!on).words("audio volume number text hide show");
    p.switch("Percentages in the panel", "sound.numbers", true).words("audio volume number text hide show");
}

const SAMPLES: [Sample; 6] = [
    Sample { level: 100, charging: false, plugged: false, saver: false },
    Sample { level: 80, charging: false, plugged: false, saver: false },
    Sample { level: 57, charging: true, plugged: true, saver: false },
    Sample { level: 35, charging: false, plugged: false, saver: false },
    Sample { level: 48, charging: false, plugged: false, saver: true },
    Sample { level: 14, charging: false, plugged: false, saver: false },
];
/// A piece of menu bar to show things on
pub fn strip(ui: &mut Ui, b: R, radius: f32) {
    let c = if ui.th.light { Col::hex(0xdfe3ea) } else { Col::hex(0x24282f) };
    ui.c.rect(b, radius, c);
    let e = ui.th.ink.a(0.1);
    ui.c.border(b, radius, 1., e);
}
pub fn battery(p: &mut Page) {
    let s = p.a.s.battery.clone();
    let look = Look::of(p.a);
    p.group("");
    let e = battery::estimate(&s);
    p.text("Charge", format!("{}%", s.level)).note(if e.is_empty() { if s.plugged { "Power adapter".into() } else { "On battery".into() } } else { e }).icon("battery_full");
    if let Some(h) = s.health {
        p.text("Battery health", format!("{h}% of its capacity when new")).note(s.cycles.map_or(String::new(), |c| format!("{c} charge cycles")));
    }
    if !s.profiles.is_empty() {
        let l: Vec<(&str, &str)> = battery::MODES.iter().filter(|m| s.profiles.iter().any(|p| p == m.0)).copied().collect();
        let ids: Vec<&'static str> = l.iter().map(|m| m.0).collect();
        p.choice_by("Power mode", l.iter().map(|m| m.1.to_string()).collect(), l.iter().position(|m| m.0 == s.profile), move |a, i| battery::set_profile(a, ids[i])).words("performance saver");
    }
    p.switch("Save power on battery", "battery.saver", false).then(battery::saver_changed).words("performance visualizer gif animation energy").note("The visualizer and moving pictures on the desktop rest while unplugged");
    if let Some(limit) = s.limit {
        let (on, n) = (p.a.store.bool("battery", "limitOn", false), battery::wanted(p.a));
        p.group("Charging");
        p.switch_by("Limit charging", on, move |a, on| battery::set_limit(a, on, n)).words("threshold maximum").note("Stopping before 100% keeps the battery healthy for longer");
        p.slide_by("Stop at", n as f32, (50., 100., 5.), "%", |a, v| battery::set_limit(a, true, v as u8)).late().off(!on);
        if on {
            p.switch_by("Charge to full once", s.once, battery::charge_full).note("Until it is full or unplugged");
            if !s.once && limit != n {
                p.foot(format!("The computer rounds this to {limit}%."));
            }
        }
    }
    p.group("In the bar");
    let l = look.clone();
    p.custom("Preview", |_, _| 62., move |_, ui, b| {
        let s = b.inset(10.);
        strip(ui, s, 8.);
        let ws: Vec<f32> = SAMPLES.iter().map(|x| battery::width(ui, &l, x)).collect();
        let gap = ((s.w - ws.iter().sum::<f32>()) / (ws.len() + 1) as f32).max(4.);
        let mut x = s.x + gap;
        for (k, w) in SAMPLES.iter().zip(ws) {
            battery::draw(ui, &l, k, x, s.cy());
            x += w + gap;
        }
    });
    let at = battery::STYLES.iter().position(|s| s.id == look.style);
    p.tiles("Battery style", battery::STYLES.iter().map(|s| s.name.to_string()).collect(), at, (96., 44.), |a, ui, b, i| {
        strip(ui, b, 9.);
        let l_clear = a.store.bool("battery", "clear", true);
        let st = &battery::STYLES[i];
        let l = Look { style: st.id.into(), percent: st.percent.into(), color: st.color.into(), scale: 1., low: 20, clear: l_clear };
        let s = Sample { level: 80, ..Sample::of(&a.s.battery) };
        let s = Sample { charging: false, plugged: false, saver: false, ..s };
        let w = battery::width(ui, &l, &s);
        battery::draw(ui, &l, &s, b.cx() - w / 2., b.cy());
    }, |a, i| battery::choose(a, &battery::STYLES[i])).words("icon pill ring");
    let holds = at.is_some_and(|i| battery::STYLES[i].holds);
    let mut place = vec![("inside", "Inside"), ("beside", "Beside"), ("hidden", "Hidden")];
    if !holds {
        place.remove(0);
    }
    if look.style != "text" {
        let shown = if !holds && look.percent == "inside" { "beside" } else { &look.percent };
        let (now, ids) = (place.iter().position(|o| o.0 == shown), place.iter().map(|o| o.0).collect::<Vec<_>>());
        p.choice_by("Percentage", place.iter().map(|o| o.1.to_string()).collect(), now, move |a, i| a.set("battery", "percent", ids[i].into())).reset("battery.percent");
    }
    if battery::can_clear(&look.style) {
        p.switch("See-through numbers", "battery.clear", true).words("transparent text cut hole").note("The wallpaper and the bar show through them");
    }
    p.choice("Battery colour", "battery.color", &look.color, &battery::COLORS).words("color");
    p.choice("Battery size", "battery.size", "medium", &[("small", "Small"), ("medium", "Medium"), ("large", "Large")]);
    p.slide("Red from", "battery.low", 20., (5., 50., 5.), "%").words("low warning");
    p.foot("At that charge and below it turns red, whatever the colour.");
}

pub fn displays(p: &mut Page) {
    if display::on_trial(p.a) {
        let n = p.a.s.display.seconds;
        p.group("");
        p.buttons("Keep these display settings?", vec![("Revert", false, Rc::new(|a, _| display::revert(a))), ("Keep", true, Rc::new(|a, _| display::keep(a)))]).note(format!("Going back in {n} seconds"));
    }
    let list = p.a.s.display.list.clone();
    let active: Vec<Value> = list.iter().filter(|o| display::on(o)).cloned().collect();
    let chosen = list.iter().position(|o| display::name(o) == p.a.s.settings.data.screen).unwrap_or(0);
    if !list.is_empty() {
        p.group("");
        let (l, names) = (list.clone(), list.iter().map(|o| display::name(o).to_string()).collect::<Vec<_>>());
        p.tiles("Displays", list.iter().map(display::label).collect(), (list.len() > 1).then_some(chosen), (178., 104.), move |a, ui, b, i| monitor(a, ui, b, &l[i]), move |a, i| a.s.settings.data.screen = names[i].clone());
    }
    p.group("Arrangement");
    if !active.is_empty() {
        p.custom("Arrange displays", |_, _| 230., arrangement).words("move position drag monitor");
    }
    p.button("Display mode", "Choose…", |a| crate::ipc::shell(a, &["display", "project"])).words("project duplicate mirror extend second screen").note("Also with Win+P");
    p.foot(if active.len() > 1 { "Drag a display to where it stands. It snaps to the edges of the others." } else { "Connect another display to arrange them here by dragging." });
    if let Some(o) = list.get(chosen) {
        one_display(p, o, list.len(), &active);
    }
    night_shift(p);
}
pub fn load_displays(a: &mut App, on: bool) {
    // For the small copies of the wallpapers
    super::pictures::load(a, on);
    if on {
        display::read(a);
    }
}
/// A display with its wallpaper, in its own shape
fn monitor(a: &mut App, ui: &mut Ui, b: R, o: &Value) {
    if !display::on(o) {
        ui.c.rect(b, 8., ui.th.ink.a(0.1));
        return ui.text(b, "Off", font(13.).color(ui.th.dim()), Al::Center);
    }
    let (_, _, w, h) = display::place(o);
    let k = (b.w / w as f32).min(b.h / h as f32);
    let m = b.mid(w as f32 * k, h as f32 * k);
    ui.c.rect(m, 8., Col::hex(0x111113));
    let screen = m.inset(4.);
    let k = (screen.w / TW).max(screen.h / TH);
    let paper = crate::wallpaper::path_for(a, display::name(o));
    ui.c.set_clip(Some((screen, 5.)));
    draw_thumb(a, ui, screen.mid(TW * k, TH * k), Path::new(&paper));
    ui.c.set_clip(None);
}
fn night_shift(p: &mut Page) {
    let again = |a: &mut App| if a.s.sys.night.is_some() { sys::set_night(a, true) };
    p.group("Night Shift");
    p.switch_by("Night Shift", p.a.s.sys.night.is_some(), sys::set_night).note("Warmer colours, easier on the eyes at night").words("blue light warm");
    let mut when = vec![("always", "Always"), ("custom", "Custom")];
    let place = p.a.store.get("weather", "place")["latitude"].is_number();
    if place {
        when.insert(1, ("sun", "Sunset to Sunrise"));
    }
    p.choice("Schedule", "display.nightSchedule", "always", &when).note(if place { "" } else { "Choose a city in Weather & Clock for sunset to sunrise" }).words("sunset sunrise time").then(again);
    if p.a.store.str("display", "nightSchedule", "always") == "custom" {
        // shortcut: evening to morning only, as wlsunset wants sunset after sunrise; for a night within one day split it here
        for (label, key, or, hours) in [("From", "display.nightFrom", 1320., 12..24), ("To", "display.nightTo", 420., 1..12)] {
            let names: Vec<(f64, String)> = hours.map(|h| (h as f64 * 60., format!("{h}:00"))).collect();
            p.pick(label, key, or, &names.iter().map(|n| (n.0, n.1.as_str())).collect::<Vec<_>>()).then(again);
        }
    }
    p.slide("Colour temperature", "display.nightTemperature", 4000., (2500., 6000., 100.), " K").late().words("color warm").note("Lower is warmer").then(again);
}
fn one_display(p: &mut Page, o: &Value, count: usize, active: &[Value]) {
    let (name, on) = (display::name(o).to_string(), display::on(o));
    p.group(&display::label(o));
    if count > 1 {
        let (n, all) = (name.clone(), o.clone());
        p.switch_by("Use this display", on, move |a, on| if on { display::turn_on(a, &all) } else { display::change(a, &n, json!({ "off": true })) });
    }
    if !on {
        return;
    }
    if active.len() == 2 && !display::built_in(o) {
        let (n, m) = (name.clone(), display::mirrored(p.a, &name));
        p.choice_by("Use as", ["Extended display", "Mirror"].map(String::from).to_vec(), Some(m as usize), move |a, i| display::mirror(a, &n, i == 1)).words("mirror the other display copy");
    }
    if p.a.s.bright.present && (display::built_in(o) || count == 1) {
        p.slide_by("Brightness", p.a.s.bright.level * 100., (1., 100., 1.), "%", |a, v| bright::set(a, v / 100., false));
        p.pick("Step of the brightness keys", "display.step", 0., &[(0., "As the key says"), (1., "1%"), (2., "2%"), (5., "5%"), (10., "10%")]).words("keyboard amount");
    }
    let modes: Vec<Value> = o["modes"].as_array().cloned().unwrap_or_default();
    let size = |m: &Value| format!("{} × {}", m["width"], m["height"]);
    let now = display::mode(o).clone();
    let mut sizes: Vec<Value> = vec![];
    for m in &modes {
        if !sizes.iter().any(|s| size(s) == size(m)) {
            sizes.push(m.clone());
        }
    }
    let set = |n: &str, key: &'static str, l: Vec<Value>| {
        let n = n.to_string();
        move |a: &mut App, i: usize| display::change(a, &n, json!({ key: l[i] }))
    };
    let ids = |l: &[Value]| l.iter().map(|m| json!(display::mode_name(m))).collect::<Vec<_>>();
    // As on a Mac: what the desktop then looks like, not a percentage
    let scale = o["logical"]["scale"].as_f64().unwrap_or(1.);
    let (mut w, mut h) = (now["width"].as_f64().unwrap_or(0.), now["height"].as_f64().unwrap_or(0.));
    if display::turn(o).ends_with("90") || display::turn(o).ends_with("270") {
        (w, h) = (h, w);
    }
    let mut scales: Vec<f64> = [3., 2.5, 2., 1.75, 1.5, 1.25, 1.1, 1., 0.9, 0.8, 0.75].into_iter().filter(|s| *s <= 1. || w.max(h) / s >= 960.).collect();
    if !scales.iter().any(|s| (s - scale).abs() < 0.01) {
        scales.push(scale);
        scales.sort_by(|a, b| b.total_cmp(a));
    }
    let looks = move |s: f64| format!("{} × {}", (w / s).round(), (h / s).round());
    let mut names: Vec<String> = scales.iter().map(|s| format!("{}%", (s * 100.).round())).collect();
    if let [first, .., last] = names.as_mut_slice() {
        (*first, *last) = ("Larger Text".into(), "More Space".into());
    }
    let at = scales.iter().position(|s| (s - scale).abs() < 0.01);
    let all = scales.clone();
    p.tiles("Scale", names, at, (84., 56.), move |_, ui, b, i| {
        ui.c.rect(b, 8., ui.th.ink.a(0.08));
        ui.text(r(b.x, b.y + 2., b.w, 36.), "Aa", font(9. * all[i] as f32).medium(), Al::Center);
        ui.text(r(b.x, b.bottom() - 18., b.w, 14.), &looks(all[i]), font(10.).color(ui.th.dim()), Al::Center);
    }, set(&name, "scale", scales.iter().map(|s| json!(s)).collect())).words("larger text more space size zoom resolution");
    p.choice_by("Resolution", sizes.iter().map(size).collect(), sizes.iter().position(|m| size(m) == size(&now)), set(&name, "mode", ids(&sizes)));
    let mut rates: Vec<Value> = modes.into_iter().filter(|m| size(m) == size(&now)).collect();
    rates.dedup_by_key(|m| m["refresh_rate"].clone());
    let hz = |m: &Value| format!("{} Hz", (m["refresh_rate"].as_f64().unwrap_or(0.) / 10.).round() / 100.);
    if rates.len() < 2 {
        p.text("Refresh rate", hz(&now));
    } else {
        p.choice_by("Refresh rate", rates.iter().map(hz).collect(), rates.iter().position(|m| m["refresh_rate"] == now["refresh_rate"]), set(&name, "mode", ids(&rates)));
    }
    let turns = ["normal", "90", "180", "270"];
    p.choice_by("Rotation", ["Standard", "90°", "180°", "270°"].map(String::from).to_vec(), turns.iter().position(|t| *t == display::turn(o)), set(&name, "transform", turns.iter().map(|t| json!(t)).collect()));
    if o["vrr_supported"] == true {
        let n = name.clone();
        p.switch_by("Variable refresh rate", o["vrr_enabled"] == true, move |a, on| display::change(a, &n, json!({ "vrr": on })));
    }
    if active.len() == 2 && !display::built_in(o) {
        let other = active.iter().find(|x| display::name(x) != name).map(display::place).unwrap_or_default();
        let me = display::place(o);
        let sides = ["left", "right", "above", "below"];
        let at = if me.0 + me.2 <= other.0 { 0 } else if me.0 >= other.0 + other.2 { 1 } else if me.1 < other.1 { 2 } else { 3 };
        let n = name.clone();
        p.choice_by("Position", ["Left", "Right", "Above", "Below"].map(String::from).to_vec(), Some(at), move |a, i| display::put(a, &n, sides[i]));
    }
    let mm = |i: usize| o["physical_size"][i].as_f64().unwrap_or(0.);
    let inch = mm(0).hypot(mm(1)) / 25.4;
    let model = [&o["make"], &o["model"]].map(|v| v.as_str().unwrap_or("")).join(" ");
    p.text("Model", if inch > 1. { format!("{model}, {inch:.1}-inch ({name})") } else { format!("{model} ({name})") });
}
/// The screens as they stand; dragging moves one, and it snaps to the others when let go
fn arrangement(a: &mut App, ui: &mut Ui, b: R) {
    let l: Vec<Value> = a.s.display.list.iter().filter(|o| display::on(o)).cloned().collect();
    let ps: Vec<(i64, i64, i64, i64)> = l.iter().map(display::place).collect();
    let (x0, y0) = (ps.iter().map(|p| p.0).min().unwrap_or(0) as f32, ps.iter().map(|p| p.1).min().unwrap_or(0) as f32);
    let (x1, y1) = (ps.iter().map(|p| p.0 + p.2).max().unwrap_or(1) as f32, ps.iter().map(|p| p.1 + p.3).max().unwrap_or(1) as f32);
    // Room around them to drag to
    let k = ((b.w - 60.) / (x1 - x0)).min((b.h - 40.) / (y1 - y0)) * 0.7;
    let (ox, oy) = (b.cx() - (x1 - x0) * k / 2., b.cy() - (y1 - y0) * k / 2.);
    let on_page = |p: (i64, i64, i64, i64)| r(ox + (p.0 as f32 - x0) * k, oy + (p.1 as f32 - y0) * k, p.2 as f32 * k, p.3 as f32 * k).inset(1.5);
    let held = a.s.settings.data.moving.clone();
    // Where the held one would land
    let target = move |at: usize, dx: f32, dy: f32, ps: &[(i64, i64, i64, i64)]| {
        let (p, mut rest) = (ps[at], ps.to_vec());
        rest.remove(at);
        display::snap((p.2, p.3), (p.0 + (dx / k).round() as i64, p.1 + (dy / k).round() as i64), &rest)
    };
    let mut order: Vec<usize> = (0..l.len()).collect();
    order.sort_by_key(|i| held.as_ref().is_some_and(|h| h.0 == display::name(&l[*i])));
    for i in order {
        let (o, p, name) = (&l[i], ps[i], display::name(&l[i]).to_string());
        let home = on_page(p);
        let mut m = home;
        let mine = held.as_ref().filter(|h| h.0 == name && l.len() > 1);
        if let Some((_, dx, dy, ..)) = mine {
            let t = target(i, *dx, *dy, &ps);
            ui.c.border(on_page((t.0, t.1, p.2, p.3)), 6., 1.5, ui.th.ink.a(0.4));
            (m.x, m.y) = (m.x + dx, m.y + dy);
        }
        let c = ui.th.primary;
        ui.c.rect(m, 6., c.a(if mine.is_some() { 0.75 } else { 0.5 }));
        ui.c.border(m, 6., 1.5, c);
        ui.text(m.inset(4.), &display::label(o), font(12.).medium().color(Col::WHITE), Al::Center);
        let all = ps.clone();
        ui.on(home, move |a, e| {
            let moving = &mut a.s.settings.data.moving;
            match e.what {
                What::Press(1) => {
                    a.s.settings.data.screen = name.clone();
                    *moving = Some((name.clone(), 0., 0., e.x, e.y));
                }
                What::Drag => if let Some(m) = moving { (m.1, m.2) = (e.x - m.3, e.y - m.4) },
                What::Release(1, _) => if let Some(m) = moving.take().filter(|m| all.len() > 1 && m.1.abs() + m.2.abs() > 4.) {
                    let t = target(i, m.1, m.2, &all);
                    display::change(a, &name, json!({ "x": t.0, "y": t.1 }));
                },
                _ => return,
            }
            a.redraw("settings");
        });
    }
}
