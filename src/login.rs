//! What the lock screen and the login screen share: wallpaper, clock, password field, power buttons.
use crate::{app::{App, run}, bar::time, battery::{self, Look, Sample}, gfx::*, sys, ui::*};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::{Keysym as K, Modifiers}};
use std::{collections::HashMap, path::PathBuf, time::Instant};
use tiny_skia::Pixmap;
use zbus::{blocking::Connection, zvariant::{OwnedObjectPath, OwnedValue}};

/// Text that must not stay in memory: it never moves, and is overwritten when removed.
pub struct Secret(Vec<u8>);
const MAX: usize = 511; // what PAM's own tools take
impl Default for Secret {
    fn default() -> Secret {
        Secret(Vec::with_capacity(MAX))
    }
}
impl Drop for Secret {
    fn drop(&mut self) {
        self.clear();
    }
}
/// A plain `fill(0)` before freeing may be optimized away.
pub fn wipe(b: &mut [u8]) {
    b.iter_mut().for_each(|b| unsafe { std::ptr::write_volatile(b, 0) });
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}
impl Secret {
    pub fn clear(&mut self) {
        wipe(&mut self.0);
        self.0.clear();
    }
    pub fn take(&mut self) -> Secret {
        std::mem::take(self)
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
    pub fn text(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("")
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// What to show on the screen
    pub fn dots(&self) -> String {
        "•".repeat(self.text().chars().count())
    }
    /// Editing at the end only. True when the key was used.
    pub fn key(&mut self, k: &Key) -> bool {
        match k.sym {
            K::BackSpace if !k.ctrl => {
                let n = self.text().char_indices().last().map_or(0, |c| c.0);
                wipe(&mut self.0[n..]);
                self.0.truncate(n);
            }
            K::BackSpace => self.clear(),
            K::u if k.ctrl => self.clear(),
            _ => match &k.text {
                Some(t) if !k.ctrl && !k.alt && !k.logo && !t.is_empty() && !t.chars().any(char::is_control) => {
                    if self.0.len() + t.len() <= MAX {
                        self.0.extend_from_slice(t.as_bytes());
                    }
                }
                _ => return false,
            },
        }
        true
    }
}

struct Picture {
    size: (u32, u32),
    img: Option<Pixmap>,
    fade: Tween,
}
#[derive(Default)]
pub struct State {
    pub typed: Secret,
    /// The answer is no secret, e.g. a code
    pub visible: bool,
    pub prompt: String,
    pub message: String,
    pub busy: bool,
    /// 0 the field, 1 to 3 the power buttons, more: up to the caller
    pub focus: usize,
    shaken: Option<Instant>,
    battery: Option<Sample>,
    timer: Option<RegistrationToken>,
    pictures: HashMap<u32, Picture>,
}
pub fn begin(a: &mut App) {
    end(a);
    tick(a);
}
pub fn end(a: &mut App) {
    let mut t = std::mem::take(&mut a.s.login).timer;
    a.cancel(&mut t);
}
pub fn redraw(a: &mut App) {
    a.redraw("lock");
    a.redraw("greeter");
}
/// Clock and battery: now, and with every new minute. Call it again after sleep.
pub fn tick(a: &mut App) {
    let mut t = a.s.login.timer.take();
    a.cancel(&mut t);
    redraw(a);
    a.bg(charge, |a, b| if a.s.login.battery != b {
        a.s.login.battery = b;
        redraw(a);
    });
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    a.s.login.timer = Some(a.after(60_000 - ms % 60_000 + 20, |a| {
        a.s.login.timer = None;
        tick(a);
    }));
}
/// From the kernel, as the login screen may have no UPower
fn charge() -> Option<Sample> {
    let dir = std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("BAT")))?;
    let read = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap_or_default().trim().to_string();
    let status = read("status");
    Some(Sample {
        level: read("capacity").parse::<u8>().ok()?.min(100),
        charging: status == "Charging",
        plugged: matches!(status.as_str(), "Charging" | "Full" | "Not charging"),
        saver: std::fs::read_to_string("/sys/firmware/acpi/platform_profile").is_ok_and(|p| p.trim() == "low-power"),
    })
}
/// Shakes the field, as macOS does on a wrong password
pub fn fail(a: &mut App, message: &str) {
    let s = &mut a.s.login;
    (s.busy, s.message, s.shaken) = (false, message.into(), Some(Instant::now()));
    redraw(a);
}
pub fn power(a: &mut App, what: &str) {
    match what {
        // Nobody is logged in, so there is nothing to lock first.
        "suspend" if a.greeter => run(&["systemctl", "suspend"]),
        _ => sys::power(a, what),
    }
}
const POWER: [(&str, &str, &str); 3] = [("bedtime", "Sleep", "suspend"), ("restart_alt", "Restart", "restart"), ("power_settings_new", "Shut Down", "shutdown")];

/// For `Spec::mods`, so the Caps Lock hint follows the key
pub fn mods(a: &mut App, _: u32, _: Modifiers) {
    redraw(a);
}
/// True when the field was submitted. `extra`: how many things of the caller take the focus.
pub fn key(a: &mut App, k: &Key, extra: usize) -> bool {
    let s = &mut a.s.login;
    let n = POWER.len() + 1 + extra;
    match k.sym {
        K::Tab | K::ISO_Left_Tab => s.focus = (s.focus + if k.shift { n - 1 } else { 1 }) % n,
        K::Return | K::KP_Enter if s.focus == 0 => return !s.busy && !k.repeat,
        K::Return | K::KP_Enter | K::space if (1..=POWER.len()).contains(&s.focus) => {
            if !k.repeat {
                let f = s.focus;
                power(a, POWER[f - 1].2);
            }
        }
        K::Escape => {
            s.typed.clear();
            s.message.clear();
            s.focus = 0;
        }
        _ => if !s.busy && s.typed.key(k) {
            s.message.clear();
            s.focus = 0;
        },
    }
    redraw(a);
    false
}

// ---- drawing
const fn white(o: f32) -> Col {
    Col::WHITE.a(o)
}
/// Blurred wallpaper, date and time, battery
pub fn scene(a: &mut App, ui: &mut Ui, wallpaper: &str) {
    ui.c.gradient(ui.all(), 0., Col::hex(0x2c3446), Col::hex(0x17181c));
    let size = ((ui.w * ui.c.s).round() as u32, (ui.h * ui.c.s).round() as u32);
    let id = ui.win;
    match a.s.login.pictures.get(&id) {
        Some(p) if p.size == size => if let Some(i) = &p.img {
            let o = ui.tween(&p.fade);
            ui.c.image(i, ui.all(), 0., o);
        },
        _ => {
            a.s.login.pictures.insert(id, Picture { size, img: None, fade: Tween::still(1.) });
            let p = PathBuf::from(wallpaper);
            a.bg(move || blurred(p, size), move |a, i| {
                if let Some(p) = a.s.login.pictures.get_mut(&id).filter(|p| p.size == size) {
                    (p.img, p.fade) = (i, Tween::new(0., 1., 250, Ease::Out));
                    a.redraw_win(id);
                }
            });
        }
    }
    let y = (ui.h * 0.1).round();
    ui.text(r(0., y, ui.w, 28.), &time("%A, %-d %B", None), font(22.).semi().color(white(0.9)), Al::Center);
    let h24 = a.store.bool("clock", "hours24", true);
    ui.text(r(0., y + 24., ui.w, 140.), &time(if h24 { "%H:%M" } else { "%-I:%M" }, None), font(112.).bold().color(white(0.92)), Al::Center);
    let note = a.store.str("lock", "message", "");
    ui.text(r(ui.w * 0.2, ui.h - 34., ui.w * 0.6, 20.), note, font(13.).color(white(0.8)), Al::Center);
    if let Some(s) = a.s.login.battery {
        // As in the menu bar, but light on the dark picture in light mode too
        let th = std::mem::replace(&mut ui.th, crate::skins::theme(&a.store, false));
        let look = Look::of(a);
        let x = ui.w - 18. - battery::width(ui, &look, &s);
        battery::draw(ui, &look, &s, x, 22.);
        ui.th = th;
    }
}
/// Blurred at a quarter of the size, which is much faster and looks the same
fn blurred(p: PathBuf, (w, h): (u32, u32)) -> Option<Pixmap> {
    let mut small = load(&p, (w / 4).max(1), (h / 4).max(1), true)?;
    blur(&mut small, 3);
    let mut out = Pixmap::new(w, h)?;
    let all = r(0., 0., w as f32, h as f32);
    let mut c = Canvas::new(out.as_mut(), 1.);
    c.image(&small, all, 0., 1.);
    c.rect(all, 0., Col::BLACK.a(0.2));
    Some(out)
}
/// A round picture, or the first letter
pub fn avatar(ui: &mut Ui, b: R, name: &str, face: &str, opacity: f32) {
    let px = (b.w * ui.c.s * 1.5) as u32;
    match ui.g.icons.get(face, px, false) {
        Some(i) => ui.c.image(&i, b, b.w / 2., opacity),
        None => {
            ui.c.rect(b, b.w / 2., white(0.25 * opacity));
            let l: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
            ui.text(b, &l, font((b.w * 0.46).round()).semi().color(white(opacity)), Al::Center);
        }
    }
}
/// Where the avatar goes, 58 high, with the name right below: the rest is `form`.
pub fn top(ui: &Ui) -> f32 {
    (ui.h * 0.91 - 209.).round()
}
/// Field, message and power buttons
pub fn form(a: &mut App, ui: &mut Ui, submit: fn(&mut App)) {
    let y = top(ui) + 94.;
    let t = a.s.login.shaken.map_or(1e9, |t| ui.now.saturating_duration_since(t).as_secs_f32() * 1000.);
    let mut dx = 0.;
    if t < 510. && !ui.th.calm {
        ui.again();
        dx = match t % 170. {
            t if t < 45. => t / 5.,
            t if t < 125. => 9. - (t - 45.) * 0.225,
            t => (t - 170.) / 5.,
        };
    }
    let s = &a.s.login;
    // Omarchy: a wide box with a thick edge
    let boxy = ui.th.kit == Kit::Omarchy;
    let fw = if boxy { 380. } else { 210. };
    let b = r((ui.w / 2. - fw / 2.).round() + dx, y, fw, 32.);
    if boxy {
        ui.c.rect(b.inset(-4.), 0., ui.th.base.a(0.8));
        ui.c.border(b.inset(-4.), 0., 2., if s.focus == 0 { ui.th.primary } else { ui.th.primary.a(0.5) });
    } else {
        ui.c.rect(b, 16., white(0.2));
        ui.c.border(b, 16., 1., white(if s.focus == 0 { 0.45 } else { 0.22 }));
    }
    let caps = a.wl.mods.caps_lock;
    let empty = s.typed.is_empty();
    ui.press(b, |a, _| {
        a.s.login.focus = 0;
        redraw(a);
    });
    let room = r(b.x + 14., b.y, fw - 14. - if caps && !empty { 54. } else { 32. }, 32.);
    let f = font(14.).color(Col::WHITE);
    let dots = if s.visible { 0 } else { s.typed.text().chars().count() };
    let w = if s.visible { ui.width(s.typed.text(), f) } else { dots as f32 * 9. };
    let x = room.x - (w + 3. - room.w).max(0.);
    if empty {
        let p = if s.busy { "Checking…" } else if s.prompt.is_empty() { "Enter Password" } else { &s.prompt };
        ui.text(r(room.x + 4., room.y, room.w - 4., room.h), p, font(13.).color(white(0.65)), Al::Left);
    } else {
        ui.set_clip(Some((room, 0.)));
        if s.visible {
            ui.text(r(x, b.y, w + 4., 32.), s.typed.text(), f, Al::Left);
        }
        for i in 0..dots {
            ui.c.rect(r(x + i as f32 * 9., b.cy() - 3., 6., 6.), 3., Col::WHITE);
        }
    }
    if s.focus == 0 && !s.busy && ui.focused {
        ui.c.rect(r(x + w + 1., b.cy() - 8., 1.5, 16.), 0.7, Col::WHITE);
    }
    ui.set_clip(None);
    let go = r(b.right() - 28., b.y + 5., 22., 22.);
    if !empty {
        ui.glyph(go, "arrow_circle_right", 20., Col::WHITE);
        ui.click(go, submit);
    }
    if caps {
        ui.glyph(if empty { go } else { r(go.x - 23., go.y, 22., 22.) }, "keyboard_capslock", 18., white(0.85));
    }
    let m = if s.message.is_empty() && caps { "Caps Lock is on" } else { &s.message };
    ui.para(ui.w / 2. - 220., y + 41., 440., m, font(12.).color(Col::WHITE), 2, Al::Center);

    let f = font(11.).color(Col::WHITE);
    let ws: Vec<f32> = POWER.iter().map(|p| ui.width(p.1, f).max(22.)).collect();
    let mut x = ui.w / 2. - (ws.iter().sum::<f32>() + 68.) / 2.;
    let y = y + 76.;
    for (i, (p, w)) in POWER.into_iter().zip(ws).enumerate() {
        let b = r(x - 10., y - 6., w + 20., 51.);
        x += w + 34.;
        let on = a.s.login.focus == i + 1;
        let over = ui.click(b, move |a| power(a, p.2));
        if on || over {
            ui.c.rect(b, 11., white(if on { 0.24 } else { 0.12 }));
        }
        let c = white(if on || over { 1. } else { 0.8 });
        ui.glyph(r(b.x, y, b.w, 22.), p.0, 22., c);
        ui.text(r(b.x, y + 24., b.w, 15.), p.1, f.color(c), Al::Center);
    }
}

// ---- who and where
pub struct User {
    pub uid: u32,
    pub name: String,
    pub full: String,
    pub shell: String,
}
impl User {
    /// A line of /etc/passwd
    pub fn parse(l: &str) -> Option<User> {
        let f: Vec<&str> = l.split(':').collect();
        let full = f.get(4)?.split(',').next().filter(|n| !n.is_empty()).unwrap_or(f[0]);
        Some(User { uid: f[2].parse().ok()?, name: f[0].into(), full: full.into(), shell: f.get(6)?.trim().into() })
    }
}
/// Asks the system, not the environment, who someone is.
pub fn user(uid: u32) -> Option<User> {
    let s = |p: *const libc::c_char| if p.is_null() { String::new() } else { unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned() };
    unsafe {
        let (mut pw, mut buf, mut res) = (std::mem::zeroed::<libc::passwd>(), vec![0; 16384], std::ptr::null_mut());
        libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut res);
        if res.is_null() {
            return None;
        }
        User::parse(&format!("{}:x:{uid}::{}::{}", s(pw.pw_name), s(pw.pw_gecos).replace(':', " "), s(pw.pw_shell)))
    }
}
pub const LOGIND: &str = "org.freedesktop.login1";
/// Our logind session. A service of the user has none itself, so then it's the one on the screen.
pub fn session(c: &Connection) -> Option<(String, OwnedObjectPath)> {
    if let Ok(id) = std::env::var("XDG_SESSION_ID") {
        if let Ok(m) = c.call_method(Some(LOGIND), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"), "GetSession", &(&id,)) {
            return Some((id, m.body().deserialize().ok()?));
        }
    }
    let m = c.call_method(Some(LOGIND), "/org/freedesktop/login1/user/self", Some("org.freedesktop.DBus.Properties"), "Get", &("org.freedesktop.login1.User", "Display")).ok()?;
    m.body().deserialize::<OwnedValue>().ok()?.try_into().ok()
}
