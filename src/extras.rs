//! The built-in plugins: small items for the bar that come with macshell. Their ids in the bar
//! are "sys:NAME"; unlike the user's plugins they run no programs from a folder.
use crate::{app::{App, run}, audio, bar, bright, gfx::*, ipc::shell, media, menu::{self, At, item, line}, net, notify, sys, ui::*, weather};
use smithay_client_toolkit::reexports::calloop::RegistrationToken;
use std::time::{Duration, Instant};

/// Id, name, glyph, what it does
pub const ALL: [(&str, &str, &str, &str); 24] = [
    ("user", "User Name", "badge", "Who is signed in; click to lock, log out or change your picture"),
    ("anime", "Anime Friend", "star", "A small character that blinks, listens to music with you and talks when clicked"),
    ("cat", "Bongo Cat", "pets", "Drums along while you type"),
    ("media", "Now Playing", "music_note", "Title of the music; click for cover, controls and lyrics, right click to pause, scroll for the next"),
    ("title", "Window Title", "title", "The active window, in the style you choose; click to centre it"),
    ("weather", "Weather", "partly_cloudy_day", "Temperature outside"),
    ("volume", "Sound", "volume_up", "Devices and the volume of every app; scroll to change, right click to mute"),
    ("keyboard", "Keyboard", "keyboard", "Language and input method, and the on-screen keyboard"),
    ("mic", "Microphone", "mic", "Click to mute"),
    ("brightness", "Brightness", "light_mode", "Scroll to change"),
    ("wifi", "Wi-Fi", "wifi", "Name of the network"),
    ("bluetooth", "Bluetooth", "bluetooth", "The connected device and its battery"),
    ("focus", "Focus", "bedtime", "Click to silence notifications"),
    ("awake", "Keep Awake", "coffee", "Click to keep the screen on"),
    ("night", "Night Shift", "wb_twilight", "Click for warmer colours"),
    ("dark", "Dark Mode", "contrast", "Click to switch between light and dark"),
    ("timer", "Timer", "timer", "Counts down and tells you when it is over"),
    ("updates", "Updates", "update", "How many packages can be updated; asks once an hour"),
    ("uptime", "Uptime", "schedule", "How long the computer has been on"),
    ("search", "Spotlight", "search", "Opens the search"),
    ("clipboard", "Clipboard", "content_paste", "Opens what you copied"),
    ("screenshot", "Screenshot", "screenshot_region", "Opens the screenshot tools"),
    ("notes", "Notes", "sticky_note_2", "Opens Notes"),
    ("power", "Power", "power_settings_new", "Lock, sleep, restart, shut down"),
];
#[derive(Default)]
pub struct State {
    tick: Option<RegistrationToken>,
    /// End of the running timer
    until: Option<Instant>,
    updates: Option<usize>,
    asked: Option<Instant>,
    wheel: f32,
}
pub fn is_on(a: &App, id: &str) -> bool {
    bar::items(a).iter().any(|i| i.strip_prefix("sys:") == Some(id))
}
/// Those with text that can be hidden
pub fn has_text(id: &str) -> bool {
    matches!(id, "media" | "weather" | "volume" | "keyboard" | "brightness" | "wifi" | "bluetooth" | "updates" | "uptime")
}
/// Does what is due and comes back while one that changes by itself is on
pub fn update(a: &mut App) {
    let mut t = a.s.extras.tick.take();
    a.cancel(&mut t);
    if a.s.extras.until.is_some_and(|t| t <= Instant::now()) {
        a.s.extras.until = None;
        run(&["notify-send", "-a", "Timer", "-i", "alarm-symbolic", "Time is up"]);
    }
    crate::cat::update(a);
    crate::keys::update(a);
    crate::playing::changed(a);
    crate::chibi::update(a);
    if is_on(a, "weather") {
        weather::shown(a);
    }
    if is_on(a, "updates") && a.s.extras.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(3600)) {
        a.s.extras.asked = Some(Instant::now());
        a.bg(|| {
            let o = std::process::Command::new("timeout").args(["60", "checkupdates"]).output().ok()?;
            // 2: there are none
            matches!(o.status.code(), Some(0 | 2)).then(|| o.stdout.iter().filter(|c| **c == b'\n').count())
        }, |a, n| {
            a.s.extras.updates = n;
            a.redraw("bar");
        });
    }
    a.redraw("bar");
    let wait = if a.s.extras.until.is_some() { 1000 } else if ["weather", "updates", "uptime"].iter().any(|i| is_on(a, i)) { 60_000 } else { return };
    a.s.extras.tick = Some(a.after(wait, |a| {
        a.s.extras.tick = None;
        update(a);
    }));
}
fn long(s: u64) -> String {
    match (s / 86400, s / 3600 % 24, s / 60 % 60) {
        (0, 0, m) => format!("{m}m"),
        (0, h, m) => format!("{h}h {m}m"),
        (d, h, _) => format!("{d}d {h}h"),
    }
}
/// `extras.icons` lists those that show only their icon.
pub fn texts(a: &App, id: &str) -> bool {
    a.store.get("extras", "icons").as_array().is_none_or(|l| !l.iter().any(|i| i == id))
}
pub fn set_text(a: &mut App, id: &str, on: bool) {
    let mut l: Vec<serde_json::Value> = a.store.get("extras", "icons").as_array().cloned().unwrap_or_default();
    l.retain(|i| i != id);
    if !on {
        l.push(id.into());
    }
    a.set("extras", "icons", l.into());
}
pub fn hidden(a: &App, id: &str) -> bool {
    // A bar at the side has no room beside the icon.
    bar::side().is_some() || !texts(a, id)
}
/// A turn of the wheel is another song.
pub fn song_wheel(a: &mut App, dy: f32) {
    let w = &mut a.s.extras.wheel;
    *w += dy;
    if w.abs() >= 48. {
        let next = *w > 0.;
        *w = 0.;
        if next { media::next(a) } else { media::previous(a) }
    }
}
/// Glyph, text, and whether it is switched on; None hides it
fn look(a: &mut App, id: &str) -> Option<(&'static str, String, bool)> {
    let glyph = ALL.iter().find(|e| e.0 == id)?.2;
    let mut on = false;
    let (icon, text) = match id {
        "weather" => {
            let n = a.s.weather.now.as_ref()?;
            (weather::icon(n.code, n.day), weather::degrees(a, n.temp))
        }
        "volume" => (audio::icon(a), format!("{:.0}%", a.s.audio.volume * 100.)),
        "keyboard" => (if crate::keys::shown(a) { "keyboard_hide" } else { glyph }, crate::keys::short(a)),
        "mic" => (if a.s.audio.mic_muted { "mic_off" } else { "mic" }, String::new()),
        "brightness" if !a.s.bright.present => return None,
        "brightness" => (glyph, format!("{:.0}%", a.s.bright.level * 100.)),
        "wifi" => {
            let n = &a.s.net;
            if n.wired { ("lan", "Wired".into()) } else if !n.wifi_on { ("wifi_off", String::new()) } else if n.ssid.is_empty() { ("wifi_find", String::new()) } else { (net::wifi_icon(n.signal), n.ssid.clone()) }
        }
        "bluetooth" if !a.s.net.bt_present => return None,
        "bluetooth" => match a.s.net.devices.iter().find(|d| d.connected) {
            Some(d) => ("bluetooth_connected", d.battery.map_or(d.name.clone(), |b| format!("{} {b}%", d.name))),
            None => (if a.s.net.bt_on { "bluetooth" } else { "bluetooth_disabled" }, String::new()),
        },
        "focus" => { on = notify::focus(a); (glyph, String::new()) }
        "awake" => { on = a.s.sys.awake; (glyph, String::new()) }
        "night" => { on = a.s.sys.night.is_some(); (glyph, String::new()) }
        "timer" => match a.s.extras.until {
            Some(t) => {
                on = true;
                let s = t.saturating_duration_since(Instant::now()).as_secs();
                (glyph, format!("{}:{:02}", s / 60, s % 60))
            }
            None => (glyph, String::new()),
        },
        "updates" => (glyph, a.s.extras.updates.map_or(String::new(), |n| n.to_string())),
        "uptime" => {
            let t = std::fs::read_to_string("/proc/uptime").ok()?;
            (glyph, long(t.split('.').next()?.parse().ok()?))
        }
        _ => (glyph, String::new()),
    };
    Some((icon, if hidden(a, id) && has_text(id) { String::new() } else { text }, on))
}
/// The title without the name of the app that many put at its end
fn short<'a>(title: &'a str, app: &str) -> &'a str {
    let cut = [" - ", " – ", " — "].iter().filter_map(|s| title.rfind(s).map(|i| (i, i + s.len()))).max();
    match cut {
        Some((i, end)) if !app.is_empty() && title[end..].to_lowercase().contains(&app.to_lowercase()) => &title[..i],
        _ => title,
    }
}
/// `extras.title` is what it says, `extras.titleLook` how it is drawn.
fn title(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    // Also while a menu has the keyboard
    let Some(t) = crate::menus::target(a, &ui.out) else { return right };
    let app = crate::menus::app_name(a, &t);
    let own = short(&t.title, &app);
    let kind = a.store.str("extras", "title", "title");
    let (small, text) = match kind {
        "app" => (String::new(), app),
        _ if own.is_empty() || own == app => (String::new(), app),
        "both" => (String::new(), format!("{app} – {own}")),
        "lines" => (app, own.to_string()),
        _ => (String::new(), t.title.clone()),
    };
    let look = a.store.str("extras", "titleLook", "plain").to_string();
    let icon = a.store.bool("extras", "titleIcon", false).then(|| a.s.apps.icon(&t.app_id));
    let most = a.store.num("extras", "titleWidth", a.store.num("extras", "width", 200.)) as f32;
    let two = !small.is_empty();
    let (f, sf) = (font(if two { 12. } else { 13. }), font(10.).color(ui.th.ink.a(0.65)));
    let f = if look == "bold" { f.bold() } else { f.medium() };
    let tw = ui.width(&text, f).max(if two { ui.width(&small, sf) } else { 0. }).min(most);
    let z = bar::icon_size(a);
    let iw = if icon.is_some() { z + 6. } else { 0. };
    let pad = if matches!(look.as_str(), "capsule" | "outline") { 11. } else { 7. };
    let w = tw + iw + pad * 2.;
    let (x, h, out) = (right - w, bar::height(), ui.out.clone());
    bar::button(ui, x, w, false, move |a, n| act(a, "title", n, &out, x));
    let b = r(x, 0., w, h).mid(w - 2., if two { (h - 1.).min(30.) } else { 24. });
    // In the colour of the text: the bar itself may have the accent's.
    match look.as_str() {
        "capsule" => ui.c.rect(b, 12., ui.th.ink.a(0.18)),
        "outline" => ui.c.border(b, 12., 1.5, ui.th.ink.a(0.55)),
        "underline" => ui.c.rect(r(x + pad, h / 2. + 11., w - pad * 2., 2.), 1., ui.th.ink.a(0.8)),
        _ => {}
    }
    if let Some(i) = icon {
        let b = r(x + pad, ((h - z) / 2.).round(), z, z);
        if !ui.icon(b, &i, 1.) {
            ui.icon(b, "application-x-executable", 1.);
        }
    }
    let tx = x + pad + iw;
    if two {
        ui.text(r(tx, h / 2. - 11.5, tw + 1., 11.), &small, sf, Al::Left);
        ui.text(r(tx, h / 2. - 2., tw + 1., 13.), &text, f, Al::Left);
    } else {
        ui.text(r(tx, 0., tw + 1., h), &text, f, Al::Left);
    }
    x
}
/// `user.name` is what it says, `user.picture` whether the picture shows.
fn user(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    thread_local!(static FULL: String = crate::settings::user_name());
    let full = FULL.with(String::clone);
    let login = || std::env::var("USER").unwrap_or_default();
    let text = match a.store.str("user", "name", "full") {
        "first" => full.split(' ').next().unwrap_or("").to_string(),
        "login" => login(),
        "host" => format!("{}@{}", login(), std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default().trim()),
        "none" => String::new(),
        _ => full.clone(),
    };
    let face = a.store.bool("user", "picture", true) || text.is_empty();
    let f = if a.store.bool("user", "bold", false) { font(13.).bold() } else { font(13.).medium() };
    let z = (bar::height() - 12.).min(20.);
    let tw = if text.is_empty() { 0. } else { ui.width(&text, f).min(a.store.num("extras", "width", 200.) as f32) };
    let iw = if face { z } else { 0. };
    let w = 14. + iw + tw + if tw > 0. && iw > 0. { 6. } else { 0. };
    let (x, out) = (right - w, ui.out.clone());
    bar::button(ui, x, w, menu::is_open(a, "sys:user"), move |a, n| act(a, "user", n, &out, x));
    if face {
        crate::settings::draw_avatar(a, ui, r(x + 7., (bar::height() - z) / 2., z, z), &full);
    }
    ui.text(r(right - 7. - tw, 0., tw + 1., bar::height()), &text, f, Al::Left);
    x
}
/// One of them in the bar, ending at `right`; returns where it starts.
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32, id: &str) -> f32 {
    match id {
        "title" => return title(a, ui, right),
        "user" => return user(a, ui, right),
        "media" => return crate::playbar::bar_item(a, ui, right),
        "cat" => return crate::cat::bar_item(a, ui, right),
        "anime" => return crate::chibi::bar_item(a, ui, right),
        _ => {}
    }
    let Some((icon, text, on)) = look(a, id).filter(|l| !l.0.is_empty() || !l.1.is_empty()) else { return right };
    let Some(id) = ALL.iter().find(|e| e.0 == id).map(|e| e.0) else { return right };
    let f = font(13.).medium();
    let most = a.store.num("extras", "width", 200.) as f32;
    let tw = if text.is_empty() { 0. } else { ui.width(&text, f).min(most) };
    let iw = if icon.is_empty() { 0. } else { 17. };
    let w = 14. + iw + tw + if tw > 0. && iw > 0. { 5. } else { 0. };
    let (x, out) = (right - w, ui.out.clone());
    let owner = format!("sys:{id}");
    bar::button(ui, x, w, menu::is_open(a, &owner) || (id == "volume" && crate::control::is_alone(a, "sound")), move |a, n| if (id, n) == ("volume", 1) {
        crate::control::sound_click(a, &out, right)
    } else {
        act(a, id, n, &out, x)
    });
    if matches!(id, "volume" | "brightness") {
        ui.scroll(r(x, 0., w, bar::height()), move |a, dy| match id {
            "volume" => audio::step(a, -dy / 48. * 0.02),
            _ => {
                let v = (a.s.bright.level - dy / 48. * 0.02).clamp(0.01, 1.);
                bright::set(a, v, true);
            }
        });
    }
    let c = if on { ui.th.primary } else { ui.th.ink };
    ui.glyph(r(x + 7., 0., iw, bar::height()), icon, 17., c);
    ui.text(r(right - 7. - tw, 0., tw + 1., bar::height()), &text, f.color(c), Al::Left);
    x
}
fn act(a: &mut App, id: &'static str, n: u8, out: &str, x: f32) {
    let owner = format!("sys:{id}");
    if menu::is_open(a, &owner) {
        return a.close_popup();
    }
    match (id, n) {
        ("title", _) => a.niri("CenterColumn", serde_json::json!(null)),
        ("weather", _) => shell(a, &["notifications", "toggle"]),
        ("keyboard", 3) => crate::keys::toggle_screen(a),
        ("keyboard", _) => crate::keys::open(a, &owner, out, x),
        ("volume", _) => {
            let m = !a.s.audio.muted;
            audio::set_mute(a, m, true);
        }
        ("mic", _) => {
            let m = !a.s.audio.mic_muted;
            audio::set_mic_mute(a, m, true);
        }
        ("brightness", _) => shell(a, &["settings", "open", "display"]),
        ("wifi" | "bluetooth", _) => shell(a, &["controlCenter", "open", id]),
        ("focus", _) => {
            let on = !notify::focus(a);
            notify::set_focus(a, on);
        }
        ("awake", _) => shell(a, &["awake", "toggle"]),
        ("night", _) => shell(a, &["night", "toggle"]),
        ("dark", _) => {
            let l = !a.theme.light;
            sys::set_light(a, l);
        }
        ("timer", _) => {
            let mut v: Vec<_> = [1u64, 5, 10, 15, 25, 45, 60].map(|m| item(format!("{m} min"), move |a| {
                a.s.extras.until = Some(Instant::now() + Duration::from_secs(m * 60));
                update(a);
            })).to_vec();
            if a.s.extras.until.is_some() {
                v.extend([line(), item("Stop", |a| {
                    a.s.extras.until = None;
                    update(a);
                })]);
            }
            menu::open(a, &owner, out, At::Below(x), v);
        }
        ("updates", 3) => {
            a.s.extras.asked = None;
            update(a);
        }
        ("updates", _) => shell(a, &["apps", "update"]),
        ("uptime", _) => shell(a, &["apps", "monitor"]),
        ("search", _) => shell(a, &["spotlight", "toggle"]),
        ("clipboard", _) => shell(a, &["spotlight", "toggleMode", "clipboard"]),
        ("screenshot", _) => shell(a, &["screenshot", "toolbar"]),
        ("notes", _) => shell(a, &["notes", "toggle"]),
        ("user", _) => {
            let v = vec![
                menu::Item { size: 14., ..menu::info(crate::settings::user_name()) }, line(),
                item("Lock Screen", |a| shell(a, &["lock", "lock"])).icon("lock"), item("Log Out…", |a| crate::dialogs::show(a, "logout")).icon("logout"), line(),
                item("Picture…", |a| shell(a, &["settings", "open", "about"])).icon("image"), item("Login Screen…", |a| shell(a, &["settings", "open", "greeter"])).icon("login"), item("Settings…", |a| shell(a, &["settings", "open"])).icon("settings"),
            ];
            menu::open(a, &owner, out, At::Below(x), v);
        }
        ("power", _) => {
            let ask = |l: &str, w: &'static str| item(l, move |a| crate::dialogs::show(a, w));
            let v = vec![item("Lock Screen", |a| shell(a, &["lock", "lock"])), item("Sleep", |a| sys::power(a, "suspend")), line(), ask("Restart…", "restart"), ask("Shut Down…", "shutdown"), line(), ask("Log Out…", "logout")];
            menu::open(a, &owner, out, At::Below(x), v);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn titles() {
        let s = super::short;
        assert_eq!(s("a - b — Mozilla Firefox", "Firefox"), "a - b");
        assert_eq!([s("main.rs - macshell", "Alacritty"), s("Files", "Files"), s("a - b", "")], ["main.rs - macshell", "Files", "a - b"]);
    }
    #[test]
    fn spans() {
        assert_eq!([59, 3700, 90000].map(super::long), ["0m", "1h 1m", "1d 1h"]);
    }
}
