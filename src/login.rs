//! What the lock screen and the login screen share: wallpaper, clock, password field, power buttons.
use crate::{app::{App, Spec, run}, bar::time, battery::{self, Look, Sample}, gfx::*, sys, ui::*};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::{Keysym as K, Modifiers}, shell::wlr_layer::Anchor};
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
    /// Size, source, blur and darkness
    of: ((u32, u32), String, usize, u32),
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
    /// Only shown to have a look: nothing on it works
    preview: bool,
}
pub fn begin(a: &mut App) {
    end(a);
    tick(a);
}
pub fn end(a: &mut App) {
    let State { timer: mut t, mut pictures, .. } = std::mem::take(&mut a.s.login);
    a.cancel(&mut t);
    // The small one in the settings may still show.
    pictures.retain(|id, _| *id == SMALL);
    a.s.login.pictures = pictures;
}
pub fn redraw(a: &mut App) {
    a.redraw("lock");
    a.redraw("greeter");
    a.redraw(PREVIEW);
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
        _ if a.s.login.preview => a.close_popup(),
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
/// What the login screen of a system looks like. `login.style` chooses one, or it follows the desktop.
pub struct Place {
    clock: Clock,
    /// Diameter of the picture; 0 is none
    face: f32,
    field: (f32, f32),
    /// Its corners in real pixels, whatever the theme's are
    round: f32,
    look: Field,
    /// The form in the middle instead of at the bottom
    middle: bool,
    /// Power buttons in the corner instead of below the field
    corner: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum Clock {
    /// Size and height on the screen; the date above, or else below
    Big(f32, f32, bool),
    /// Hours over minutes, in the accent
    Stacked,
    /// One line at the top
    Small,
    None,
}
#[derive(Clone, Copy, PartialEq)]
enum Field {
    Glass,
    Solid,
    /// With a line in the accent
    Line,
    /// Omarchy: a thick edge
    Box,
}
pub fn place(style: &str) -> Place {
    let p = |clock, face, field, round, look, middle, corner| Place { clock, face, field, round, look, middle, corner };
    match style {
        "ipados" => p(Clock::Big(124., 0.09, true), 76., (240., 38.), 19., Field::Glass, true, true),
        "material" => p(Clock::Stacked, 58., (290., 48.), 24., Field::Solid, false, true),
        "android17" => p(Clock::Stacked, 58., (300., 54.), 27., Field::Glass, false, true),
        "chromeos" => p(Clock::Small, 96., (280., 42.), 21., Field::Solid, true, true),
        "fluent" => p(Clock::Big(84., 0.08, false), 140., (290., 36.), 5., Field::Line, true, true),
        "windows10" => p(Clock::Big(84., 0.08, false), 150., (290., 36.), 0., Field::Line, true, true),
        "plasma" => p(Clock::Big(76., 0.12, false), 104., (260., 34.), 4., Field::Solid, true, false),
        "gnome" | "ubuntu" => p(Clock::Small, 112., (300., 42.), 12., Field::Solid, true, true),
        "elementary" => p(Clock::Big(72., 0.1, false), 84., (250., 34.), 6., Field::Solid, true, true),
        "omarchy" => p(Clock::None, 0., (480., 60.), 0., Field::Box, true, true),
        _ => p(Clock::Big(112., 0.1, true), 58., (210., 32.), 16., Field::Glass, false, false),
    }
}
/// The one that is on, with what the settings change about it
fn now(a: &App) -> Place {
    let id = match a.store.str("login", "style", "theme") { "theme" => a.theme.style, id => id };
    let mut p = place(id);
    p.clock = match a.store.str("login", "clock", "theme") {
        "none" => Clock::None,
        "small" => Clock::Small,
        "large" => Clock::Big(112., 0.1, true),
        "stacked" => Clock::Stacked,
        _ => p.clock,
    };
    match a.store.str("login", "picture", "theme") {
        "none" => p.face = 0.,
        "small" => p.face = 58.,
        "large" => p.face = 120.,
        _ => {}
    }
    p.corner = match a.store.str("login", "power", "theme") { "corner" => true, "below" => false, _ => p.corner };
    p
}
/// Room for the name between the picture and the field
const NAME: f32 = 36.;
/// How large a style is on a small screen, for the settings: height is 1
pub fn sketch(ui: &mut Ui, b: R, style: &str) {
    let (p, th, k) = (place(style), ui.th, b.h / 700.);
    ui.c.gradient(b, 8., th.primary.mix(Col::BLACK, 0.45), th.primary.mix(Col::BLACK, 0.75));
    let bar = |ui: &mut Ui, w: f32, h: f32, y: f32, c: Col| ui.c.rect(r(b.cx() - w / 2., b.y + y, w, h), 1.5, c);
    match p.clock {
        Clock::Big(size, y, above) => {
            bar(ui, size * k * 2.6, size * k * 0.8, b.h * y + if above { 5. } else { 1. }, white(0.9));
            bar(ui, 18., 2., b.h * y + if above { 1. } else { size * k + 1. }, white(0.6));
        }
        Clock::Stacked => for i in 0..2 { bar(ui, 20., 9., 8. + i as f32 * 11., th.primary.mix(Col::WHITE, 0.4)) },
        Clock::Small => bar(ui, 16., 2., 4., white(0.8)),
        Clock::None => {}
    }
    let (d, fw, fh) = (p.face * k * 1.15, p.field.0 * k * 1.1, (p.field.1 * k * 1.4).max(4.));
    let y = if p.middle { b.cy() - (d + fh + 5.) / 2. + if matches!(p.clock, Clock::Big(..)) { 5. } else { 0. } } else { b.bottom() - d - fh - 14. };
    ui.c.rect(r(b.cx() - d / 2., y, d, d), d / 2., white(0.85));
    let f = r(b.cx() - fw / 2., y + d + 5., fw, fh);
    let round = p.round * k * 1.4 / th.round.max(0.1);
    ui.c.rect(f, round, if p.look == Field::Box { th.base } else { white(0.35) });
    match p.look {
        Field::Box => ui.c.border(f, 0., 1.2, th.primary),
        Field::Line => ui.c.rect(r(f.x, f.bottom() - 1., f.w, 1.), 0., th.primary),
        _ => {}
    }
    for i in 0..3 {
        let at = if p.corner { (b.right() - 8. - i as f32 * 5., b.bottom() - 7.) } else { (b.cx() - 7.5 + i as f32 * 6., f.bottom() + 4.) };
        ui.c.rect(r(at.0, at.1, 3., 3.), 1.5, white(0.8));
    }
}
/// The picture for the background: one of its own, or the wallpaper
pub fn background(a: &App) -> String {
    let own = a.store.str("login", "file", "");
    if a.store.str("login", "back", "wallpaper") == "file" && !own.is_empty() { own.into() } else { crate::wallpaper::path(a) }
}
/// Background, date and time, battery
pub fn scene(a: &mut App, ui: &mut Ui, wallpaper: &str) {
    let plain = a.store.str("login", "back", "wallpaper") == "color";
    if plain {
        ui.c.rect(ui.all(), 0., crate::skins::theme(&a.store, false).base);
    } else {
        ui.c.gradient(ui.all(), 0., Col::hex(0x2c3446), Col::hex(0x17181c));
    }
    let size = ((ui.w * ui.c.s).round() as u32, (ui.h * ui.c.s).round() as u32);
    let id = ui.win;
    let (soft, dim) = (a.store.num("login", "blur", 3.) as usize, a.store.num("login", "dim", 20.) as u32);
    let of = (size, wallpaper.to_string(), soft, dim);
    if !plain && a.s.login.pictures.get(&id).is_none_or(|p| p.of != of) {
        // The old one stays until the new one is there.
        let img = a.s.login.pictures.remove(&id).and_then(|p| p.img);
        a.s.login.pictures.insert(id, Picture { of: of.clone(), img, fade: Tween::still(1.) });
        let p = PathBuf::from(wallpaper);
        a.bg(move || blurred(p, size, soft, dim as f32 / 100.), move |a, i| {
            if let Some(p) = a.s.login.pictures.get_mut(&id).filter(|p| p.of == of) {
                let from = if p.img.is_some() { 1. } else { 0. };
                (p.img, p.fade) = (i, Tween::new(from, 1., 250, Ease::Out));
                a.redraw_win(id);
                if id == SMALL {
                    a.redraw("settings");
                }
            }
        });
    }
    if let (Some(p), false) = (a.s.login.pictures.get(&id), plain) {
        if let Some(i) = &p.img {
            let o = ui.tween(&p.fade);
            ui.c.image(i, ui.all(), 0., o);
        }
    }
    let h24 = a.store.bool("clock", "hours24", true);
    let (date, clock) = (time("%A, %-d %B", None), time(if h24 { "%H:%M" } else { "%-I:%M" }, None));
    match now(a).clock {
        Clock::Big(size, y, above) => {
            let y = (ui.h * y).round();
            let (d, c) = if above { (y, y + 24.) } else { (y + size * 1.2, y) };
            let f = font(size).color(white(0.92));
            ui.text(r(0., c, ui.w, size * 1.25), &clock, if above { f.bold() } else { f.semi() }, Al::Center);
            ui.text(r(0., d, ui.w, 28.), &date, font(22.).semi().color(white(0.9)), Al::Center);
        }
        Clock::Stacked => {
            let size = (ui.h * 0.19).min(170.);
            let c = crate::skins::theme(&a.store, false).primary.mix(Col::WHITE, 0.35);
            let y = (ui.h * 0.08).round();
            ui.text(r(0., y, ui.w, 26.), &date, font(20.).medium().color(white(0.9)), Al::Center);
            for (i, t) in clock.split(':').enumerate() {
                ui.text(r(0., y + 30. + i as f32 * size * 0.92, ui.w, size * 1.1), &format!("{t:0>2}"), font(size).bold().color(c), Al::Center);
            }
        }
        Clock::Small => ui.text(r(0., 8., ui.w, 22.), &format!("{date}  {clock}"), font(14.).semi().color(white(0.92)), Al::Center),
        Clock::None => {}
    }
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
/// Name of the window that shows it without locking
const PREVIEW: &str = "loginPreview";
/// Stands for a window in the small one of the settings
const SMALL: u32 = u32::MAX;
/// The whole screen as it will look, until a click or Escape
pub fn preview(a: &mut App) {
    let spec = Spec { anchor: Anchor::all(), size: (0, 0), fade: 160, ..Spec::layer(PREVIEW, "", |a, ui| {
        ui.press(ui.all(), |a, _| a.close_popup());
        crate::lock::draw(a, ui, |a| a.close_popup());
        let t = "Preview: click or press Escape to close";
        let w = ui.width(t, font(12.)) + 28.;
        let b = r(16., 14., w, 28.);
        ui.c.rect(b, 14., Col::BLACK.a(0.55));
        ui.text(b, t, font(12.).color(white(0.9)), Al::Center);
    }).keys(|a, _, k| match k.sym {
        K::Escape => a.close_popup(),
        _ => if key(a, k, 0) { a.close_popup() },
    }) };
    a.open_popup(Spec { mods: Some(mods), ..spec }, 0., Some(end));
    begin(a);
    a.s.login.preview = true;
}
/// The same small, in the box `b`
pub fn miniature(a: &mut App, ui: &mut Ui, b: R) {
    let o = a.out(&ui.out);
    let k = ui.c.s * b.w / o.w as f32;
    let Some(mut p) = Pixmap::new((b.w * ui.c.s).round() as u32, (b.h * ui.c.s).round() as u32) else { return };
    let mut sub = Ui { c: Canvas::new(p.as_mut(), k), g: &mut *ui.g, th: ui.th, win: SMALL, out: ui.out.clone(), w: b.w * ui.c.s / k, h: b.h * ui.c.s / k, mouse: None, down: None, focused: false, now: ui.now, hits: vec![], blur: vec![], input: None, want: None, again: false, clip: None, mark: None, tint: None, from: 0., zoom: 1. };
    crate::lock::draw(a, &mut sub, |_| {});
    let again = sub.again;
    drop(sub);
    ui.again |= again;
    ui.c.shadow(b, 10., 12., 4., 0.25);
    ui.c.image(&p, b, 10., 1.);
}
/// Blurred at a quarter of the size, which is much faster and looks the same
fn blurred(p: PathBuf, (w, h): (u32, u32), soft: usize, dim: f32) -> Option<Pixmap> {
    let part = if soft == 0 { 1 } else { 4 };
    let mut small = load(&p, (w / part).max(1), (h / part).max(1), true)?;
    if soft > 0 {
        blur(&mut small, soft as _);
    }
    let mut out = Pixmap::new(w, h)?;
    let all = r(0., 0., w as f32, h as f32);
    let mut c = Canvas::new(out.as_mut(), 1.);
    c.image(&small, all, 0., 1.);
    c.rect(all, 0., Col::BLACK.a(dim));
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
/// Where the picture goes and how large it is, with the name right below: the rest is `form`.
pub fn top(a: &App, ui: &Ui) -> (f32, f32) {
    let p = now(a);
    let below = if p.corner { 0. } else { 83. };
    let y = if p.middle { ui.h * 0.53 - (p.face + NAME + p.field.1) / 2. } else { ui.h * 0.91 + 6. - below - p.field.1 - NAME - p.face };
    // Room for a large clock on a low screen
    let least = match p.clock { Clock::Big(size, y, _) => ui.h * y + size * 1.2 + 40., Clock::Stacked => ui.h * 0.08 + 40. + (ui.h * 0.19).min(170.) * 2., _ => 40. };
    (y.max(least).min(ui.h - p.field.1 - NAME - p.face - below - 50.).round(), p.face)
}
/// Field, message and power buttons
pub fn form(a: &mut App, ui: &mut Ui, submit: fn(&mut App)) {
    let p = now(a);
    let (y, face) = top(a, ui);
    let y = y + face + NAME;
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
    let (fw, fh) = p.field;
    let b = r((ui.w / 2. - fw / 2.).round() + dx, y, fw, fh);
    let on = s.focus == 0;
    let dark = crate::skins::theme(&a.store, false);
    // The theme's corners do not count here.
    let round = if p.round * 2. >= fh { fh / 2. } else { p.round / dark.round.max(0.1) };
    match p.look {
        Field::Glass => {
            ui.c.rect(b, round, white(0.2));
            ui.c.border(b, round, 1., white(if on { 0.45 } else { 0.22 }));
        }
        Field::Solid => {
            ui.c.rect(b, round, dark.base.mix(dark.ink, 0.08).a(0.9));
            ui.c.border(b, round, if on { 2. } else { 1. }, if on { dark.primary } else { white(0.15) });
        }
        Field::Line => {
            ui.c.rect(b, round, dark.base.a(0.75));
            ui.c.border(b, round, 1., white(0.2));
            ui.c.rect(r(b.x + 1., b.bottom() - 2., b.w - 2., 2.), 0., if on { dark.primary } else { white(0.5) });
        }
        Field::Box => {
            ui.c.rect(b, 0., dark.base.a(0.85));
            ui.c.border(b, 0., 3., if on { dark.primary } else { dark.primary.a(0.5) });
        }
    }
    let caps = a.wl.mods.caps_lock;
    let empty = s.typed.is_empty();
    ui.press(b, |a, _| {
        a.s.login.focus = 0;
        redraw(a);
    });
    let room = r(b.x + 14., b.y, fw - 14. - if caps && !empty { 54. } else { 32. }, fh);
    let f = font(14.).color(Col::WHITE);
    let dots = if s.visible { 0 } else { s.typed.text().chars().count() };
    let w = if s.visible { ui.width(s.typed.text(), f) } else { dots as f32 * 9. };
    let x = room.x - (w + 3. - room.w).max(0.);
    if empty {
        let p = if s.busy { "Checking…" } else if s.prompt.is_empty() { "Enter Password" } else { &s.prompt };
        ui.text(r(room.x + 4., room.y, room.w - 4., room.h), p, font(if fh > 50. { 15. } else { 13. }).color(white(0.65)), Al::Left);
    } else {
        ui.set_clip(Some((room, 0.)));
        if s.visible {
            ui.text(r(x, b.y, w + 4., fh), s.typed.text(), f, Al::Left);
        }
        for i in 0..dots {
            ui.c.rect(r(x + i as f32 * 9., b.cy() - 3., 6., 6.), 3., Col::WHITE);
        }
    }
    if s.focus == 0 && !s.busy && ui.focused {
        ui.c.rect(r(x + w + 1., b.cy() - 8., 1.5, 16.), 0.7, Col::WHITE);
    }
    ui.set_clip(None);
    let go = r(b.right() - 28. - (fh - 32.) / 4., b.cy() - 11., 22., 22.);
    if !empty {
        ui.glyph(go, "arrow_circle_right", 20., Col::WHITE);
        ui.click(go, submit);
    }
    if caps {
        ui.glyph(if empty { go } else { r(go.x - 23., go.y, 22., 22.) }, "keyboard_capslock", 18., white(0.85));
    }
    let m = if s.message.is_empty() && caps { "Caps Lock is on" } else { &s.message };
    ui.para(ui.w / 2. - 220., y + fh + 9., 440., m, font(12.).color(Col::WHITE), 2, Al::Center);

    if p.corner {
        // From the right: shut down, restart, sleep
        for (i, p) in POWER.into_iter().enumerate() {
            let b = r(ui.w - 22. - 42. * (POWER.len() - i) as f32 + 2., ui.h - 60., 40., 40.);
            let on = a.s.login.focus == i + 1;
            let over = ui.click(b, move |a| power(a, p.2));
            ui.c.rect(b, 20., white(if on { 0.28 } else if over { 0.18 } else { 0. }));
            ui.glyph(b, p.0, 21., white(if on || over { 1. } else { 0.85 }));
        }
        return;
    }
    let f = font(11.).color(Col::WHITE);
    let ws: Vec<f32> = POWER.iter().map(|p| ui.width(p.1, f).max(22.)).collect();
    let mut x = ui.w / 2. - (ws.iter().sum::<f32>() + 68.) / 2.;
    let y = y + fh + 44.;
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
