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
pub fn start(a: &mut App) {
    a.s.osd.started = Some(Instant::now());
}
pub fn show(a: &mut App, o: Osd) {
    // The first values after the start are not a change.
    let ready = a.s.osd.started.is_some_and(|t| t.elapsed() > Duration::from_secs(3));
    if !o.force && (!ready || a.popup() == "controlCenter" || !a.store.bool("osd", "show", true)) {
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
        let (anchor, margin) = match a.store.str("osd", "position", "top") {
            "bottom" => (Anchor::BOTTOM, (0, 0, a.store.num("osd", "away", 40.) as i32, 0)),
            "center" => (Anchor::empty(), (0, 0, 0, 0)),
            _ => (Anchor::TOP, (a.store.num("osd", "away", 0.) as i32, 0, 0, 0)),
        };
        a.open(Spec { size: (300, 96), anchor, margin, zone: 0, fade: 260, ..Spec::layer("osd", "", view) });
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
    show(a, Osd { title: title.into(), status: if on { "On" } else { "Off" }.into(), icon: if on { icon } else { off_icon }, end_icon: "", level: None, off: !on, force: false });
}
/// A short message
pub fn toast(a: &mut App, title: &str, details: &str, failed: bool) {
    show(a, Osd { title: title.into(), status: details.into(), icon: if failed { "error" } else { "check" }, end_icon: "", level: None, off: false, force: true });
}
fn level(a: &mut App, title: &str, v: f32, off: bool, icon: &'static str, end_icon: &'static str) {
    let status = if off { "Muted".into() } else { format!("{:.0}%", v * 100.) };
    show(a, Osd { title: title.into(), status, icon, end_icon, level: Some(v), off, force: false });
}
pub fn volume(a: &mut App) {
    let s = &a.s.audio;
    let end = s.outputs.iter().find(|d| d.current).map_or("speaker", audio::device_icon);
    level(a, "Sound", s.volume, s.muted, audio::icon(a), end);
}
pub fn mic(a: &mut App) {
    let (v, off) = (a.s.audio.mic, a.s.audio.mic_muted);
    level(a, "Microphone", v, off, if off { "mic_off" } else { "mic" }, "");
}
pub fn brightness(a: &mut App) {
    level(a, "Display", a.s.bright.level, false, "brightness_low", "brightness_high");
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
    let th = ui.th;
    let k = ui.tween(&enter);
    let c = r(15., 10. * k, 270., 62.);
    ui.c.rect(c, 21., th.raised);
    ui.c.border(c, 21., th.line, th.edge);
    if o.level.is_some() {
        ui.text(r(c.x + 17., c.y + 9., 150., 18.), &o.title, font(13.).bold(), Al::Left);
        ui.text(r(c.x + 153., c.y + 9., 100., 18.), &o.status, font(12.).color(th.dim()), Al::Right);
        ui.glyph(r(c.x + 15., c.y + 34., 18., 18.), o.icon, 17., th.ink);
        let t = r(c.x + 40., c.y + 40., c.w - 40. - if o.end_icon.is_empty() { 18. } else { 40. }, 6.);
        ui.c.rect(t, 3., th.ink.a(0.18));
        let v = ui.tween(&lv);
        if v > 0. {
            ui.c.rect(r(t.x, t.y, (t.w * v).max(6.), t.h), 3., th.ink.a(if o.off { 0.35 } else { 1. }));
        }
        if !o.end_icon.is_empty() {
            ui.glyph(r(c.right() - 33., c.y + 34., 18., 18.), o.end_icon, 17., th.ink);
        }
    } else {
        let d = r(c.x + 14., c.y + 13., 36., 36.);
        ui.c.rect(d, 18., if o.off { th.ink.a(0.15) } else { th.primary });
        ui.glyph(d, o.icon, 20., if o.off { th.ink } else { th.on });
        let (x, w, y) = (c.x + 62., c.w - 76., if o.status.is_empty() { c.y + 22. } else { c.y + 14. });
        ui.text(r(x, y, w, 18.), &o.title, font(13.).bold(), Al::Left);
        ui.text(r(x, y + 17., w, 17.), &o.status, font(12.).color(th.dim()), Al::Left);
    }
    if k < 1. {
        ui.c.fade((k * 1.5).min(1.));
    }
}
