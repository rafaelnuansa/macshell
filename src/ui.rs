//! What a view gets to draw with. Views are plain functions run for every frame of a window:
//! they draw and say what each area does. Nothing is kept between frames except app state.
use crate::{app::App, gfx::*};
use std::{rc::Rc, time::{Duration, Instant}};

#[derive(Clone, Copy)]
pub struct Theme {
    /// Whose switches, sliders and buttons
    pub kit: Kit,
    /// Window buttons at the top left, as on macOS
    pub left: bool,
    /// Strength of the shadow under panels; 1 is the designed one
    pub shadow: f32,
    pub light: bool,
    pub calm: bool, // reduce motion
    /// The large controls of Android
    pub bold: bool,
    /// Id of the style
    pub style: &'static str,
    pub icons: Icons,
    pub ink: Col,
    pub primary: Col,
    /// Text on `primary`
    pub on: Col,
    pub red: Col,
    pub green: Col,
    pub yellow: Col,
    /// Fill and edge of blurred panels
    pub glass: Col,
    pub edge: Col,
    pub line: f32,
    /// Fill of cards on top of glass
    pub card: Col,
    /// Windows; what floats on them, such as banners; the sidebar; the menu bar
    pub base: Col,
    pub raised: Col,
    pub side: Col,
    pub bar: Col,
    /// Times every corner radius
    pub round: f32,
}
/// Which system icons
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icons {
    Outline,
    Filled,
    /// Nerd Font, as in Omarchy
    Nerd,
}
/// The colour of icons, where they may have another than the text
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tint {
    Accent,
    /// Each its own
    Color,
}
impl Tint {
    pub fn named(s: &str) -> Option<Tint> {
        match s { "accent" => Some(Tint::Accent), "color" => Some(Tint::Color), _ => None }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kit {
    Mac,
    Material,
    Fluent,
    Gnome,
    Omarchy,
}
pub const ACCENTS: [(&str, u32, u32); 8] = [("blue", 0x0a84ff, 0x007aff), ("purple", 0xbf5af2, 0xaf52de), ("pink", 0xff375f, 0xff2d55), ("red", 0xff453a, 0xff3b30), ("orange", 0xff9f0a, 0xff9500), ("yellow", 0xffd60a, 0xffcc00), ("green", 0x30d158, 0x28cd41), ("graphite", 0x8e8e93, 0x8e8e93)];
impl Theme {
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
    pub glide: bool,  // and rolls on after a flick on the touchpad
}

pub struct Gfx {
    pub text: Text,
    pub icons: crate::icons::Icons,
    /// Running animations, by window and place
    pub anims: std::collections::HashMap<(u32, i32, i32), Tween>,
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
    /// The icon chosen for the plugin being drawn, and the colour of icons there
    pub mark: Option<char>,
    pub tint: Option<Tint>,
    /// Times the size of all text
    pub zoom: f32,
    /// Where the list being drawn starts: what fades in it is known by its place in the list
    pub from: f32,
}

impl Ui<'_> {
    /// Draws on a picture of its own, with the same look but without the pointer
    pub fn part<'b>(&'b mut self, px: tiny_skia::PixmapMut<'b>, s: f32, w: f32, h: f32) -> Ui<'b> {
        Ui { c: Canvas::new(px, s), th: self.th, win: self.win, out: self.out.clone(), w, h, mouse: None, down: None, focused: self.focused, now: self.now, hits: vec![], blur: vec![], input: None, want: None, again: false, clip: None, mark: self.mark, tint: self.tint, from: 0., zoom: self.zoom, g: &mut *self.g }
    }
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
        self.blur.push((b, corner(b, radius)));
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
        self.hits.push(Hit { r: b, act, enter, scroll, glide: false });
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
    /// The same for a list, which rolls on after a flick on the touchpad
    pub fn list(&mut self, b: R, f: impl Fn(&mut App, f32) + 'static) -> bool {
        let over = self.scroll(b, f);
        self.hits.last_mut().unwrap().glide = true;
        over
    }
    /// Pointer came in (true) or left (false)
    pub fn enter(&mut self, b: R, f: impl Fn(&mut App, bool) + 'static) -> bool {
        self.push(b, None, Some(Rc::new(f)), false)
    }
    pub fn held(&self, b: R) -> bool {
        self.down.is_some_and(|m| b.has(m))
    }

    /// Close, put away and full screen, at the top left of a normal window
    pub fn window_buttons(&mut self, name: &'static str) {
        let near = self.hover(r(12., 12., 66., 26.));
        for (i, (c, icon)) in [(0xff5f57, "close"), (0xfebc2e, "remove"), (0x28c840, "open_in_full")].into_iter().enumerate() {
            let b = r(16. + i as f32 * 20., 19., 12., 12.);
            self.c.rect(b, 6., if self.focused || near { Col::hex(c) } else { self.th.ink.a(0.22) });
            if near {
                self.glyph(b, icon, 10., Col::BLACK.a(0.6));
            }
            self.window_button(b.inset(-4.), name, i);
        }
    }
    /// What a button of a window does: 0 closes, 1 puts away, 2 fills the screen. True while hovered.
    pub fn window_button(&mut self, b: R, name: &'static str, i: usize) -> bool {
        let win = self.win;
        self.click(b, move |a| match i {
            0 => {
                crate::window_closing(a, name);
                a.close(win);
            }
            1 => crate::ipc::shell(a, &["scratchpad", "minimize"]),
            _ => a.niri("FullscreenWindow", serde_json::Value::Null),
        })
    }

    // ---- shorthands; the font takes the theme's ink unless it has a colour
    fn inked(&self, f: Font) -> Font {
        let f = self.sized(f);
        if f.color.is_some() { f } else { f.color(self.th.ink) }
    }
    fn sized(&self, f: Font) -> Font {
        let k = self.zoom * text_size();
        Font { size: f.size * k, line: f.line * k, ..f }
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
    /// Width and height of a text in lines
    pub fn measure(&mut self, s: &str, f: Font, w: f32, lines: u32) -> (f32, f32) {
        let f = self.sized(f);
        self.g.text.measure(s, f, Some(w), lines)
    }
    pub fn width(&mut self, s: &str, f: Font) -> f32 {
        let f = self.sized(f);
        self.g.text.width(s, f)
    }
    pub fn height(&mut self, s: &str, f: Font, w: f32, lines: u32) -> f32 {
        let f = self.sized(f);
        self.g.text.measure(s, f, Some(w), lines).1
    }
    /// Material Symbols glyph
    pub fn glyph(&mut self, b: R, name: &str, size: f32, c: Col) {
        self.any_glyph(b, name, size, self.th.icons == Icons::Filled, c);
    }
    pub fn glyph_filled(&mut self, b: R, name: &str, size: f32, c: Col) {
        self.any_glyph(b, name, size, true, c);
    }
    fn any_glyph(&mut self, b: R, name: &str, size: f32, filled: bool, c: Col) {
        let c = match self.tint {
            Some(Tint::Accent) => self.th.primary.a(c.3),
            Some(Tint::Color) => crate::nerd::color(name, self.th.light).a(c.3),
            None => c,
        };
        match self.mark.or(crate::nerd::of(name).filter(|_| self.th.icons == Icons::Nerd)) {
            Some(n) => self.nerd(b, n, size, c),
            None => self.c.glyph(&mut self.g.text, b, name, size, filled, c),
        }
    }
    pub fn nerd(&mut self, b: R, glyph: char, size: f32, c: Col) {
        // Font Awesome's are drawn larger than the rest.
        let size = if glyph < '\u{f1000}' && glyph >= '\u{f000}' && (glyph as u32) < 0xf500 { size * 0.8 } else { size };
        self.c.symbol(&mut self.g.text, b, glyph.encode_utf8(&mut [0; 4]), size, 4, c);
    }
    /// An icon of the icon theme, a path, or "material:name". False when there is none.
    pub fn icon(&mut self, b: R, name: &str, opacity: f32) -> bool {
        if let Some(n) = name.strip_prefix("material:") {
            let c = self.th.ink.a(opacity);
            self.glyph(b, n, b.w, c);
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
    /// The icon of an app as `set` says: "nerd" is a glyph, "mono" its own picture in one colour.
    pub fn app_icon(&mut self, b: R, icon: &str, px: u32, set: &str, tint: Option<Tint>, opacity: f32) -> bool {
        let th = self.th;
        let own = crate::nerd::app(icon);
        let c = match (tint, own) {
            (Some(Tint::Accent), _) => th.primary,
            (Some(Tint::Color), Some((_, c))) if set == "nerd" => if th.light { c.mix(Col::BLACK, 0.15) } else { c },
            _ => th.ink,
        };
        if let (Some((glyph, _)), "nerd") = (own, set) {
            self.nerd(b, glyph, b.w * 0.86, c.a(opacity));
            return true;
        }
        let Some(img) = self.g.icons.get(icon, px, th.light) else { return false };
        if matches!(set, "nerd" | "mono") {
            self.c.image(&img.one_color(c), b, 0., opacity);
        } else {
            self.c.image(&img, b, 0., opacity);
        }
        true
    }
    /// The rounded blurred panel of menus and popups, with its shadow
    pub fn panel(&mut self, b: R, radius: f32) {
        let th = self.th;
        self.c.shadow(b, radius, 22., 8., th.shadow * if th.light { 0.2 } else { 0.4 });
        self.blur(b, radius);
        self.c.rect(b, radius, th.glass);
        self.c.border(b, radius, th.line, th.edge);
    }
    /// A card on a panel
    pub fn card(&mut self, b: R, radius: f32) {
        let th = self.th;
        self.c.rect(b, radius, th.card);
        self.c.border(b, radius, 1., th.ink.a(0.07));
    }
    /// How much of something is used, 0..1
    pub fn progress(&mut self, b: R, v: f32, c: Col) {
        let back = self.th.ink.a(0.15);
        self.c.rect(b, b.h / 2., back);
        self.c.rect(r(b.x, b.y, b.w * v.clamp(0., 1.), b.h), b.h / 2., c);
    }
    /// A round button with only a glyph
    pub fn icon_button(&mut self, b: R, glyph: &str, size: f32, enabled: bool, f: impl Fn(&mut App) + 'static) {
        let over = enabled && self.click(b, f);
        let (hot, ink) = (self.anim(b, over, 120), self.th.ink);
        self.c.rect(b, b.w / 2., ink.a(0.12 * hot));
        let size = if over && self.held(b) { size * 0.88 } else { size };
        self.glyph_filled(b, glyph, size, ink.a(if enabled { 0.9 } else { 0.3 }));
    }
    pub fn line(&mut self, x: f32, y: f32, w: f32) {
        let c = self.th.ink.a(0.13);
        self.c.rect(r(x, y, w, 1.), 0., c);
    }
    /// 0..1, heading for `on`. Keyed by the place, so any widget can fade without state of its own.
    pub fn anim(&mut self, b: R, on: bool, ms: u64) -> f32 {
        let to = on as u8 as f32;
        if self.c.mute {
            return to;
        }
        if self.g.anims.len() > 500 {
            self.g.anims.clear();
        }
        let t = self.g.anims.entry((self.win, b.x as i32, (b.y - self.from).round() as i32)).or_insert(Tween::still(to));
        t.go(to, ms, Ease::Out);
        let t = *t;
        self.tween(&t)
    }
    /// 38 by 22, in the style of the theme
    pub fn switch(&mut self, x: f32, y: f32, on: bool, f: impl Fn(&mut App) + 'static) {
        let (th, b) = (self.th, r(x, y, 38., 22.));
        let k = self.anim(b, on, 170);
        let knob = |ui: &mut Self, size: f32, pad: f32, radius: f32, c: Col| {
            ui.c.rect(r(x + pad + k * (38. - size - 2. * pad), y + 11. - size / 2., size, size), radius, c);
        };
        match th.kit {
            Kit::Mac | Kit::Gnome => {
                self.c.rect(b, 11., th.ink.a(0.2).mix(th.primary, k));
                knob(self, 18., 2., 9., Col::WHITE);
            }
            Kit::Material => {
                self.c.rect(b, 11., th.ink.a(0.08).mix(th.primary, k));
                self.c.border(b, 11., 2. * (1. - k), th.ink.a(0.45));
                let size = 12. + 4. * k;
                knob(self, size, 5. - 2. * k, size / 2., th.ink.a(0.6).mix(th.on, k));
                if th.bold && k > 0.5 {
                    self.glyph(r(x + 3. + k * 16., y + 3., 16., 16.), "check", 12., th.primary);
                }
            }
            Kit::Fluent => {
                let b = r(x, y + 1., 38., 20.);
                self.c.rect(b, 10., th.primary.a(k));
                self.c.border(b, 10., 1. - k, th.ink.a(0.55));
                knob(self, 12. + 2. * k, 4. - k, 7., th.ink.a(0.65).mix(th.on, k));
            }
            Kit::Omarchy => {
                self.c.rect(b, 0., th.primary.a(0.25 * k));
                self.c.border(b, 0., 1.5, th.ink.a(0.4).mix(th.primary, k));
                knob(self, 14., 4., 0., th.ink.a(0.6).mix(th.primary, k));
            }
        }
        self.click(b.inset(-4.), f);
    }
    pub fn button_width(&mut self, label: &str) -> f32 {
        (self.width(label, font(13.)) + 28.).max(76.)
    }
    /// Push button, normally 28 high
    pub fn button(&mut self, b: R, label: &str, prominent: bool, enabled: bool, f: impl Fn(&mut App) + 'static) {
        let th = self.th;
        let over = enabled && self.click(b, f);
        let hot = self.anim(b, over, 120);
        let k = if enabled { 1. } else { 0.45 };
        let rad = match th.kit { Kit::Material => b.h / 2., Kit::Omarchy => 0., Kit::Fluent => 5., _ => 8. };
        // Material tints the plain ones
        let plain = if th.kit == Kit::Material { th.primary.a((0.18 + 0.08 * hot) * k) } else { th.ink.a((0.13 + 0.07 * hot) * k) };
        self.c.rect(b, rad, if prominent { th.primary.a(k) } else { plain });
        if th.kit == Kit::Omarchy {
            self.c.border(b, 0., 1., th.ink.a(0.25).mix(th.primary, hot));
        }
        if over && self.held(b) {
            self.c.rect(b, rad, Col::BLACK.a(0.15));
        }
        let f = if th.kit == Kit::Material { font(13.).medium() } else { font(13.) };
        self.text(b, label, f.color(if prominent { th.on.a(k) } else { th.ink.a(k) }), Al::Center);
    }
    /// Slider of the theme; `f` gets 0..1 while dragging, and `true` on release
    pub fn slider(&mut self, b: R, v: f32, f: impl Fn(&mut App, f32, bool) + 'static) {
        let v = v.clamp(0., 1.);
        let knob = self.slider_look(b, v);
        self.slide_area(b, v, knob, f);
    }
    /// Draws one; returns how wide its handle is
    pub fn slider_look(&mut self, b: R, v: f32) -> f32 {
        let th = self.th;
        let (knob, thick) = match th.kit { Kit::Material => (4., 4.), Kit::Omarchy => (8., 6.), Kit::Gnome => (18., 7.), Kit::Fluent => (18., 4.), Kit::Mac => (18., 5.) };
        let x = b.x + (b.w - knob) * v;
        let track = r(b.x, b.cy() - thick / 2., b.w, thick);
        if th.bold {
            // A thick track that leaves room around the handle
            let (y, right) = (b.cy() - 7., b.x + b.w);
            self.c.rect(r(b.x, y, (x - 4. - b.x).max(0.), 14.), 5., th.primary);
            self.c.rect(r(x + 8., y, (right - x - 8.).max(0.), 14.), 5., th.primary.a(0.25));
            self.c.rect(r(x, b.cy() - 12., 4., 24.), 2., th.primary);
            return knob;
        }
        let radius = if th.kit == Kit::Omarchy { 0. } else { thick / 2. };
        self.c.rect(track, radius, th.ink.a(0.18));
        self.c.rect(r(b.x, track.y, x - b.x + knob / 2., thick), radius, th.primary);
        match th.kit {
            Kit::Material => self.c.rect(r(x, b.cy() - 9., 4., 18.), 2., th.primary),
            Kit::Omarchy => self.c.rect(r(x, b.cy() - 8., 8., 16.), 0., th.ink),
            _ => {
                let k = r(x, b.cy() - 9., 18., 18.);
                self.c.shadow(k, 9., 3., 1., 0.35);
                self.c.rect(k, 9., Col::WHITE);
                if th.kit == Kit::Fluent {
                    self.c.rect(k.inset(4.), 5., th.primary);
                }
            }
        }
        knob
    }
    /// The pointer on a slider whose handle is `knob` wide
    pub fn slide_area(&mut self, b: R, v: f32, knob: f32, f: impl Fn(&mut App, f32, bool) + 'static) {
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
        let go = |s: &mut Input, to: usize| {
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

thread_local!(static SPEED: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) });
/// How fast all animations run: `look.speed`
pub fn set_speed(k: f32) {
    SPEED.set(k.clamp(0.25, 3.));
}
thread_local!(static SIZE: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) });
/// Times the size of all text: `look.textSize`
pub fn set_text_size(k: f32) {
    // Rows have fixed heights; beyond this their lines would touch.
    SIZE.set(k.clamp(0.8, 1.25));
}
fn text_size() -> f32 {
    SIZE.get()
}
pub fn speed() -> f32 {
    SPEED.get()
}
#[derive(Clone, Copy, PartialEq)]
pub enum Ease {
    Out,  // cubic
    In,   // cubic
    Back, // a little too far, then back
    Linear,
    Move, // as `look.ease` says, for what comes and goes
}
thread_local!(static CURVE: std::cell::Cell<Curve> = const { std::cell::Cell::new(Curve::Smooth) });
#[derive(Clone, Copy, PartialEq)]
pub enum Curve {
    Smooth,
    Spring,
    Snappy,
}
impl Curve {
    pub fn named(s: &str) -> Curve {
        match s { "spring" => Curve::Spring, "snappy" => Curve::Snappy, _ => Curve::Smooth }
    }
    pub fn at(self, t: f32) -> f32 {
        match self {
            Curve::Smooth => 1. - (1. - t).powi(3),
            Curve::Spring => 1. + 2.2 * (t - 1.).powi(3) + 1.2 * (t - 1.).powi(2),
            Curve::Snappy => 1. - (1. - t).powi(6),
        }
    }
}
pub fn set_curve(c: Curve) {
    CURVE.set(c);
}
pub fn curve() -> Curve {
    CURVE.get()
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
        Tween { from, to, start: Instant::now(), dur: Duration::from_millis(ms).div_f32(speed()), ease }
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
            Ease::Out => Curve::Smooth.at(t),
            Ease::In => t.powi(3),
            Ease::Back => Curve::Spring.at(t),
            Ease::Move => curve().at(t),
            Ease::Linear => t,
        };
        self.from + (self.to - self.from) * k
    }
}
