//! The overlay for volume, brightness and switches, and short messages of the shell itself
use crate::{app::{App, Spec}, audio, gfx::*, ipc::Answer, ui::*};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, shell::wlr_layer::Anchor};
use std::time::{Duration, Instant};

pub struct Osd {
    pub title: String,
    pub status: String,
    pub icon: &'static str,
    /// Right of the bar; may be empty
    pub end_icon: &'static str,
    /// 0..1; None: a round icon instead of a bar
    pub level: Option<f32>,
    pub off: bool,
    /// Which switch in the settings it obeys: "volume", "mic", "brightness" or "switches"
    pub kind: &'static str,
    /// Also while the control center is open, which shows the levels itself
    pub force: bool,
}
#[derive(Default)]
pub struct State {
    started: Option<Instant>,
    now: Option<Osd>,
    level: Option<Tween>,
    enter: Option<Tween>,
    timer: Option<RegistrationToken>,
}
pub const STYLES: [(&str, &str); 6] = [("theme", "As in the style"), ("card", "Card"), ("pill", "Capsule"), ("fill", "Filled"), ("upright", "Upright"), ("large", "Large")];
pub const PLACES: [(&str, &str); 9] = [("top", "Top"), ("center", "Middle"), ("bottom", "Bottom"), ("left", "Left"), ("right", "Right"), ("top-left", "Top left"), ("top-right", "Top right"), ("bottom-left", "Bottom left"), ("bottom-right", "Bottom right")];
fn style(a: &App) -> &'static str {
    let own = a.store.str("osd", "style", "theme");
    STYLES[1..].iter().find(|s| s.0 == own).map_or(match a.theme.style {
        "android17" | "material" => "upright",
        "gnome" | "ubuntu" | "elementary" | "fluent" | "plasma" | "omarchy" | "chromeos" => "pill",
        "windows10" => "upright",
        _ => "card",
    }, |s| s.0)
}
fn place(a: &App) -> &'static str {
    let own = a.store.str("osd", "position", "top");
    PLACES.iter().find(|p| p.0 == own).map_or("top", |p| p.0)
}
/// Distance to the edge when none is set
pub fn usual_gap(a: &App) -> f32 {
    match place(a) { "top" => 0., "bottom" => 40., _ => 10. }
}
fn anchor(place: &str) -> Anchor {
    [("top", Anchor::TOP), ("bottom", Anchor::BOTTOM), ("left", Anchor::LEFT), ("right", Anchor::RIGHT)].into_iter().filter(|e| place.contains(e.0)).fold(Anchor::empty(), |s, e| s | e.1)
}
/// The settings changed: shows how it looks now.
pub fn sample(a: &mut App) {
    let mut t = a.s.osd.timer.take();
    a.cancel(&mut t);
    if let Some(w) = a.find("osd") {
        a.close(w);
    }
    if a.store.bool("osd", "show", true) {
        show(a, Osd { title: "Sound".into(), status: "60%".into(), icon: "volume_up", end_icon: "speaker", level: Some(0.6), off: false, kind: "volume", force: true });
    }
}
pub fn start(a: &mut App) {
    a.s.osd.started = Some(Instant::now());
}
pub fn show(a: &mut App, o: Osd) {
    // The first values after the start are not a change.
    let ready = a.s.osd.started.is_some_and(|t| t.elapsed() > Duration::from_secs(3));
    if !o.force && (!ready || a.popup() == "controlCenter" || !a.store.bool("osd", "show", true) || !a.store.bool("osd", o.kind, true)) {
        return;
    }
    let open = a.find("osd").is_some();
    let s = &mut a.s.osd;
    let to = o.level.unwrap_or(0.).clamp(0., 1.);
    match &mut s.level {
        Some(t) if open && o.level.is_some() => t.go(to, 110, Ease::Out),
        t => *t = Some(Tween::still(to)),
    }
    s.now = Some(o);
    let mut t = s.timer.take();
    a.cancel(&mut t);
    if open {
        a.redraw("osd");
    } else {
        a.s.osd.enter = Some(Tween::new(0., 1., 200, Ease::Out));
        let away = a.store.num("osd", "away", usual_gap(a) as f64) as i32;
        a.open(Spec { size: (300, 82), anchor: anchor(place(a)), margin: (away, away, away, away), zone: 0, fade: 260, ..Spec::layer("osd", "", view) });
    }
    let ms = (a.store.num("osd", "seconds", 1.4) * 1000.) as u64;
    a.s.osd.timer = Some(a.after(ms, |a| {
        a.s.osd.timer = None;
        if let Some(w) = a.find("osd") {
            a.close(w);
        }
    }));
}
pub fn switch(a: &mut App, title: &str, on: bool, icon: &'static str, off_icon: &'static str) {
    show(a, Osd { title: title.into(), status: if on { "On" } else { "Off" }.into(), icon: if on { icon } else { off_icon }, end_icon: "", level: None, off: !on, kind: "switches", force: false });
}
/// A short message
pub fn toast(a: &mut App, title: &str, details: &str, failed: bool) {
    show(a, Osd { title: title.into(), status: details.into(), icon: if failed { "error" } else { "check" }, end_icon: "", level: None, off: false, kind: "switches", force: true });
}
fn level(a: &mut App, kind: &'static str, title: &str, v: f32, full: f32, off: bool, icon: &'static str, end_icon: &'static str) {
    let status = if off { "Muted".into() } else { format!("{:.0}%", v * 100.) };
    show(a, Osd { title: title.into(), status, icon, end_icon, level: Some(v / full), off, kind, force: false });
}
pub fn volume(a: &mut App) {
    let s = &a.s.audio;
    let end = s.outputs.iter().find(|d| d.current).map_or("speaker", audio::device_icon);
    level(a, "volume", "Sound", s.volume, audio::full(a), s.muted, audio::icon(a), end);
}
pub fn mic(a: &mut App) {
    let (v, off) = (a.s.audio.mic, a.s.audio.mic_muted);
    level(a, "mic", "Microphone", v, 1., off, if off { "mic_off" } else { "mic" }, "");
}
pub fn brightness(a: &mut App) {
    level(a, "brightness", "Display", a.s.bright.level, 1., false, "brightness_low", "brightness_high");
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    let ["show", on] = args else { return None };
    switch(a, "Touchpad", *on == "true", "touchpad_mouse", "touchpad_mouse_off");
    Some(String::new())
}

/// Only shows; clicks go through.
fn view(a: &mut App, ui: &mut Ui) {
    ui.input_only(vec![]);
    let s = &a.s.osd;
    let (Some(o), Some(enter), Some(lv)) = (&s.now, s.enter, s.level) else { return };
    let (k, v) = (ui.tween(&enter), ui.tween(&lv));
    let mut look = style(a);
    // Messages need the room, and only levels have a bar to fill.
    if o.force && o.level.is_none() { look = "card" }
    if o.level.is_none() && matches!(look, "fill" | "upright") { look = "pill" }
    let number = a.store.bool("osd", "number", true) || o.level.is_none() || o.off;
    let (w, h) = match look { "pill" => (240., 42.), "fill" => (220., 34.), "upright" => (48., 200.), "large" => (180., 180.), _ => (270., 62.) };
    let size = a.store.num("osd", "size", 100.).clamp(60., 160.) as f32 / 100.;
    let place = place(a);
    ui.resize(w * size + 30., h * size + 20.);
    // It comes in from the edge it is at.
    let slide = 10. * (1. - k);
    let (dx, dy) = if place.contains("top") { (0., -slide) } else if place.contains("bottom") { (0., slide) } else { match place { "left" => (-slide, 0.), "right" => (slide, 0.), _ => (0., 0.) } };
    let at = r(15. + dx, 10. + dy, w * size, h * size);
    let th = ui.th;
    let glass = a.store.num("osd", "opacity", 100.) as f32 / 100.;
    let usual = if th.kit == Kit::Omarchy { 0. } else { usual_corner(look) };
    let round = a.store.num("osd", "corner", usual as f64) as f32;
    if glass < 1. {
        ui.blur(at, (round * size).min(at.h.min(at.w) / 2.));
    }
    // Drawn at its own size on a picture, so that everything grows alike
    let scale = ui.c.s * size;
    let Some(mut p) = tiny_skia::Pixmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32) else { return };
    let fill = crate::skins::tone(&th, a.store.str("osd", "color", "text")).unwrap_or(th.ink).a(if o.off { 0.35 } else { 1. });
    let mut sub = ui.part(p.as_mut(), scale, w, h);
    draw(&mut sub, o, look, r(0., 0., w, h), v, fill, glass, round, number);
    drop(sub);
    ui.c.image(&p, r(at.x, at.y, p.width() as f32 / ui.c.s, p.height() as f32 / ui.c.s), 0., 1.);
    if k < 1. {
        ui.c.fade((k * 1.5).min(1.));
    }
}
fn usual_corner(look: &str) -> f32 {
    if look == "card" { 21. } else { 24. }
}
#[allow(clippy::too_many_arguments)]
fn draw(ui: &mut Ui, o: &Osd, look: &str, c: R, v: f32, fill: Col, glass: f32, round: f32, number: bool) {
    let th = ui.th;
    let round = round.min(c.w.min(c.h) / 2.);
    ui.c.rect(c, round, th.raised.a(glass));
    let track = th.ink.a(0.18);
    // A part of the bar, never narrower than it is round
    let bar = |ui: &mut Ui, t: R| {
        ui.c.rect(t, t.h.min(t.w) / 2., track);
        if v > 0. {
            let b = if t.h > t.w { let h = (t.h * v).max(t.w); r(t.x, t.bottom() - h, t.w, h) } else { r(t.x, t.y, (t.w * v).max(t.h), t.h) };
            ui.c.rect(b, t.h.min(t.w) / 2., fill);
        }
    };
    let level = o.level.is_some();
    match look {
        "fill" => {
            // The whole shape is the bar.
            ui.c.rect(c, round, th.ink.a(0.1));
            ui.set_clip(Some((r(c.x, c.y, c.w * v, c.h), 0.)));
            ui.c.rect(c, round, fill);
            ui.set_clip(None);
            // Text and icon turn where the bar reaches them.
            let over = if fill.brightness() > 0.55 { Col::hex(0x1d1d1f) } else { Col::WHITE };
            for (part, ink) in [(r(c.x + c.w * v, c.y, c.w * (1. - v), c.h), th.ink), (r(c.x, c.y, c.w * v, c.h), over)] {
                if part.w <= 0. { continue }
                ui.set_clip(Some((part, 0.)));
                ui.glyph(r(c.x + 11., c.y, 18., c.h), o.icon, 18., ink);
                if number {
                    ui.text(r(c.right() - 74., c.y, 62., c.h), &o.status, font(12.).semi().color(ink), Al::Right);
                }
                ui.set_clip(None);
            }
        }
        "upright" => {
            if number {
                ui.text(r(c.x, c.y + 10., c.w, 16.), &o.status, font(if o.off { 9.5 } else { 11. }).semi(), Al::Center);
            }
            let top = if number { 32. } else { 16. };
            bar(ui, r(c.cx() - 4., c.y + top, 8., c.h - top - 44.));
            ui.glyph(r(c.x, c.bottom() - 36., c.w, 22.), o.icon, 20., th.ink);
        }
        "large" => {
            ui.glyph_filled(r(c.x, c.y + 24., c.w, 76.), o.icon, 68., th.ink.a(if o.off { 0.5 } else { 0.9 }));
            ui.text(r(c.x + 10., c.y + if level { 106. } else { 114. }, c.w - 20., 18.), &o.title, font(13.).bold(), Al::Center);
            if level {
                // Sixteen steps, as Macs had them
                let w = (c.w - 40.) / 16.;
                for i in 0..16 {
                    let part = (v * 16. - i as f32).clamp(0., 1.);
                    ui.c.rect(r(c.x + 20. + w * i as f32, c.y + 134., w - 1.5, 8.), 1.5, track.mix(fill, part));
                }
            }
            if number {
                ui.text(r(c.x + 10., c.y + if level { 149. } else { 134. }, c.w - 20., 16.), &o.status, font(12.).color(th.dim()), Al::Center);
            }
        }
        "pill" => {
            ui.glyph(r(c.x + 14., c.y, 20., c.h), o.icon, 19., if level || o.off { th.ink } else { th.primary });
            if level {
                let end = if number { 58. } else { 18. };
                bar(ui, r(c.x + 44., c.cy() - 3., c.w - 44. - end, 6.));
                if number {
                    ui.text(r(c.right() - 56., c.y, 42., c.h), &o.status, font(if o.off { 11. } else { 12. }).semi(), Al::Right);
                }
            } else {
                let f = font(13.).semi();
                let w = ui.width(&o.title, f).min(c.w - 60.);
                ui.text(r(c.x + 42., c.y, w + 1., c.h), &o.title, f, Al::Left);
                ui.text(r(c.x + 50. + w, c.y, c.w - w - 64., c.h), &o.status, font(12.).color(th.dim()), Al::Right);
            }
        }
        _ if level => {
            ui.text(r(c.x + 17., c.y + 9., 150., 18.), &o.title, font(13.).bold(), Al::Left);
            if number {
                ui.text(r(c.x + 153., c.y + 9., 100., 18.), &o.status, font(12.).color(th.dim()), Al::Right);
            }
            ui.glyph(r(c.x + 15., c.y + 34., 18., 18.), o.icon, 17., th.ink);
            bar(ui, r(c.x + 40., c.y + 40., c.w - 40. - if o.end_icon.is_empty() { 18. } else { 40. }, 6.));
            if !o.end_icon.is_empty() {
                ui.glyph(r(c.right() - 33., c.y + 34., 18., 18.), o.end_icon, 17., th.ink);
            }
        }
        _ => {
            let d = r(c.x + 14., c.y + 13., 36., 36.);
            ui.c.rect(d, 18., if o.off { th.ink.a(0.15) } else { th.primary });
            ui.glyph(d, o.icon, 20., if o.off { th.ink } else { th.on });
            let (x, w, y) = (c.x + 62., c.w - 76., if o.status.is_empty() { c.y + 22. } else { c.y + 14. });
            ui.text(r(x, y, w, 18.), &o.title, font(13.).bold(), Al::Left);
            ui.text(r(x, y + 17., w, 17.), &o.status, font(12.).color(th.dim()), Al::Left);
        }
    }
    ui.c.border(c, round, th.line, th.edge);
}
/// One of the styles in small, for the settings
pub fn miniature(ui: &mut Ui, b: R, style: &'static str) {
    let o = Osd { title: "Sound".into(), status: "60%".into(), icon: "volume_up", end_icon: "", level: Some(0.6), off: false, kind: "volume", force: false };
    let (w, h, k) = match style { "pill" => (240., 42., 0.4), "fill" => (220., 34., 0.42), "upright" => (48., 200., 0.34), "large" => (180., 180., 0.38), _ => (270., 62., 0.36) };
    let scale = ui.c.s * k;
    let Some(mut p) = tiny_skia::Pixmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32) else { return };
    let ink = ui.th.ink;
    let mut sub = ui.part(p.as_mut(), scale, w, h);
    draw(&mut sub, &o, style, r(0., 0., w, h), 0.6, ink, 1., usual_corner(style), true);
    drop(sub);
    let q = b.mid(w * k, h * k);
    ui.c.image(&p, r(q.x, q.y, p.width() as f32 / ui.c.s, p.height() as f32 / ui.c.s), 0., 1.);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corners() {
        assert_eq!([anchor("center"), anchor("left"), anchor("bottom-right")], [Anchor::empty(), Anchor::LEFT, Anchor::BOTTOM | Anchor::RIGHT]);
    }
}
