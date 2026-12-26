//! Bongo Cat in the bar: its paws come down while you type. It learns only that a key moved,
//! never which one: the kernel counts how often the keyboard has spoken up.
use crate::{app::App, bar, extras, gfx::*, ui::*};
use smithay_client_toolkit::reexports::calloop::RegistrationToken;
use std::{fs::File, io::{Read, Seek}, time::{Duration, Instant}};
use tiny_skia::PathBuilder;

#[derive(Default)]
pub struct State {
    timer: Option<RegistrationToken>,
    file: Option<File>,
    count: Option<u64>,
    /// Which paws are down, and which one was last
    down: [bool; 2],
    right: bool,
    last: Option<Instant>,
    asleep: bool,
    /// Taps since the shell started
    taps: u64,
}
/// Events of the built-in keyboard so far.
// shortcut: keyboards on USB share their counter with everything else there, so they don't count;
// reading them needs rights that would let every program see what is typed
fn count(text: &str) -> Option<u64> {
    let l = text.lines().find(|l| l.trim_start().starts_with("1:") && l.contains("i8042"))?;
    Some(l.split_whitespace().skip(1).map_while(|n| n.parse::<u64>().ok()).sum())
}
/// Looks while the cat is in the bar, less often when nothing happens
pub fn update(a: &mut App) {
    let mut t = a.s.cat.timer.take();
    a.cancel(&mut t);
    if !extras::is_on(a, "cat") && !crate::desktop::seen(a, "cat") {
        // Behind windows it only waits.
        a.s.cat.down = [false; 2];
        return;
    }
    let sleeps = a.store.bool("cat", "sleep", true);
    let locked = a.find("lock").is_some();
    let c = &mut a.s.cat;
    if c.file.is_none() {
        c.file = File::open("/proc/interrupts").ok();
    }
    let mut text = String::new();
    let now = c.file.as_mut().and_then(|f| f.rewind().and_then(|_| f.read_to_string(&mut text)).ok()).and_then(|_| count(&text));
    let old = std::mem::replace(&mut c.count, now);
    let before = (c.down, c.asleep);
    let hit = matches!((old, now), (Some(a), Some(b)) if b > a) && !locked;
    let quiet = c.last.map_or(Duration::from_secs(3600), |t| t.elapsed());
    if hit {
        c.right = !c.right;
        c.down = [!c.right, c.right];
        c.taps += 1;
        c.last = Some(Instant::now());
        c.asleep = false;
    } else {
        // A paw stays down for a moment, so quick typing shows.
        if quiet > Duration::from_millis(110) {
            c.down = [false; 2];
        }
        c.asleep = sleeps && quiet > Duration::from_secs(60);
    }
    if before != (c.down, c.asleep) {
        redraw(a);
    }
    let wait = if locked || a.s.cat.asleep { 400 } else if quiet < Duration::from_secs(4) { 60 } else { 150 };
    a.s.cat.timer = Some(a.after(wait, |a| {
        a.s.cat.timer = None;
        update(a);
    }));
}
/// On 44 by 30 units of `k` pixels, from the top left
pub fn draw(a: &App, ui: &mut Ui, ox: f32, oy: f32, k: f32) {
    let (down, asleep) = (a.s.cat.down, a.s.cat.asleep);
    let th = ui.th;
    let (fur, line) = match a.store.str("cat", "color", "white") {
        "accent" => (th.primary, th.on),
        "text" => (th.ink, crate::skins::on(th.ink)),
        "orange" => (Col::hex(0xf2a65a), Col::hex(0x3b2414)),
        "black" => (Col::hex(0x2a2a2e), Col::WHITE),
        _ => (Col::WHITE, Col::hex(0x26262a)),
    };
    let flip = a.store.bool("cat", "flip", false);
    let px = |v: f32| ox + if flip { 44. - v } else { v } * k;
    let at = |x: f32, y: f32| (px(x), oy + y * k);
    let mut p = PathBuilder::new();
    let (mx, my) = at(3., 27.);
    p.move_to(mx, my);
    let mut to = |c: Option<[f32; 4]>, x: f32, y: f32| {
        let (x, y) = at(x, y);
        match c {
            Some([a, b, c, d]) => {
                let ((a, b), (c, d)) = (at(a, b), at(c, d));
                p.cubic_to(a, b, c, d, x, y);
            }
            None => p.line_to(x, y),
        }
    };
    to(Some([3., 18., 5., 13.]), 9., 10.);
    to(None, 9.5, 3.);
    to(None, 15.5, 7.);
    to(Some([20., 5.8, 25., 6.2]), 29., 8.);
    to(None, 35., 4.5);
    to(None, 35.5, 12.);
    to(Some([39.5, 16., 41., 21.]), 41., 27.);
    p.close();
    let body = p.finish().unwrap();
    ui.c.path(&body, fur);
    ui.c.stroke(&body, 1.3 * k.max(0.8), line);
    let dot = |ui: &mut Ui, x: f32, y: f32, w: f32, h: f32, c: Col| {
        let (x, y) = at(x, y);
        ui.c.rect(r(x - w * k / 2., y - h * k / 2., w * k, h * k), w.min(h) * k / 2., c);
    };
    for x in [15.5, 28.] {
        if asleep { dot(ui, x, 15.5, 4.2, 1.2, line) } else { dot(ui, x, 15., 2.6, 2.8, line) }
    }
    dot(ui, 21.8, 17.6, 3.6, 1.6, line);
    // The table hides what is below it.
    let (lx, ly) = (ox, oy + 27. * k);
    ui.c.rect(r(lx, ly, 44. * k, 1.4 * k.max(0.8)), 0., th.ink.a(0.8));
    for (i, x) in [12., 31.5].into_iter().enumerate() {
        let y = if down[i] { 25.5 } else if asleep { 25.8 } else { 20.5 };
        dot(ui, x, y, 8.4, 7.4, line);
        dot(ui, x, y, 6., 5., fur);
    }
}
pub fn pat(a: &mut App) {
    let c = &mut a.s.cat;
    (c.down, c.last, c.asleep) = ([true; 2], Some(Instant::now()), false);
    redraw(a);
}
fn redraw(a: &mut App) {
    if extras::is_on(a, "cat") {
        a.redraw("bar");
    }
    crate::desktop::redraw(a, &["cat"]);
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let c = &a.s.cat;
    let taps = c.taps;
    let k = (bar::height() - 4.).min(a.store.num("cat", "size", 28.) as f32) / 30.;
    let f = font(11.).medium();
    let text = if a.store.bool("cat", "count", false) { taps.to_string() } else { String::new() };
    // As wide for 100 as for 199
    let tw = if text.is_empty() { 0. } else { ui.width(&"0".repeat(text.len()), f) + 5. };
    let w = 44. * k + tw + 8.;
    let x = right - w;
    bar::button(ui, x, w, false, |a, _| pat(a));
    draw(a, ui, x + 4., (bar::height() - 30. * k) / 2., k);
    if !text.is_empty() {
        ui.text(r(right - 4. - tw, 0., tw + 1., bar::height()), &text, f.color(ui.th.ink.a(0.8)), Al::Right);
    }
    x
}

#[cfg(test)]
mod tests {
    #[test]
    fn counts_the_keyboard() {
        let t = "     CPU0  CPU1\n   1:   0   41502   IR-IO-APIC   1-edge   i8042\n  12:   7   1   IR-IO-APIC  12-edge   i8042\n";
        assert_eq!((super::count(t), super::count("   1: 5 IO-APIC timer")), (Some(41502), None));
    }
}
