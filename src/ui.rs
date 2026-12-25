//! What a view gets to draw with. Views are plain functions run for every frame of a window:
//! they draw and say what each area does. Nothing is kept between frames except app state.
use crate::{app::App, gfx::*};
use std::{rc::Rc, time::{Duration, Instant}};

#[derive(Clone, Copy)]
pub struct Theme {
    pub light: bool,
    pub calm: bool, // reduce motion
    pub ink: Col,
    pub primary: Col,
    pub red: Col,
    pub green: Col,
    pub yellow: Col,
    /// Fill and edge of blurred panels
    pub glass: Col,
    pub edge: Col,
    /// Fill of cards on top of glass
    pub card: Col,
}
pub const ACCENTS: [(&str, u32, u32); 8] = [("blue", 0x0a84ff, 0x007aff), ("purple", 0xbf5af2, 0xaf52de), ("pink", 0xff375f, 0xff2d55), ("red", 0xff453a, 0xff3b30), ("orange", 0xff9f0a, 0xff9500), ("yellow", 0xffd60a, 0xffcc00), ("green", 0x30d158, 0x28cd41), ("graphite", 0x8e8e93, 0x8e8e93)];
impl Theme {
    pub fn new(light: bool, calm: bool, accent: &str) -> Theme {
        let a = ACCENTS.iter().find(|a| a.0 == accent).unwrap_or(&ACCENTS[0]);
        let ink = Col::hex(if light { 0x1d1d1f } else { 0xf5f5f7 });
        Theme {
            light,
            calm,
            ink,
            primary: Col::hex(if light { a.2 } else { a.1 }),
            red: Col::hex(if light { 0xff3b30 } else { 0xff453a }),
            green: Col::hex(if light { 0x28cd41 } else { 0x30d158 }),
            yellow: Col::hex(if light { 0xffcc00 } else { 0xffd60a }),
            glass: if light { Col(0.97, 0.97, 0.98, 0.78) } else { Col(0.12, 0.12, 0.135, 0.74) },
            edge: if light { Col::BLACK.a(0.14) } else { Col::WHITE.a(0.17) },
            card: if light { Col::WHITE.a(0.55) } else { Col::WHITE.a(0.09) },
        }
    }
    pub fn dim(&self) -> Col {
        self.ink.a(0.6)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    /// Button went down: 1 left, 2 middle, 3 right
    Press(u8),
    /// Moved while held
    Drag,
    /// Button went up; `true` when still inside
    Release(u8, bool),
    /// Moved over it, nothing held
    Move,
    /// Pixels, positive is down / right: (dx, dy)
    Scroll(f32, f32),
}
#[derive(Clone, Copy, Debug)]
pub struct Ev {
    pub what: What,
    /// In the window
    pub x: f32,
    pub y: f32,
    pub win: u32,
}
pub type Act = Rc<dyn Fn(&mut App, Ev)>;
pub type Enter = Rc<dyn Fn(&mut App, bool)>;
pub struct Hit {
    pub r: R,
    pub act: Option<Act>,
    pub enter: Option<Enter>,
    pub scroll: bool, // takes scrolling only
}

pub struct Gfx {
    pub text: Text,
    pub icons: crate::icons::Icons,
}

pub struct Ui<'a> {
    pub c: Canvas<'a>,
    pub g: &'a mut Gfx,
    pub th: Theme,
    pub win: u32,
    /// Name of the output
    pub out: String,
    pub w: f32,
    pub h: f32,
    pub mouse: Option<(f32, f32)>,
    /// Where the button went down, while it is held
    pub down: Option<(f32, f32)>,
    pub focused: bool,
    pub now: Instant,
    pub(crate) hits: Vec<Hit>,
    pub(crate) blur: Vec<(R, f32)>,
    pub(crate) input: Option<Vec<R>>,
    pub(crate) want: Option<(u32, u32)>,
    pub(crate) again: bool,
    pub(crate) clip: Option<R>,
}

impl Ui<'_> {
    pub fn all(&self) -> R {
        r(0., 0., self.w, self.h)
    }
    /// Draw another frame after this one (animations)
    pub fn again(&mut self) {
        self.again = true;
    }
    /// Ask for another window size. The frame is dropped when it differs, and drawn anew.
    pub fn resize(&mut self, w: f32, h: f32) {
        self.want = Some((w.ceil().max(1.) as u32, h.ceil().max(1.) as u32));
    }
    /// niri blurs what is behind this box
    pub fn blur(&mut self, b: R, radius: f32) {
        self.blur.push((b, radius));
    }
    /// Only these boxes take the pointer; elsewhere it goes through the window.
    pub fn input_only(&mut self, boxes: Vec<R>) {
        self.input = Some(boxes);
    }
    pub fn set_clip(&mut self, clip: Option<(R, f32)>) {
        self.clip = clip.map(|c| c.0);
        self.c.set_clip(clip);
    }

    // ---- pointer
    fn push(&mut self, b: R, act: Option<Act>, enter: Option<Enter>, scroll: bool) -> bool {
        let b = self.clip.map_or(b, |c| b.and(c));
        self.hits.push(Hit { r: b, act, enter, scroll });
        self.mouse.is_some_and(|m| b.has(m))
    }
    /// Is the pointer over it? Also redraws when that changes.
    pub fn hover(&mut self, b: R) -> bool {
        self.push(b, None, None, false)
    }
    /// Left click. Returns whether the pointer is over it.
    pub fn click(&mut self, b: R, f: impl Fn(&mut App) + 'static) -> bool {
        self.push(b, Some(Rc::new(move |a, e| if e.what == What::Release(1, true) { f(a) })), None, false)
    }
    /// Acts as soon as the button goes down, as menus do. The argument is the button.
    pub fn press(&mut self, b: R, f: impl Fn(&mut App, u8) + 'static) -> bool {
        self.push(b, Some(Rc::new(move |a, e| if let What::Press(n) = e.what { f(a, n) })), None, false)
    }
    /// Every pointer event. After a press, drags and the release come here wherever they are.
    pub fn on(&mut self, b: R, f: impl Fn(&mut App, Ev) + 'static) -> bool {
        self.push(b, Some(Rc::new(f)), None, false)
    }
    /// Scrolling over it, in pixels
    pub fn scroll(&mut self, b: R, f: impl Fn(&mut App, f32) + 'static) -> bool {
        self.push(b, Some(Rc::new(move |a, e| if let What::Scroll(_, y) = e.what { f(a, y) })), None, true)
    }
    /// Pointer came in (true) or left (false)
    pub fn enter(&mut self, b: R, f: impl Fn(&mut App, bool) + 'static) -> bool {
        self.push(b, None, Some(Rc::new(f)), false)
    }
    pub fn held(&self, b: R) -> bool {
        self.down.is_some_and(|m| b.has(m))
    }

    // ---- shorthands; the font takes the theme's ink unless it has a colour
    fn inked(&self, f: Font) -> Font {
        if f.color.is_some() { f } else { f.color(self.th.ink) }
    }
    /// One line in the vertical middle of the box
    pub fn text(&mut self, b: R, s: &str, f: Font, al: Al) {
        let f = self.inked(f);
        self.c.label(&mut self.g.text, b, s, f, al);
    }
    /// Wrapped, at most `lines` (0: no limit); returns the height
    pub fn para(&mut self, x: f32, y: f32, w: f32, s: &str, f: Font, lines: u32, al: Al) -> f32 {
        let f = self.inked(f);
        self.c.para(&mut self.g.text, x, y, w, s, f, lines, al)
    }
    pub fn width(&mut self, s: &str, f: Font) -> f32 {
        self.g.text.width(s, f)
    }
    pub fn height(&mut self, s: &str, f: Font, w: f32, lines: u32) -> f32 {
        self.g.text.measure(s, f, Some(w), lines).1
    }
    /// Material Symbols glyph
    pub fn glyph(&mut self, b: R, name: &str, size: f32, c: Col) {
        self.c.glyph(&mut self.g.text, b, name, size, false, c);
    }
    pub fn glyph_filled(&mut self, b: R, name: &str, size: f32, c: Col) {
        self.c.glyph(&mut self.g.text, b, name, size, true, c);
    }
    /// An icon of the icon theme, a path, or "material:name". False when there is none.
    pub fn icon(&mut self, b: R, name: &str, opacity: f32) -> bool {
        if let Some(n) = name.strip_prefix("material:") {
            let c = self.th.ink.a(opacity);
            self.c.glyph(&mut self.g.text, b, n, b.w, false, c);
            return true;
        }
        let px = (b.w * self.c.s).round() as u32;
        match self.g.icons.get(name, px, self.th.light) {
            Some(img) => {
                self.c.image(&img, b, 0., opacity);
                true
            }
            None => false,
        }
    }
    /// The rounded blurred panel of menus and popups, with its shadow
    pub fn panel(&mut self, b: R, radius: f32) {
        let th = self.th;
        self.c.shadow(b, radius, 22., 8., if th.light { 0.2 } else { 0.4 });
        self.blur(b, radius);
        self.c.rect(b, radius, th.glass);
        self.c.border(b, radius, 1., th.edge);
    }
    pub fn line(&mut self, x: f32, y: f32, w: f32) {
        let c = self.th.ink.a(0.13);
        self.c.rect(r(x, y, w, 1.), 0., c);
    }
    pub fn switch(&mut self, x: f32, y: f32, on: bool, f: impl Fn(&mut App) + 'static) {
        let b = r(x, y, 38., 22.);
        let c = if on { self.th.primary } else { self.th.ink.a(0.2) };
        self.c.rect(b, 11., c);
        self.c.rect(r(x + if on { 18. } else { 2. }, y + 2., 18., 18.), 9., Col::WHITE);
        self.click(b.inset(-4.), f);
    }
    pub fn button_width(&mut self, label: &str) -> f32 {
        (self.width(label, font(13.)) + 28.).max(76.)
    }
    /// Push button, normally 28 high
    pub fn button(&mut self, b: R, label: &str, prominent: bool, enabled: bool, f: impl Fn(&mut App) + 'static) {
        let th = self.th;
        let over = enabled && self.click(b, f);
        let k = if enabled { 1. } else { 0.45 };
        self.c.rect(b, 8., if prominent { th.primary.a(k) } else { th.ink.a(if over { 0.2 } else { 0.13 } * k) });
        if over && self.held(b) {
            self.c.rect(b, 8., Col::BLACK.a(0.15));
        }
        self.text(b, label, font(13.).color(if prominent { Col::WHITE.a(k) } else { th.ink.a(k) }), Al::Center);
    }
    /// macOS slider; `f` gets 0..1 while dragging, and `true` on release
    pub fn slider(&mut self, b: R, v: f32, f: impl Fn(&mut App, f32, bool) + 'static) {
        let th = self.th;
        let v = v.clamp(0., 1.);
        let knob = 20f32.min(b.h);
        let track = r(b.x, b.cy() - 2.5, b.w, 5.);
        let x = b.x + (b.w - knob) * v;
        self.c.rect(track, 2.5, th.ink.a(0.18));
        self.c.rect(r(b.x, track.y, x - b.x + knob / 2., 5.), 2.5, th.primary);
        let k = r(x, b.cy() - knob / 2., knob, knob);
        self.c.shadow(k, knob / 2., 3., 1., 0.35);
        self.c.rect(k, knob / 2., Col::WHITE);
        let (x0, w) = (b.x + knob / 2., b.w - knob);
        let f = Rc::new(f);
        let g = f.clone();
        self.on(r(b.x - 4., b.y, b.w + 8., b.h), move |a, e| {
            let v = ((e.x - x0) / w).clamp(0., 1.);
            match e.what {
                What::Press(1) | What::Drag => f(a, v, false),
                What::Release(1, _) => f(a, v, true),
                _ => {}
            }
        });
        self.scroll(b, move |a, y| g(a, (v - y / 500.).clamp(0., 1.), true));
    }
    /// Text field, normally 34 high. The window's key handler feeds `Input::key`.
    pub fn input(&mut self, b: R, i: &Input, placeholder: &str, focused: bool, f: impl Fn(&mut App) + 'static) {
        let th = self.th;
        self.c.rect(b, 9., th.ink.a(0.09));
        self.c.border(b, 9., if focused { 2. } else { 1. }, if focused { th.primary.a(0.8) } else { th.ink.a(0.12) });
        self.input_text(b.inset(0.).and(r(b.x + 11., b.y, b.w - 22., b.h)), i, placeholder, font(13.), focused);
        self.press(b, move |a, _| f(a));
    }
    /// Just the text, selection and cursor of an input
    pub fn input_text(&mut self, b: R, i: &Input, placeholder: &str, f: Font, focused: bool) {
        let th = self.th;
        let shown = i.shown();
        let at = |ui: &mut Self, n: usize| {
            let s: String = shown.chars().take(n).collect();
            // A trailing space has no width of its own
            ui.width(&format!("{s}|"), f) - ui.width("|", f)
        };
        let cursor = at(self, i.at);
        let shift = (cursor + 2. - b.w).max(0.);
        let old = self.clip;
        self.set_clip(Some((r(b.x - 1., b.y, b.w + 2., b.h), 0.)));
        if shown.is_empty() {
            self.text(b, placeholder, f.color(th.ink.a(0.45)), Al::Left);
        }
        if let (true, Some(s)) = (focused, i.from) {
            let (p, q) = (at(self, s.min(i.at)), at(self, s.max(i.at)));
            self.c.rect(r(b.x + p - shift, b.cy() - f.line_height() / 2., q - p, f.line_height()), 3., th.primary.a(0.45));
        }
        let w = self.width(&shown, f) + 4.;
        self.text(r(b.x - shift, b.y, w, b.h), &shown, f, Al::Left);
        if focused && i.from.is_none() {
            self.c.rect(r(b.x + cursor - shift, b.cy() - f.size * 0.62, 1.5, f.size * 1.24), 0.7, th.primary);
        }
        self.clip = None;
        self.set_clip(old.map(|o| (o, 0.)));
    }
    /// Runs a tween: its value now, and another frame while it moves
    pub fn tween(&mut self, t: &Tween) -> f32 {
        if self.th.calm {
            return t.to;
        }
        if !t.done(self.now) {
            self.again = true;
        }
        t.at(self.now)
    }
}

/// One line of editable text
#[derive(Default, Clone)]
pub struct Input {
    pub text: String,
    pub at: usize,           // cursor, in chars
    pub from: Option<usize>, // other end of the selection
    pub secret: bool,
}
impl Input {
    pub fn new(text: &str) -> Input {
        let n = text.chars().count();
        Input { text: text.into(), at: n, from: if n > 0 { Some(0) } else { None }, secret: false }
    }
    pub fn secret() -> Input {
        Input { secret: true, ..Input::default() }
    }
    pub fn clear(&mut self) {
        // Passwords don't stay in memory
        unsafe { self.text.as_bytes_mut().fill(0) };
        *self = Input { secret: self.secret, ..Input::default() };
    }
    fn shown(&self) -> String {
        if self.secret { "•".repeat(self.text.chars().count()) } else { self.text.clone() }
    }
    fn byte(&self, n: usize) -> usize {
        self.text.char_indices().nth(n).map_or(self.text.len(), |c| c.0)
    }
    fn cut(&mut self) -> Option<String> {
        let s = self.from.take()?;
        let (a, b) = (s.min(self.at), s.max(self.at));
        let (x, y) = (self.byte(a), self.byte(b));
        let old = self.text[x..y].to_string();
        self.text.replace_range(x..y, "");
        self.at = a;
        Some(old)
    }
    pub fn insert(&mut self, s: &str) {
        self.cut();
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        let b = self.byte(self.at);
        self.text.insert_str(b, &s);
        self.at += s.chars().count();
    }
    /// Editing keys. True when the key was used; Enter, Escape, Tab and up/down never are.
    pub fn key(&mut self, k: &Key) -> bool {
        use smithay_client_toolkit::seat::keyboard::Keysym as K;
        let n = self.text.chars().count();
        let chars: Vec<char> = self.text.chars().collect();
        let word_left = |mut i: usize| {
            while i > 0 && chars[i - 1] == ' ' { i -= 1 }
            while i > 0 && chars[i - 1] != ' ' { i -= 1 }
            i
        };
        let word_right = |mut i: usize| {
            while i < n && chars[i] == ' ' { i += 1 }
            while i < n && chars[i] != ' ' { i += 1 }
            i
        };
        let mut go = |s: &mut Input, to: usize| {
            if k.shift { s.from.get_or_insert(s.at); } else { s.from = None }
            s.at = to;
            if s.from == Some(to) { s.from = None }
        };
        match k.sym {
            K::Left if k.ctrl => { let t = word_left(self.at); go(self, t) }
            K::Right if k.ctrl => { let t = word_right(self.at); go(self, t) }
            K::Left => { let t = match self.from { Some(s) if !k.shift => s.min(self.at), _ => self.at.saturating_sub(1) }; go(self, t) }
            K::Right => { let t = match self.from { Some(s) if !k.shift => s.max(self.at), _ => (self.at + 1).min(n) }; go(self, t) }
            K::Home => go(self, 0),
            K::End => go(self, n),
            K::BackSpace | K::Delete => {
                if self.cut().is_none() {
                    let to = match (k.sym, k.ctrl) {
                        (K::BackSpace, true) => word_left(self.at),
                        (K::BackSpace, _) => self.at.saturating_sub(1),
                        (_, true) => word_right(self.at),
                        _ => (self.at + 1).min(n),
                    };
                    self.from = Some(to);
                    self.cut();
                }
            }
            _ if k.ctrl && !k.alt => match k.sym {
                K::a => { self.from = (n > 0).then_some(0); self.at = n }
                K::u => { self.from = Some(0); self.cut(); }
                K::c | K::x if !self.secret => {
                    if let Some(s) = self.from {
                        let (a, b) = (self.byte(s.min(self.at)), self.byte(s.max(self.at)));
                        crate::app::run(&["wl-copy", "--", &self.text[a..b]]);
                        if k.sym == K::x { self.cut(); }
                    }
                }
                K::v => if let Ok(o) = std::process::Command::new("wl-paste").args(["-n", "-t", "text"]).output() {
                    self.insert(&String::from_utf8_lossy(&o.stdout));
                },
                _ => return false,
            },
            _ => match &k.text {
                Some(t) if !k.alt && !k.logo && !t.is_empty() && !t.chars().any(|c| c.is_control()) => self.insert(t),
                _ => return false,
            },
        }
        true
    }
}

#[derive(Clone, Debug)]
pub struct Key {
    pub sym: smithay_client_toolkit::seat::keyboard::Keysym,
    pub text: Option<String>,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub logo: bool,
    pub repeat: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Ease {
    Out,  // cubic
    In,   // cubic
    Back, // a little too far, then back
    Linear,
}
#[derive(Clone, Copy)]
pub struct Tween {
    pub from: f32,
    pub to: f32,
    start: Instant,
    dur: Duration,
    ease: Ease,
}
impl Tween {
    pub fn still(v: f32) -> Tween {
        Tween { from: v, to: v, start: Instant::now(), dur: Duration::ZERO, ease: Ease::Out }
    }
    pub fn new(from: f32, to: f32, ms: u64, ease: Ease) -> Tween {
        Tween { from, to, start: Instant::now(), dur: Duration::from_millis(ms), ease }
    }
    /// Heads for another value from wherever it is now
    pub fn go(&mut self, to: f32, ms: u64, ease: Ease) {
        if self.to != to {
            *self = Tween::new(self.at(Instant::now()), to, ms, ease);
        }
    }
    pub fn done(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.start) >= self.dur
    }
    pub fn at(&self, now: Instant) -> f32 {
        if self.done(now) {
            return self.to;
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.dur.as_secs_f32();
        let k = match self.ease {
            Ease::Out => 1. - (1. - t).powi(3),
            Ease::In => t.powi(3),
            Ease::Back => 1. + 2.2 * (t - 1.).powi(3) + 1.2 * (t - 1.).powi(2),
            Ease::Linear => t,
        };
        self.from + (self.to - self.from) * k
    }
}
