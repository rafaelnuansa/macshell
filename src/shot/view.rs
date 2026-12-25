//! The capture overlay with its toolbar, the floating thumbnail and the small status windows.
//! They look the same in light and dark mode, as they lie on top of a picture.
use super::*;
use crate::ui::*;
use smithay_client_toolkit::seat::{keyboard::Keysym as K, pointer::CursorIcon};

const PANEL: Col = Col(0.15, 0.15, 0.165, 0.97);
const INK: Col = Col::hex(0xf5f5f7);
const DARK: Col = Col::hex(0x1d1d1f);
const RED: Col = Col::hex(0xff453a);
const LINE: Col = Col::WHITE.a(0.16);
const HOVER: Col = Col::WHITE.a(0.13);
const ACTIVE: Col = Col::WHITE.a(0.22);

pub fn close(a: &mut App, name: &str) {
    if let Some(w) = a.find(name) {
        a.close(w);
    }
}

// ---- the overlay
/// What the pointer holds: edges as bits, all of them to move it
#[derive(Clone, Copy)]
pub struct Drag {
    grip: u8,
    from: (f32, f32),
    sel: R,
}
const L: u8 = 1;
const RI: u8 = 2;
const T: u8 = 4;
const B: u8 = 8;
const MOVE: u8 = 15;

pub fn selected(s: &State) -> bool {
    s.sel.w >= 4. && s.sel.h >= 4.
}
pub fn open(a: &mut App) {
    let out = a.s.shot.out.clone();
    a.open(Spec { size: (0, 0), anchor: Anchor::all(), ..Spec::layer("Screenshot", &out, overlay).keys(key) });
}
fn set_mode(a: &mut App, m: Mode) {
    a.s.shot.mode = m;
    a.s.shot.menu = false;
    a.redraw("Screenshot");
    // This one is a click on the window itself, so go straight to it.
    if m == Mode::Window {
        capture(a);
        a.s.shot.mode = Mode::Area;
    }
}
fn key(a: &mut App, win: u32, k: &Key) {
    let step = if k.shift { 10. } else { 1. };
    let (w, h) = a.win(win).map_or((0., 0.), |w| (w.w as f32, w.h as f32));
    let s = &mut a.s.shot;
    let mut nudge = |dx: f32, dy: f32| {
        s.sel.x = (s.sel.x + dx).min(w - s.sel.w).max(0.);
        s.sel.y = (s.sel.y + dy).min(h - s.sel.h).max(0.);
    };
    match k.sym {
        K::Escape if s.menu => s.menu = false,
        K::Escape => super::close(a),
        K::Return | K::KP_Enter | K::space if !k.repeat => capture(a),
        K::Left => nudge(-step, 0.),
        K::Right => nudge(step, 0.),
        K::Up => nudge(0., -step),
        K::Down => nudge(0., step),
        _ if s.quick => {}
        K::_1 => set_mode(a, Mode::Screen),
        K::_2 => set_mode(a, Mode::Window),
        K::_3 => set_mode(a, Mode::Area),
        K::_4 => set_mode(a, Mode::RecScreen),
        K::_5 => set_mode(a, Mode::RecArea),
        _ => {}
    }
}
/// The part of the selection at this point; 0 outside of it
fn grip(s: &State, x: f32, y: f32) -> u8 {
    const NEAR: f32 = 9.;
    if !s.mode.area() || !selected(s) || s.quick || !s.sel.inset(-NEAR).has((x, y)) {
        return 0;
    }
    let near = |v: f32, edge: f32| (v - edge).abs() <= NEAR;
    let v = if near(y, s.sel.y) { T } else if near(y, s.sel.bottom()) { B } else { 0 };
    let h = if near(x, s.sel.x) { L } else if near(x, s.sel.right()) { RI } else { 0 };
    if v | h == 0 { MOVE } else { v | h }
}
fn cursor(s: &State, grip: u8) -> CursorIcon {
    match grip {
        _ if !s.mode.area() => CursorIcon::Pointer,
        MOVE if s.drag.is_some() => CursorIcon::Grabbing,
        MOVE => CursorIcon::Grab,
        5 | 10 => CursorIcon::NwseResize,
        6 | 9 => CursorIcon::NeswResize,
        T | B => CursorIcon::NsResize,
        L | RI => CursorIcon::EwResize,
        _ => CursorIcon::Crosshair,
    }
}
fn mouse(a: &mut App, e: Ev) {
    let (w, h) = a.win(e.win).map_or((0., 0.), |w| (w.w as f32, w.h as f32));
    let s = &mut a.s.shot;
    match e.what {
        What::Press(1) if s.menu => s.menu = false,
        What::Press(1) if !s.mode.area() => capture(a),
        What::Press(1) => {
            let mut g = grip(s, e.x, e.y);
            let twice = s.pressed.replace(Instant::now()).is_some_and(|t| t.elapsed() < Duration::from_millis(400));
            if twice && g == MOVE {
                return capture(a);
            }
            if g == 0 {
                g = RI | B;
                s.sel = r(e.x, e.y, 0., 0.);
            }
            s.drag = Some(Drag { grip: g, from: (e.x, e.y), sel: s.sel });
            let c = cursor(s, if s.sel.w == 0. { 0 } else { g });
            a.cursor(c);
        }
        What::Press(3) => super::close(a),
        What::Drag => {
            let Some(d) = s.drag else { return };
            let (dx, dy, o) = (e.x - d.from.0, e.y - d.from.1, d.sel);
            if d.grip == MOVE {
                s.sel.x = (o.x + dx).min(w - o.w).max(0.);
                s.sel.y = (o.y + dy).min(h - o.h).max(0.);
            } else {
                let x = |v: f32, edge: u8| (v + if d.grip & edge != 0 { dx } else { 0. }).clamp(0., w);
                let y = |v: f32, edge: u8| (v + if d.grip & edge != 0 { dy } else { 0. }).clamp(0., h);
                let (l, ri, t, b) = (x(o.x, L), x(o.right(), RI), y(o.y, T), y(o.bottom(), B));
                s.sel = r(l.min(ri), t.min(b), (ri - l).abs(), (b - t).abs());
            }
            a.redraw_win(e.win);
        }
        What::Release(1, _) => {
            if s.drag.take().is_some() && s.quick && selected(s) {
                return capture(a);
            }
            let c = cursor(s, grip(s, e.x, e.y));
            a.cursor(c);
        }
        What::Move => {
            let c = cursor(s, grip(s, e.x, e.y));
            // The coordinates follow the pointer.
            let label = s.mode.area() && !selected(s);
            a.cursor(c);
            if label {
                a.redraw_win(e.win);
            }
        }
        _ => {}
    }
}

/// The picture in the hole and the darker one around it; without pictures, for what is live, just
/// a shade. This runs for every step of a drag, over the whole screen.
fn backdrop(px: &mut tiny_skia::PixmapMut, imgs: Option<(&Pixmap, &Pixmap)>, hole: (usize, usize, usize, usize)) {
    let (w, h) = (px.width() as usize, px.height() as usize);
    let (iw, ih) = imgs.map_or((w, h), |i| (i.0.width() as usize, i.0.height() as usize));
    let n = w.min(iw);
    for (y, d) in px.data_mut().chunks_exact_mut(w * 4).take(h.min(ih)).enumerate() {
        let (a, b) = if y >= hole.1 && y < hole.3 { (hole.0.min(n) * 4, hole.2.min(n) * 4) } else { (0, 0) };
        match imgs {
            Some((img, dark)) => {
                let row = |p: &'_ Pixmap, d: &mut [u8], a: usize, b: usize| d[a..b].copy_from_slice(&p.data()[y * iw * 4..][a..b]);
                row(dark, d, 0, a);
                row(img, d, a, b);
                row(dark, d, b, n * 4);
            }
            None => [0..a, b..n * 4].into_iter().for_each(|r| d[r].chunks_exact_mut(4).for_each(|c| c.copy_from_slice(&[0, 0, 0, 107]))),
        }
    }
}
fn label(ui: &mut Ui, s: &str, place: impl Fn(f32) -> (f32, f32)) {
    let f = font(12.).medium().color(INK);
    let w = ui.width(s, f) + 16.;
    let (x, y) = place(w);
    let b = r(x.round(), y.round(), w, 24.);
    ui.c.rect(b, 7., PANEL);
    ui.text(b, s, f, Al::Center);
}
/// A click that also puts the normal pointer back; true while the pointer is over it
fn tap(ui: &mut Ui, b: R, f: impl Fn(&mut App) + 'static) -> bool {
    ui.on(b, move |a, e| match e.what {
        What::Move => a.cursor(CursorIcon::Default),
        What::Release(1, true) => {
            f(a);
            a.redraw_win(e.win);
        }
        _ => {}
    })
}
fn overlay(a: &mut App, ui: &mut Ui) {
    let s = &mut a.s.shot;
    let (mode, sel, k) = (s.mode, s.sel, ui.c.s);
    let (w, h) = (ui.w, ui.h);
    let d = |v: f32| (v * k).round().max(0.) as usize;
    let hole = if mode.area() { (d(sel.x), d(sel.y), d(sel.right()), d(sel.bottom())) } else { (0, 0, usize::MAX, usize::MAX) };
    let imgs = s.frozen.as_deref().zip(s.dark.as_ref()).filter(|_| !mode.rec());
    backdrop(&mut ui.c.px, imgs, hole);
    let edge = if mode.rec() { RED } else { Col::WHITE };
    if !mode.area() {
        let c = if mode.rec() { RED } else { ui.th.primary };
        ui.c.border(ui.all(), 0., 4., c);
    }
    let over = ui.on(ui.all(), mouse);
    if mode.area() && selected(s) {
        let o = sel.inset(-1.);
        for l in [r(o.x, o.y, o.w, 1.), r(o.x, o.bottom() - 1., o.w, 1.), r(o.x, o.y, 1., o.h), r(o.right() - 1., o.y, 1., o.h)] {
            ui.c.rect(l, 0., edge);
        }
        for i in (0..9).filter(|i| *i != 4 && !s.quick) {
            let c = r(sel.x + sel.w * (i % 3) as f32 / 2. - 5., sel.y + sel.h * (i / 3) as f32 / 2. - 5., 10., 10.);
            ui.c.rect(c, 5., Col::WHITE);
            ui.c.border(c, 5., 1., Col::BLACK.a(0.35));
        }
        let t = format!("{} × {}", sel.w.round(), sel.h.round());
        label(ui, &t, |lw| ((sel.x + (sel.w - lw) / 2.).min(w - lw - 6.).max(6.), if sel.y > 36. { sel.y - 34. } else { sel.y + 10. }));
    } else if let (true, true, Some(m)) = (mode.area(), over, ui.mouse) {
        let t = format!("{}, {}", m.0.round(), m.1.round());
        label(ui, &t, |lw| ((m.0 + 14.).min(w - lw - 6.), (m.1 + 14.).min(h - 30.)));
    }
    if !s.quick {
        // Out of the way while dragging
        let dragging = s.drag.is_some();
        let to = if dragging { 0.25 } else { 1. };
        let t = s.fade.get_or_insert(Tween::still(to));
        t.go(to, 120, Ease::Out);
        let t = *t;
        let alpha = ui.tween(&t);
        toolbar(a, ui, alpha, dragging);
    }
}

fn tool(ui: &mut Ui, x: &mut f32, y: f32, w: f32, icon: &str, dot: bool, active: bool, tip: &str, tips: &mut Option<(f32, String)>, f: impl Fn(&mut App) + 'static) {
    let b = r(*x, y, w, 40.);
    *x += w + 6.;
    let over = tap(ui, b, f);
    ui.c.rect(b, 10., if active { ACTIVE } else if over { HOVER } else { Col::CLEAR });
    ui.glyph(b, icon, 25., INK);
    if dot {
        let d = r(b.right() - 17., b.bottom() - 17., 11., 11.);
        ui.c.rect(d, 5.5, PANEL);
        ui.c.rect(d.inset(2.), 3.5, RED);
    }
    if over {
        *tips = Some((b.cx(), tip.into()));
    }
}
fn divider(ui: &mut Ui, x: &mut f32, y: f32) {
    ui.c.rect(r(*x, y + 6., 1., 28.), 0., LINE);
    *x += 7.;
}
fn toolbar(a: &mut App, ui: &mut Ui, alpha: f32, dragging: bool) {
    let (o, s) = (options(a), &a.s.shot);
    let (mode, menu) = (s.mode, s.menu);
    let ready = !mode.area() || selected(s);
    let f = font(14.).color(INK);
    let text = if o.delay > 0 { format!("Options · {}s", o.delay) } else { "Options".into() };
    let ow = ui.width(&text, f) + 20. + 22.;
    // Close, 5 tools and 3 dividers with gaps of 6, options, capture
    let w = 40. + 5. * 46. + 3. + 9. * 6. + ow + 6. + 92. + 20.;
    let b = r(((ui.w - w) / 2.).round(), ui.h - 58. - 90., w, 58.);
    let mouse = ui.mouse;
    if dragging {
        ui.mouse = None;
    }
    // Faded as one piece: what was there before is mixed in again below.
    let (pw, k) = (ui.c.px.width() as usize * 4, ui.c.s);
    let (x1, x2) = ((b.x * k).max(0.) as usize * 4, (((b.right() * k).ceil() as usize + 1) * 4).min(pw));
    let rows = (b.y * k).max(0.) as usize..((b.bottom() * k).ceil() as usize + 1).min(ui.c.px.height() as usize);
    let old: Option<Vec<u8>> = (alpha < 1. && x1 < x2).then(|| rows.clone().flat_map(|y| ui.c.px.data_mut()[y * pw + x1..y * pw + x2].to_vec()).collect());

    tap(ui, b, |_| {});
    ui.c.rect(b, 18., PANEL);
    ui.c.border(b, 18., 1., LINE);
    let (mut x, y, mut tip) = (b.x + 10., b.y + 9., None);
    let t = &mut tip;
    tool(ui, &mut x, y, 40., "cancel", false, false, "Close  ·  Esc", t, super::close);
    divider(ui, &mut x, y);
    tool(ui, &mut x, y, 46., "desktop_windows", false, mode == Mode::Screen, "Capture Entire Screen  ·  1", t, |a| set_mode(a, Mode::Screen));
    tool(ui, &mut x, y, 46., "web_asset", false, false, "Capture a Window  ·  2", t, |a| set_mode(a, Mode::Window));
    tool(ui, &mut x, y, 46., "screenshot_region", false, mode == Mode::Area, "Capture Selected Area  ·  3", t, |a| set_mode(a, Mode::Area));
    divider(ui, &mut x, y);
    tool(ui, &mut x, y, 46., "desktop_windows", true, mode == Mode::RecScreen, "Record Entire Screen  ·  4", t, |a| set_mode(a, Mode::RecScreen));
    tool(ui, &mut x, y, 46., "screenshot_region", true, mode == Mode::RecArea, "Record Selected Area  ·  5", t, |a| set_mode(a, Mode::RecArea));
    divider(ui, &mut x, y);

    let ob = r(x, y, ow, 40.);
    let over = tap(ui, ob, |a| a.s.shot.menu ^= true);
    ui.c.rect(ob, 10., if menu { ACTIVE } else if over { HOVER } else { Col::CLEAR });
    ui.text(r(ob.x + 11., y, ow, 40.), &text, f, Al::Left);
    ui.glyph(r(ob.right() - 29., y, 18., 40.), "keyboard_arrow_down", 18., Col::WHITE.a(0.55));
    x += ow + 6.;

    let cb = r(x, y, 92., 40.);
    let over = tap(ui, cb, capture);
    let k = if ready { 1. } else { 0.4 };
    let (fill, ink) = if mode.rec() { (RED, Col::WHITE) } else { (if over { Col::WHITE } else { Col::hex(0xe8e8ed) }, DARK) };
    ui.c.rect(cb, 10., fill.a(k));
    ui.text(cb, if mode.rec() { "Record" } else { "Capture" }, font(14.).semi().color(ink.a(k)), Al::Center);

    if let Some(old) = old {
        let n = x2 - x1;
        for (y, old) in rows.zip(old.chunks_exact(n)) {
            for (d, o) in ui.c.px.data_mut()[y * pw + x1..y * pw + x2].iter_mut().zip(old) {
                *d = (*o as f32 + (*d as f32 - *o as f32) * alpha) as u8;
            }
        }
    }
    if menu {
        options_menu(ui, &o, b);
    } else if let Some((cx, t)) = tip {
        label(ui, &t, |lw| (cx - lw / 2., b.y - 35.));
    }
    ui.mouse = mouse;
}
fn options_menu(ui: &mut Ui, o: &Options, bar: R) {
    enum Row {
        Head(&'static str),
        Pick(&'static str, &'static str, bool, Value),
    }
    use Row::*;
    let audio = |label, v: &'static str| Pick("audio", label, o.audio == v, v.into());
    let delay = |label, v: u64| Pick("delay", label, o.delay == v, v.into());
    let flag = |key, label, on: bool| Pick(key, label, on, (!on).into());
    let rows = [
        Head("Save to"),
        Pick("save", "Pictures › Screenshots", o.save, true.into()),
        Pick("save", "Clipboard only", !o.save, false.into()),
        Head("Timer"),
        delay("None", 0),
        delay("5 seconds", 5),
        delay("10 seconds", 10),
        Head("Recording audio"),
        audio("None", "none"),
        audio("System sound", "system"),
        audio("Microphone", "mic"),
        Head("Options"),
        flag("thumbnail", "Show floating thumbnail", o.thumbnail),
        flag("pointer", "Show mouse pointer", o.pointer),
        flag("shadow", "Window shadow", o.shadow),
        flag("sound", "Shutter sound", o.sound),
    ];
    let h = rows.iter().map(|r| if let Head(_) = r { 26. } else { 28. }).sum::<f32>() + 16.;
    let b = r((bar.right() - 250. - 60.).min(ui.w - 262.), bar.y - h - 10., 250., h);
    tap(ui, b, |_| {});
    ui.c.rect(b, 14., PANEL);
    ui.c.border(b, 14., 1., LINE);
    let mut y = b.y + 8.;
    for row in rows {
        match row {
            Head(t) => {
                ui.text(r(b.x + 16., y, 226., 26.), t, font(11.).semi().color(Col::WHITE.a(0.55)), Al::Left);
                y += 26.;
            }
            Pick(key, t, on, v) => {
                let e = r(b.x + 8., y, 234., 28.);
                y += 28.;
                if tap(ui, e, move |a| set_option(a, key, v.clone())) {
                    ui.c.rect(e, 7., HOVER);
                }
                if on {
                    ui.glyph(r(e.x + 6., e.y, 16., 28.), "check", 16., INK);
                }
                ui.text(r(e.x + 28., e.y, 200., 28.), t, font(13.).color(INK), Al::Left);
            }
        }
    }
}

// ---- status windows
fn status(a: &mut App, name: &'static str, anchor: Anchor, margin: (i32, i32, i32, i32), view: crate::app::View) -> u32 {
    let out = a.s.shot.out.clone();
    a.open(Spec { anchor, margin, ..Spec::layer(name, &out, view) })
}
fn capsule(ui: &mut Ui, w: f32, h: f32, radius: f32) -> R {
    ui.resize(w, h);
    let b = r(0., 0., w.ceil(), h);
    ui.c.rect(b, radius, Col(0.13, 0.13, 0.145, 0.94));
    ui.c.border(b, radius, 1., LINE);
    b
}
pub fn hint(a: &mut App) -> u32 {
    status(a, "Screenshot:hint", Anchor::TOP, (60, 0, 0, 0), |_, ui| {
        const TEXT: &str = "Click a window to capture  ·  Esc to cancel";
        let f = font(14.).semi().color(Col::WHITE);
        let w = ui.width(TEXT, f) + 28.;
        let b = capsule(ui, w, 38., 19.);
        ui.input_only(vec![]);
        ui.text(b, TEXT, f, Al::Center);
    })
}
pub fn countdown(a: &mut App) {
    status(a, "Screenshot:countdown", Anchor::empty(), (0, 0, 0, 0), |a, ui| {
        let b = capsule(ui, 150., 150., 34.);
        ui.input_only(vec![]);
        let n = a.s.shot.count.as_ref().map_or(0, |c| c.left);
        ui.text(b, &n.to_string(), font(76.).semi().color(Col::WHITE), Al::Center);
    });
}
/// Time and stop button of a recording
pub fn pill(a: &mut App) {
    status(a, "Screenshot:recording", Anchor::TOP | Anchor::RIGHT, (46, 12, 0, 0), |a, ui| {
        let s = a.s.shot.rec.as_ref().map_or(0, |r| r.since.elapsed().as_secs());
        let t = format!("{}:{:02}", s / 60, s % 60);
        let f = font(14.).semi().color(Col::WHITE);
        // As wide as with the widest digits, so it doesn't jump every second
        let zeros: String = t.chars().map(|c| if c == ':' { c } else { '0' }).collect();
        let tw = ui.width(&zeros, f) + 1.;
        let b = capsule(ui, 14. + 10. + 9. + tw + 9. + 22. + 14., 38., 19.);
        ui.c.rect(r(14., 14., 10., 10.), 5., RED);
        ui.text(r(33., 0., tw, 38.), &t, f, Al::Center);
        ui.glyph_filled(r(33. + tw + 9., 0., 22., 38.), "stop_circle", 22., Col::WHITE);
        ui.on(b, |a, e| match e.what {
            What::Move => a.cursor(CursorIcon::Pointer),
            What::Release(1, true) => stop_recording(a),
            _ => {}
        });
    });
    fn tick(a: &mut App) {
        if a.s.shot.rec.is_some() {
            a.redraw("Screenshot:recording");
            a.after(1000, tick);
        }
    }
    a.after(1000, tick);
}

// ---- the thumbnail
pub struct Thumb {
    path: PathBuf,
    img: Option<Pixmap>,
    video: bool,
    /// How far it is moved to the right; it leaves that way.
    x: Tween,
    /// Where the pointer took it, and whether it moved since
    held: Option<(f32, bool)>,
    swipe: f32,
    leaving: bool,
    timer: Option<RegistrationToken>,
}
const TW: f32 = 250.;
const PAD: f32 = 28.;
const AWAY: f32 = TW + 2. * PAD;
const LINGER: u64 = 6000;

pub fn preview_size(scale: f32) -> (u32, u32) {
    ((TW * scale) as u32, (190. * scale) as u32)
}
pub fn show_thumb(a: &mut App, path: PathBuf, img: Option<Pixmap>, video: bool) {
    if let Some(mut t) = a.s.shot.thumb.take() {
        a.cancel(&mut t.timer);
    }
    let timer = Some(a.after(LINGER, dismiss));
    a.s.shot.thumb = Some(Thumb { path, img, video, x: Tween::new(AWAY, 0., 240, Ease::Out), held: None, swipe: 0., leaving: false, timer });
    let out = a.s.shot.out.clone();
    // A new window, so it is on top and on the right screen
    close(a, "Screenshot:thumbnail");
    a.open(Spec { anchor: Anchor::BOTTOM | Anchor::RIGHT, size: (AWAY as u32, 200), ..Spec::layer("Screenshot:thumbnail", &out, thumb) });
}
fn linger(a: &mut App, on: bool) {
    let Some(t) = a.s.shot.thumb.as_mut().filter(|t| !t.leaving) else { return };
    let mut old = t.timer.take();
    a.cancel(&mut old);
    if on {
        let new = Some(a.after(LINGER, dismiss));
        if let Some(t) = &mut a.s.shot.thumb {
            t.timer = new;
        }
    }
}
fn dismiss(a: &mut App) {
    linger(a, false);
    let Some(t) = a.s.shot.thumb.as_mut().filter(|t| !t.leaving) else { return };
    t.leaving = true;
    t.x.go(AWAY, 240, Ease::Out);
    a.redraw("Screenshot:thumbnail");
    let timer = a.after(260, |a| {
        a.s.shot.thumb = None;
        close(a, "Screenshot:thumbnail");
    });
    if let Some(t) = &mut a.s.shot.thumb {
        t.timer = Some(timer);
    }
}
/// What a click on the picture does
fn open_it(a: &mut App, path: &Path, video: bool) {
    if video { sys::open_path(a, &path.to_string_lossy()) } else { markup(a, path) }
}
type Does = fn(&mut App, &Path, bool);
fn act(a: &mut App, f: Does) {
    let Some((p, v)) = a.s.shot.thumb.as_ref().filter(|t| !t.leaving).map(|t| (t.path.clone(), t.video)) else { return };
    dismiss(a);
    f(a, &p, v);
}
/// The picture and its buttons: a click does `f`, a drag moves the thumbnail.
fn thumb_mouse(a: &mut App, e: Ev, f: Does) {
    let Some(t) = a.s.shot.thumb.as_mut().filter(|t| !t.leaving) else { return };
    match e.what {
        What::Press(1) => t.held = Some((e.x, false)),
        What::Drag => if let Some((x, moved)) = &mut t.held {
            *moved |= (e.x - *x).abs() > 4.;
            if *moved {
                t.x = Tween::still((e.x - *x).max(0.));
                a.redraw_win(e.win);
            }
        },
        What::Release(1, inside) => match t.held.take() {
            Some((_, true)) if t.x.to > 60. => dismiss(a),
            Some((_, true)) => t.x.go(0., 200, Ease::Out),
            Some(_) if inside => act(a, f),
            _ => {}
        },
        What::Move => a.cursor(CursorIcon::Pointer),
        What::Scroll(dx, _) => {
            t.swipe += dx;
            if t.swipe.abs() > 40. {
                dismiss(a);
            }
        }
        _ => {}
    }
}
fn thumb(a: &mut App, ui: &mut Ui) {
    let Some(t) = &a.s.shot.thumb else { return };
    let h = t.img.as_ref().map_or(150., |i| TW * i.height() as f32 / i.width() as f32).clamp(130., 190.).round();
    ui.resize(AWAY, h + 2. * PAD);
    let b = r(PAD + ui.tween(&t.x).round(), PAD, TW, h);
    ui.input_only(vec![b.and(ui.all())]);
    ui.enter(b, |a, on| linger(a, !on));
    let over = ui.on(b, |a, e| thumb_mouse(a, e, open_it)) && !t.leaving;
    ui.c.shadow(b, 12., 24., 6., 0.5);
    ui.c.set_clip(Some((b, 12.)));
    ui.c.rect(b, 0., Col::hex(0x2c2c2e));
    if let Some(i) = &t.img {
        ui.c.image_fit(i, b, 0., 1.);
    }
    if over {
        ui.c.rect(b, 0., Col::BLACK.a(0.45));
    }
    ui.c.set_clip(None);
    ui.c.border(b, 12., 1., Col::WHITE.a(0.35));
    if !over {
        if t.video {
            ui.glyph_filled(b, "play_circle", 46., Col::WHITE);
        }
        return;
    }
    let shade = |over: bool| Col::WHITE.a(if over { 1. } else { 0.82 });
    let video = t.video;
    let pill = |ui: &mut Ui, y: f32, t: &str, f: Does| {
        let p = r(b.cx() - 46., b.cy() + y, 92., 30.);
        let on = ui.on(p, move |a, e| thumb_mouse(a, e, f));
        ui.c.rect(p, 15., shade(on));
        ui.text(p, t, font(13.).semi().color(DARK), Al::Center);
    };
    pill(ui, -34., "Copy", |_, p, v| {
        copy(p, v);
        toast("Copied to clipboard", "");
    });
    pill(ui, 4., if video { "Play" } else { "Markup" }, open_it);
    let corner = |ui: &mut Ui, right: bool, low: bool, icon: &str, f: Does| {
        let c = r(if right { b.right() - 36. } else { b.x + 8. }, if low { b.bottom() - 36. } else { b.y + 8. }, 28., 28.);
        let on = ui.on(c, move |a, e| thumb_mouse(a, e, f));
        ui.c.rect(c, 14., shade(on));
        ui.glyph(c, icon, 17., DARK);
    };
    corner(ui, false, false, "close", |_, _, _| {});
    corner(ui, true, false, "delete", |a, p, _| trash(a, p));
    if !video {
        corner(ui, false, true, "document_scanner", |a, p, _| copy_text(a, p));
    }
    corner(ui, true, true, "folder_open", |a, p, _| sys::open_path(a, &p.parent().unwrap_or(p).to_string_lossy()));
}
