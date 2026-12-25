//! The menu bar. Left: logo and the app's menus. Right: workspaces, tray, status, clock.
use crate::{app::{App, Spec}, gfx::*, menu, menus, ui::*};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, shell::wlr_layer::{Anchor, Layer}};

/// As it is without settings; draw with `height()`
pub const HEIGHT: f32 = 34.;
thread_local!(static NOW: std::cell::Cell<f32> = const { std::cell::Cell::new(HEIGHT) });
/// How high the bar is: `bar.height` in the settings
pub fn height() -> f32 {
    NOW.get()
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
    changed(a);
}
/// The settings of the bar or the clock changed.
pub fn changed(a: &mut App) {
    let h = a.store.num("bar", "height", HEIGHT as f64).clamp(26., 48.) as f32;
    if h != NOW.replace(h) {
        for w in a.wins.iter().filter(|w| w.spec.name == "bar").map(|w| w.id).collect::<Vec<_>>() {
            a.place(w, |s| (s.size.1, s.zone) = (h as u32, h as i32));
        }
    }
    let mut t = a.s.bar.timer.take();
    a.cancel(&mut t);
    tick(a);
}
fn tick(a: &mut App) {
    let seconds = a.store.bool("clock", "seconds", false);
    let format = match (a.store.bool("clock", "hours24", true), seconds) {
        (true, false) => "%H:%M",
        (true, true) => "%H:%M:%S",
        (false, false) => "%-I:%M %p",
        _ => "%-I:%M:%S %p",
    };
    let day = match a.store.str("clock", "date", "full") { "none" => "", "day" => "%a  ", _ => "%a %-d %b  " };
    let now = time(&format!("{day}{format}"), None);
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
            a.open(Spec { layer: Layer::Top, anchor: Anchor::TOP | Anchor::LEFT | Anchor::RIGHT, size: (0, height() as u32), zone: height() as i32, ..Spec::layer("bar", &o.name, view) });
        }
    }
    if a.s.sys.awake {
        a.inhibit_idle(true);
    }
}

/// The highlight all items share; `f` gets the button, on press. True while hovered.
pub fn button(ui: &mut Ui, x: f32, w: f32, active: bool, f: impl Fn(&mut App, u8) + 'static) -> bool {
    let b = r(x, 0., w, height()).mid(w, 26.);
    // The whole height is the target, so the screen edge works.
    let over = ui.press(r(x, 0., w, height()), f);
    let c = ui.th.ink.a(if active { 0.22 } else if over { 0.1 } else { 0. });
    ui.c.rect(b, 6., c);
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
    ui.blur(ui.all(), 0.);
    let bg = if ui.th.light { Col::WHITE } else { Col(0.07, 0.07, 0.08, 1.) }.a(a.store.num("bar", "opacity", 43.) as f32 / 100.);
    ui.c.rect(ui.all(), 0., bg);

    // Logo
    let out = ui.out.clone();
    let mut x = 8.;
    let on = menu::is_open(a, "logo");
    let o = out.clone();
    button(ui, x, 30., on, move |a, n| match (n, menu::is_open(a, "logo")) {
        (3, _) => crate::ipc::shell(a, &["spotlight", "toggle"]),
        (_, true) => a.close_popup(),
        _ => menus::open_logo(a, &o),
    });
    let o = out.clone();
    slide(ui, x, 30., move |a| if !menu::is_open(a, "logo") { menus::open_logo(a, &o) });
    let px = (20. * ui.c.s) as u32;
    if let Some(p) = logo(px, ui.th.light) {
        ui.c.image(&p, r(x + 5., ((height() - 20.) / 2.).round(), 20., 20.), 0., 1.);
    }
    x += 30.;

    // Menus of the app
    let mut titles = menus::titles(a, &out);
    titles.truncate(match a.store.str("bar", "menus", "all") { "none" => 0, "name" => 1, _ => 99 });
    let mut at = vec![];
    for (i, t) in titles.iter().enumerate() {
        let f = if i == 0 { font(13.).bold() } else { font(13.).medium() };
        let tw = ui.width(t, f).min(180.);
        let owner = format!("app:{i}:{out}");
        let on = menu::is_open(a, &owner);
        let (o, own) = (out.clone(), owner.clone());
        button(ui, x, tw + 18., on, move |a, _| if menu::is_open(a, &own) { a.close_popup() } else { menus::open_app(a, &o, i) });
        let o = out.clone();
        slide(ui, x, tw + 18., move |a| if !menu::is_open(a, &owner) { menus::open_app(a, &o, i) });
        ui.text(r(x + 9., 0., tw + 1., height()), t, f, Al::Left);
        at.push(x);
        x += tw + 18.;
    }
    a.s.bar.titles.insert(out.clone(), at);

    // Right to left, as listed in the settings
    let mut right = ui.w - 8.;
    for id in items(a).iter().rev() {
        let left = match id.as_str() {
            "spaces" => crate::spaces::bar_item(a, ui, right),
            "tray" => crate::tray::bar_item(a, ui, right),
            "ai" => crate::ai::bar_item(a, ui, right),
            "battery" => crate::battery::bar_item(a, ui, right),
            "control" => crate::control::bar_item(a, ui, right),
            "clock" => clock(a, ui, right),
            _ => id.strip_prefix("plugin:").map_or(right, |p| crate::plugins::bar_item(a, ui, right, p)),
        };
        // Items without anything to show take no gap either.
        right = if left < right { left - 6. } else { right };
    }
}

pub const ITEMS: [(&str, &str); 6] = [("spaces", "Workspaces"), ("tray", "App Icons"), ("ai", "AI Usage"), ("battery", "Battery"), ("control", "Control Center"), ("clock", "Clock")];
/// Ids on the right side, left to right: `bar.items` in the settings. Plugins are "plugin:NAME".
pub fn items(a: &App) -> Vec<String> {
    match a.store.get("bar", "items").as_array() {
        Some(l) => l.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        None => ITEMS.iter().map(|i| i.0.to_string()).collect(),
    }
}
fn clock(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let f = font(13.).medium();
    let text = a.s.bar.clock.clone();
    // Digits differ in width; the bar should not twitch every second.
    let widest = if a.store.bool("clock", "seconds", false) { text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect() } else { text.clone() };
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
