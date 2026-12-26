//! The menu bar, with items at its left, in the middle and at its right
use crate::{app::{App, Spec}, gfx::*, menu, menus, ui::*};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, shell::wlr_layer::{Anchor, Layer}};

/// As it is without settings; draw with `height()`
pub const HEIGHT: f32 = 34.;
thread_local! {
    static NOW: std::cell::Cell<f32> = const { std::cell::Cell::new(HEIGHT) };
    /// Which edge of the screen, and the free space around it
    static AT: std::cell::Cell<(Edge, f32)> = const { std::cell::Cell::new((Edge::Top, 0.)) };
    /// How wide it is at the side
    static THICK: std::cell::Cell<f32> = const { std::cell::Cell::new(48.) };
    /// Where the item under the pointer is in a bar at the side (top, height), and the screen's height
    static UNDER: std::cell::Cell<(f32, f32, f32)> = const { std::cell::Cell::new((8., 30., 1080.)) };
}
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Edge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}
/// How high the bar is, or one item of a bar at the side: `bar.height` in the settings
pub fn height() -> f32 {
    NOW.get()
}
pub fn at_bottom() -> bool {
    AT.get().0 == Edge::Bottom
}
/// The edge, when the bar stands at the left or right
pub fn side() -> Option<Edge> {
    Some(AT.get().0).filter(|e| matches!(e, Edge::Left | Edge::Right))
}
/// The room it takes at the bottom of the screen
pub fn below() -> f32 {
    if at_bottom() { AT.get().1 + height() } else { 0. }
}
/// Where a popup hangs on the bar: its left edge at `x`, `gap` away, with `pad` for the shadow.
/// At the side it is level with the item under the pointer instead.
pub fn hang(x: f32, gap: f32, pad: f32) -> (Anchor, (i32, i32, i32, i32)) {
    let (edge, margin) = AT.get();
    let y = (margin + height() + gap - pad) as i32;
    let x = (x - pad) as i32;
    if let Some(edge) = side() {
        let (top, h, screen) = UNDER.get();
        let away = (margin + THICK.get() + gap - pad) as i32;
        // In the lower half it grows upwards, so it stays on the screen.
        let low = top > screen / 2.;
        let level = (if low { screen - top - h } else { top } - pad) as i32;
        let across = if edge == Edge::Left { Anchor::LEFT } else { Anchor::RIGHT };
        let (l, r) = if edge == Edge::Left { (away, 0) } else { (0, away) };
        return (across | if low { Anchor::BOTTOM } else { Anchor::TOP }, (if low { 0 } else { level }, r, if low { level } else { 0 }, l));
    }
    if edge == Edge::Bottom { (Anchor::BOTTOM | Anchor::LEFT, (0, 0, y, x)) } else { (Anchor::TOP | Anchor::LEFT, (y, 0, 0, x)) }
}
fn floats(a: &App) -> bool {
    a.store.str("bar", "style", "full") != "full"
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
    pub logo: std::collections::HashMap<String, f32>,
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
    // Wi-Fi and Bluetooth were part of the Control Center item; a saved bar gets them once.
    if !a.store.bool("bar", "split", false) {
        let have = items(a);
        if a.store.get("bar", "items").is_array() && have.iter().any(|i| i == "control") {
            let mut l = zone(a, "items");
            if let Some(at) = l.iter().position(|i| i == "control") {
                let new = ["wifi", "bluetooth"].into_iter().filter(|n| !have.iter().any(|h| h == n)).map(String::from);
                l.splice(at..at, new);
                a.set("bar", "items", serde_json::json!(l));
            }
        }
        a.set("bar", "split", true.into());
    }
    changed(a);
}
/// The settings of the bar or the clock changed.
pub fn changed(a: &mut App) {
    let edge = match a.store.str("bar", "position", "top") { "bottom" => Edge::Bottom, "left" => Edge::Left, "right" => Edge::Right, _ => Edge::Top };
    let at = (edge, if floats(a) { a.store.num("bar", "margin", 6.) as f32 } else { 0. });
    let h = if matches!(edge, Edge::Left | Edge::Right) { 30. } else { a.store.num("bar", "height", HEIGHT as f64).clamp(26., 48.) as f32 };
    let thick = a.store.num("bar", "width", 48.).clamp(40., 64.) as f32;
    let old = AT.replace(at);
    let moved = (h != NOW.replace(h)) | (thick != THICK.replace(thick)) | (at != old);
    let bars: Vec<u32> = a.wins.iter().filter(|w| w.spec.name == "bar").map(|w| w.id).collect();
    if at.0 != old.0 && !bars.is_empty() {
        // The bar first, so it is the one at the edge when the Dock is there too
        a.close_popup();
        bars.into_iter().for_each(|w| a.close(w));
        outputs_changed(a);
        crate::dock::restart(a);
    } else if moved {
        for w in bars {
            let n = spec("");
            a.place(w, |s| (s.size, s.zone, s.margin) = (n.size, n.zone, n.margin));
        }
    }
    outputs_changed(a);
    let mut t = a.s.bar.timer.take();
    a.cancel(&mut t);
    tick(a);
}
fn spec(out: &str) -> Spec {
    let (edge, m) = AT.get();
    let m = m as i32;
    let across = Anchor::LEFT | Anchor::RIGHT;
    let along = Anchor::TOP | Anchor::BOTTOM;
    let (anchor, margin) = match edge {
        Edge::Top => (Anchor::TOP | across, (m, 0, 0, 0)),
        Edge::Bottom => (Anchor::BOTTOM | across, (0, 0, m, 0)),
        Edge::Left => (Anchor::LEFT | along, (0, 0, 0, m)),
        Edge::Right => (Anchor::RIGHT | along, (0, m, 0, 0)),
    };
    let (size, zone) = if side().is_some() { ((THICK.get() as u32, 0), THICK.get()) } else { ((0, height() as u32), height()) };
    Spec { layer: Layer::Top, anchor, size, zone: zone as i32, margin, ..Spec::layer("bar", out, view) }
}
fn tick(a: &mut App) {
    let seconds = seconds(a);
    let format = match (a.store.bool("clock", "hours24", true), seconds) {
        (true, false) => "%H:%M",
        (true, true) => "%H:%M:%S",
        (false, false) => "%-I:%M %p",
        _ => "%-I:%M:%S %p",
    };
    let day = match a.store.str("clock", "date", "full") { "none" => "", "day" => "%a  ", _ => "%a %-d %b  " };
    let own = a.store.str("clock", "format", "");
    let now = if own.is_empty() { time(&format!("{day}{format}"), None) } else { time(own, None) };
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
/// Whether the bar or the Dock is switched off on this screen: `bar.off`, `dock.off`
pub fn hidden_on(a: &App, part: &str, out: &str) -> bool {
    a.store.get(part, "off").as_array().is_some_and(|l| l.iter().any(|o| o == out))
}
pub fn outputs_changed(a: &mut App) {
    let open: Vec<String> = a.wins.iter().filter(|w| w.spec.name == "bar").map(|w| w.spec.output.clone()).collect();
    for o in a.outs.clone() {
        if hidden_on(a, "bar", &o.name) {
            let l: Vec<u32> = a.wins.iter().filter(|w| w.spec.name == "bar" && w.spec.output == o.name).map(|w| w.id).collect();
            l.into_iter().for_each(|w| a.close(w));
        } else if !open.contains(&o.name) {
            a.open(spec(&o.name));
        }
    }
    if a.s.sys.awake {
        a.inhibit_idle(true);
    }
}

/// Does the clock change every second?
fn seconds(a: &App) -> bool {
    let own = a.store.str("clock", "format", "");
    if own.is_empty() { a.store.bool("clock", "seconds", false) } else { ["%S", "%T", "%r", "%c", "%X", "%s"].iter().any(|f| own.contains(f)) }
}
/// The highlight all items share; `f` gets the button, on press. True while hovered.
pub fn button(ui: &mut Ui, x: f32, w: f32, active: bool, f: impl Fn(&mut App, u8) + 'static) -> bool {
    // The whole height is the target, so the screen edge works.
    button_in(ui, r(x, 0., w, height()), active, f)
}
pub fn button_in(ui: &mut Ui, target: R, active: bool, f: impl Fn(&mut App, u8) + 'static) -> bool {
    let b = target.mid(target.w, 26.);
    let over = ui.press(target, f);
    let (hot, on) = (ui.anim(b, over, 140), ui.anim(r(b.x, b.y - 1., b.w, 1.), active, 140));
    let c = ui.th.ink.a((0.1 * hot).max(0.22 * on));
    let round = match ui.th.kit { Kit::Material => 13., Kit::Omarchy => 0., _ => 6. };
    ui.c.rect(b, round, c);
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
    let th = ui.th;
    let color = a.store.str("bar", "color", "theme").to_string();
    let bg = match color.as_str() { "accent" => th.primary, "black" => Col::BLACK, _ => th.bar };
    let opacity = a.store.num("bar", "opacity", 43.) as f32 / 100.;
    let chosen = match a.store.str("bar", "ink", "auto") { "light" => Some(Col::WHITE), "dark" => Some(Col::hex(0x1d1d1f)), _ => None };
    // A thin tint hardly shows: then the wallpaper decides.
    let solid = opacity >= 0.5;
    let own = match color.as_str() { "accent" if solid => Some(th.on), "black" if solid => Some(Col::WHITE), _ => None };
    // One colour for the whole bar: icons that differ from each other look broken.
    let edge = AT.get().0 as usize;
    let auto = crate::wallpaper::behind(a, &ui.out, edge).filter(|_| !solid).map(|under| {
        if under + (bg.brightness() - under) * opacity > 0.55 { Col::hex(0x1d1d1f) } else { Col::WHITE }
    });
    ui.th.ink = chosen.or(own).or(auto).unwrap_or(th.ink);
    // Items pick their own colours by these.
    ui.th.light = ui.th.ink.brightness() < 0.5;
    if color == "accent" && solid {
        (ui.th.primary, ui.th.on) = (ui.th.ink, bg);
    }
    let bg = bg.a(opacity);
    ui.zoom = a.store.num("bar", "textSize", 100.) as f32 / 100.;
    let out = ui.out.clone();
    ui.scroll(ui.all(), move |a, dy| match a.store.str("bar", "scroll", "none") {
        "spaces" => crate::spaces::wheel(a, &out, dy),
        "volume" => crate::audio::step(a, -dy / 48. * 0.02),
        "brightness" => {
            let v = a.s.bright.level - dy / 48. * 0.02;
            crate::bright::set(a, v, true);
        }
        _ => {}
    });
    let style = a.store.str("bar", "style", "full").to_string();
    let gap = a.store.num("bar", "gap", 6.) as f32;
    if self::side().is_some() {
        return upright(a, ui, bg, &style, gap);
    }
    let side = if style == "full" { 8. } else { 8. + a.store.num("bar", "margin", 6.) as f32 };

    // How wide everything is, and from that where it goes
    let mut zones = vec![];
    for z in ZONES {
        let mut l = vec![];
        for id in zone(a, z) {
            let n = ui.hits.len();
            ui.c.mute = true;
            let w = ui.w - one(a, ui, ui.w, &id);
            ui.c.mute = false;
            ui.hits.truncate(n);
            // Items without anything to show take no gap either.
            if w > 0. {
                l.push((id, w));
            }
        }
        let total = l.iter().map(|i| i.1 + gap).sum::<f32>() - if l.is_empty() { 0. } else { gap };
        zones.push((l, total));
    }
    let [left, center, right] = [zones[0].1, zones[1].1, zones[2].1];
    // The middle makes way for the sides.
    let mid = ((ui.w - center) / 2.).min(ui.w - side - right - 20. - center).max(side + left + 20.);
    let starts = [side, mid, ui.w - side - right];

    let corner = a.store.num("bar", "corner", 12.) as f32;
    let mut plates = vec![];
    match style.as_str() {
        "floating" => plates.push(r(side - 8., 0., ui.w - 2. * (side - 8.), ui.h)),
        "islands" => plates.extend(zones.iter().zip(starts).filter(|z| z.0.1 > 0.).map(|(z, x)| r(x - 6., 0., z.1 + 12., ui.h))),
        "pills" => for ((l, _), mut x) in zones.iter().zip(starts) {
            for (_, w) in l {
                plates.push(r(x - 2., 0., w + 4., ui.h));
                x += w + gap;
            }
        },
        _ => {
            ui.blur(ui.all(), 0.);
            ui.c.rect(ui.all(), 0., bg);
            if a.store.bool("bar", "line", false) {
                ui.line(0., if at_bottom() { 0. } else { ui.h - 1. }, ui.w);
            }
        }
    }
    for p in &plates {
        if bg.3 > 0. {
            ui.blur(*p, corner);
            ui.c.rect(*p, corner, bg);
            ui.c.border(*p, corner, th.line, th.edge);
        }
    }
    if style != "full" {
        ui.input_only(plates);
    }
    for ((l, _), mut x) in zones.into_iter().zip(starts) {
        for (id, w) in l {
            one(a, ui, x + w, &id);
            x += w + gap;
        }
    }
}
/// The bar at the left or right: the left items at the top, the right ones at the bottom.
fn upright(a: &mut App, ui: &mut Ui, bg: Col, style: &str, gap: f32) {
    let corner = a.store.num("bar", "corner", 12.) as f32;
    if style == "full" {
        ui.blur(ui.all(), 0.);
        ui.c.rect(ui.all(), 0., bg);
    } else {
        // shortcut: one plate for floating, islands and pills alike; split it up if asked for
        let p = r(0., 2., ui.w, ui.h - 4.);
        ui.blur(p, corner);
        ui.c.rect(p, corner, bg);
        ui.c.border(p, corner, ui.th.line, ui.th.edge);
        ui.input_only(vec![p]);
    }
    let screen = a.out(&ui.out).h as f32;
    let mut zones = vec![];
    for z in ZONES {
        let mut l = vec![];
        for id in zone(a, z) {
            let n = ui.hits.len();
            ui.c.mute = true;
            let h = cell(a, ui, &id, 0.);
            ui.c.mute = false;
            ui.hits.truncate(n);
            if h > 0. {
                l.push((id, h));
            }
        }
        let total = l.iter().map(|i| i.1 + gap).sum::<f32>() - if l.is_empty() { 0. } else { gap };
        zones.push((l, total));
    }
    let [first, middle, last] = [zones[0].1, zones[1].1, zones[2].1];
    let mid = ((ui.h - middle) / 2.).min(ui.h - 8. - last - 12. - middle).max(8. + first + 12.);
    for ((l, _), mut y) in zones.into_iter().zip([8., mid, ui.h - 8. - last]) {
        for (id, h) in l {
            // The window starts below any margin; popups count from the screen edge.
            if ui.mouse.is_some_and(|m| m.1 >= y && m.1 < y + h) {
                UNDER.set((y + AT.get().1, h, screen));
            }
            cell(a, ui, &id, y);
            y += h + gap;
        }
    }
}
/// One item of the bar at the side, with its top at `y`; returns its height.
fn cell(a: &mut App, ui: &mut Ui, id: &str, y: f32) -> f32 {
    match id {
        // Titles of menus do not fit.
        "menus" | "sys:title" => 0.,
        "spaces" => crate::spaces::column(a, ui, y),
        "tray" => crate::tray::bar_item(a, ui, y),
        "clock" => upright_clock(a, ui, y),
        _ => turned(a, ui, id, y),
    }
}
fn upright_clock(a: &mut App, ui: &mut Ui, y: f32) -> f32 {
    let t = if a.store.bool("clock", "hours24", true) { time("%H\n%M", None) } else { time("%-I\n%M", None) };
    let b = r(0., y, ui.w, 40.);
    button_in(ui, b.mid(ui.w - 8., 40.), a.popup() == "notifications", |a, _| crate::ipc::shell(a, &["notifications", "toggle"]));
    for (i, part) in t.lines().enumerate() {
        ui.text(r(0., y + 4. + i as f32 * 16., ui.w, 16.), part, font(13.).semi(), Al::Center);
    }
    b.h
}
/// An item made for a lying bar: drawn on a strip of its own, then set in the middle. One wider
/// than the bar keeps its left part, where the icon is.
fn turned(a: &mut App, ui: &mut Ui, id: &str, y: f32) -> f32 {
    const RIGHT: f32 = 600.;
    let (s, h) = (ui.c.s, height());
    let mut strip = tiny_skia::Pixmap::new((RIGHT * s).ceil() as u32, (h * s).ceil() as u32).unwrap();
    let mut sub = Ui { c: Canvas::new(strip.as_mut(), s), g: &mut *ui.g, th: ui.th, win: ui.win, out: ui.out.clone(), w: RIGHT, h, mouse: None, down: None, focused: ui.focused, now: ui.now, hits: vec![], blur: vec![], input: None, want: None, again: false, clip: None, from: 0., zoom: ui.zoom };
    sub.c.mute = true;
    let w = RIGHT - one(a, &mut sub, RIGHT, id);
    if w <= 0. {
        return 0.;
    }
    if ui.c.mute {
        return h;
    }
    // Where the strip's item starts, and where that lands in the bar
    let from = RIGHT - w;
    let shown = w.min(ui.w);
    let to = ((ui.w - shown) / 2.).round();
    let dx = to - from;
    sub.hits.clear();
    sub.c.mute = false;
    let into = |p: (f32, f32)| (p.0 - dx, p.1 - y);
    sub.mouse = ui.mouse.map(into);
    sub.down = ui.down.map(into);
    // Animations are kept by place; every cell needs its own.
    sub.win = ui.win.wrapping_add((y as u32 + 1) << 16);
    one(a, &mut sub, RIGHT, id);
    let (hits, again) = (std::mem::take(&mut sub.hits), sub.again);
    drop(sub);
    ui.again |= again;
    let clip = r(to, y, shown, h);
    for mut hit in hits {
        hit.r.x += dx;
        hit.r.y += y;
        hit.r = hit.r.and(clip);
        ui.hits.push(hit);
    }
    // Source over, both premultiplied
    let (sw, dw, dh) = (strip.width() as usize, ui.c.px.width() as usize, ui.c.px.height() as usize);
    let (sx, ox, oy) = ((from * s).round() as usize, (to * s).round() as usize, (y * s).round() as usize);
    let n = ((shown * s) as usize).min(sw.saturating_sub(sx)).min(dw.saturating_sub(ox));
    let out = ui.c.px.data_mut();
    for row in 0..(strip.height() as usize).min(dh.saturating_sub(oy)) {
        let src = &strip.data()[(row * sw + sx) * 4..][..n * 4];
        let dst = &mut out[((oy + row) * dw + ox) * 4..][..n * 4];
        for (d, p) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
            let keep = 255 - p[3] as u32;
            for i in 0..4 {
                d[i] = (p[i] as u32 + d[i] as u32 * keep / 255).min(255) as u8;
            }
        }
    }
    h
}
/// Draws one item that ends at `right`; returns where it starts.
fn one(a: &mut App, ui: &mut Ui, right: f32, id: &str) -> f32 {
    match id {
        "logo" => logo_item(a, ui, right),
        "menus" => app_menus(a, ui, right),
        "spaces" => crate::spaces::bar_item(a, ui, right),
        "tray" => crate::tray::bar_item(a, ui, right),
        "ai" => crate::ai::bar_item(a, ui, right),
        "battery" => crate::battery::bar_item(a, ui, right),
        "stats" => crate::stats::bar_item(a, ui, right),
        "wifi" => crate::control::wifi_item(a, ui, right),
        "bluetooth" => crate::control::bluetooth_item(a, ui, right),
        "control" => crate::control::bar_item(a, ui, right),
        "clock" => clock(a, ui, right),
        _ => match (id.strip_prefix("plugin:"), id.strip_prefix("sys:")) {
            (Some(p), _) => crate::plugins::bar_item(a, ui, right, p),
            (_, Some(p)) => crate::extras::bar_item(a, ui, right, p),
            _ => right,
        },
    }
}
fn logo_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let (out, x) = (ui.out.clone(), right - 30.);
    a.s.bar.logo.insert(out.clone(), x);
    let on = menu::is_open(a, "logo");
    let o = out.clone();
    button(ui, x, 30., on, move |a, n| match (n, menu::is_open(a, "logo")) {
        (3, _) => crate::ipc::shell(a, &["spotlight", "toggle"]),
        (_, true) => a.close_popup(),
        _ => menus::open_logo(a, &o),
    });
    slide(ui, x, 30., move |a| if !menu::is_open(a, "logo") { menus::open_logo(a, &out) });
    let px = (20. * ui.c.s) as u32;
    let b = r(x + 5., ((height() - 20.) / 2.).round(), 20., 20.);
    let glyph = match a.store.str("bar", "logo", "logo") { "search" => "search", "apps" => "apps", "menu" => "menu", "power" => "power_settings_new", _ => "" };
    if !glyph.is_empty() {
        ui.glyph(b, glyph, 19., ui.th.ink);
    } else if let Some(p) = logo(px, ui.th.ink.brightness() < 0.5) {
        ui.c.image(&p, b, 0., 1.);
    }
    x
}
fn app_menus(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let out = ui.out.clone();
    let mut titles = menus::titles(a, &out);
    titles.truncate(match a.store.str("bar", "menus", "all") { "none" => 0, "name" => 1, _ => 99 });
    let f = |i: usize| if i == 0 { font(13.).bold() } else { font(13.).medium() };
    let widths: Vec<f32> = titles.iter().enumerate().map(|(i, t)| ui.width(t, f(i)).min(180.)).collect();
    let left = right - widths.iter().map(|w| w + 18.).sum::<f32>();
    let (mut x, mut at) = (left, vec![]);
    for (i, (t, tw)) in titles.iter().zip(widths).enumerate() {
        let owner = format!("app:{i}:{out}");
        let on = menu::is_open(a, &owner);
        let (o, own) = (out.clone(), owner.clone());
        button(ui, x, tw + 18., on, move |a, _| if menu::is_open(a, &own) { a.close_popup() } else { menus::open_app(a, &o, i) });
        let o = out.clone();
        slide(ui, x, tw + 18., move |a| if !menu::is_open(a, &owner) { menus::open_app(a, &o, i) });
        ui.text(r(x + 9., 0., tw + 1., height()), t, f(i), Al::Left);
        at.push(x);
        x += tw + 18.;
    }
    a.s.bar.titles.insert(out, at);
    left
}

/// The plugins the bar starts with: id, name, glyph, what it does. `plugins::all` has every one.
pub const ITEMS: [(&str, &str, &str, &str); 11] = [
    ("logo", "Logo Menu", "apps", "Settings, updates and power"),
    ("menus", "App Menus", "menu", "Name and menus of the active app"),
    ("stats", "System Monitor", "monitoring", "Processor, memory and more; click for details"),
    ("spaces", "Workspaces", "select_window", "Click or scroll to change workspace"),
    ("tray", "App Icons", "widgets", "Apps that run in the background"),
    ("ai", "AI Usage", "smart_toy", "Limits of Claude, Copilot, Codex and others"),
    ("battery", "Battery", "battery_full", "Charge and power mode"),
    ("wifi", "Wi-Fi", "wifi", "Networks; click to choose one"),
    ("bluetooth", "Bluetooth", "bluetooth", "Devices; click to connect"),
    ("control", "Control Center", "toggle_on", "Wi-Fi, sound, brightness and other switches"),
    ("clock", "Clock", "schedule", "Date and time; click for notifications"),
];
/// Left, middle and right: lists of ids in the settings, `bar.items` being the right one.
/// Plugins are "plugin:NAME", built-in ones "sys:NAME".
pub const ZONES: [&str; 3] = ["left", "center", "items"];
pub fn zone(a: &App, zone: &str) -> Vec<String> {
    match a.store.get("bar", zone).as_array() {
        Some(l) => l.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        None => ITEMS.iter().enumerate().filter(|(i, _)| match zone { "left" => *i < 2, "center" => false, _ => *i >= 2 }).map(|(_, i)| i.0.to_string()).collect(),
    }
}
/// All ids in the bar
pub fn items(a: &App) -> Vec<String> {
    ZONES.iter().flat_map(|z| zone(a, z)).collect()
}
/// Moves an item to a zone, or out of the bar. One that is there already keeps its place.
pub fn put(a: &mut App, id: &str, to: Option<&str>) {
    for z in ZONES {
        let mut l = zone(a, z);
        let there = l.iter().any(|i| i == id);
        if there == (to == Some(z)) {
            continue;
        }
        l.retain(|i| i != id);
        if to == Some(z) {
            // Towards the middle of the screen; the logo belongs in the corner
            let at = if z == "items" || id == "logo" { 0 } else { l.len() };
            l.insert(at, id.into());
        }
        a.set("bar", z, serde_json::json!(l));
    }
}
fn clock(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let f = font(13.).medium();
    let text = a.s.bar.clock.clone();
    // Digits differ in width; the bar should not twitch every second.
    let widest = if seconds(a) { text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect() } else { text.clone() };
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
