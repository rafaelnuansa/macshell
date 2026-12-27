//! Drawing: shapes, text and icons on a CPU buffer. All sizes are logical pixels; `Canvas`
//! multiplies by the scale of the output. The buffer is BGRA, so colours are swapped here
//! and nowhere else.
use cosmic_text::{
    Align as CtAlign, Attrs, Buffer, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics,
    Shaping, SwashCache, SwashContent, Weight, Wrap, fontdb,
};
use std::{collections::HashMap, path::Path, rc::Rc};
use tiny_skia::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Col(pub f32, pub f32, pub f32, pub f32);
impl Col {
    pub const WHITE: Col = Col(1., 1., 1., 1.);
    pub const BLACK: Col = Col(0., 0., 0., 1.);
    pub const CLEAR: Col = Col(0., 0., 0., 0.);
    pub const fn hex(v: u32) -> Col {
        Col(((v >> 16) & 255) as f32 / 255., ((v >> 8) & 255) as f32 / 255., (v & 255) as f32 / 255., 1.)
    }
    /// The same colour with this opacity
    pub const fn a(self, a: f32) -> Col {
        Col(self.0, self.1, self.2, a)
    }
    /// 0..1 as the eye sees it
    pub fn brightness(self) -> f32 {
        0.2126 * self.0 + 0.7152 * self.1 + 0.0722 * self.2
    }
    pub fn to_hex(self) -> u32 {
        let c = |v: f32| (v.clamp(0., 1.) * 255.).round() as u32;
        c(self.0) << 16 | c(self.1) << 8 | c(self.2)
    }
    pub fn mix(self, o: Col, t: f32) -> Col {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Col(m(self.0, o.0), m(self.1, o.1), m(self.2, o.2), m(self.3, o.3))
    }
    fn skia(self) -> Color {
        let c = |v: f32| v.clamp(0., 1.);
        Color::from_rgba(c(self.2), c(self.1), c(self.0), c(self.3)).unwrap()
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}
impl R {
    pub fn has(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    pub fn inset(self, d: f32) -> R {
        r(self.x + d, self.y + d, self.w - 2. * d, self.h - 2. * d)
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.
    }
    /// A box of this size in the middle of this one
    pub fn mid(&self, w: f32, h: f32) -> R {
        r(self.cx() - w / 2., self.cy() - h / 2., w, h)
    }
    pub fn and(&self, o: R) -> R {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        r(x, y, (self.right().min(o.right()) - x).max(0.), (self.bottom().min(o.bottom()) - y).max(0.))
    }
}

/// An image with its channels already in buffer order
pub type Img = Rc<Pixmap>;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Al {
    Left,
    Center,
    Right,
}

pub struct Text {
    pub fonts: FontSystem,
    swash: SwashCache,
    layouts: HashMap<(String, u32, u16, u32, u32, u8, u32), Rc<Buffer>>,
    /// The font without a choice, and the weights of the chosen one (empty: it has them all)
    usual: &'static str,
    weights: Vec<u16>,
}
/// Installed fonts for Latin text: family, file, and whether one file has all weights
pub fn families() -> Vec<(String, String, bool)> {
    let (t, _) = crate::app::output(&["fc-list", "-f", "%{family[0]}\t%{file}\t%{variable}\n", ":lang=en:outline=true:scalable=true"]);
    let mut v: Vec<_> = t.lines().filter_map(|l| {
        let mut p = l.split('\t');
        Some((p.next()?.to_string(), p.next()?.to_string(), p.next()? == "True"))
    }).filter(|f| !f.0.is_empty() && !f.0.starts_with('.')).collect();
    v.sort_by_cached_key(|f| (f.0.to_lowercase(), f.clone()));
    v.dedup();
    v
}

/// How text looks. `font(13.).bold().color(c)`
#[derive(Clone, Copy)]
pub struct Font {
    pub size: f32,
    pub weight: u16,
    pub color: Option<Col>,
    pub family: u8, // 0 Inter, 1 monospace, 2 icons, 3 filled icons
    pub line: f32,
}
pub const fn font(size: f32) -> Font {
    Font { size, weight: 400, color: None, family: 0, line: 0. }
}
impl Font {
    pub const fn w(self, weight: u16) -> Font {
        Font { weight, ..self }
    }
    pub const fn medium(self) -> Font {
        self.w(500)
    }
    pub const fn semi(self) -> Font {
        self.w(600)
    }
    pub const fn bold(self) -> Font {
        self.w(700)
    }
    pub const fn color(self, c: Col) -> Font {
        Font { color: Some(c), ..self }
    }
    pub const fn mono(self) -> Font {
        Font { family: 1, ..self }
    }
    /// Line height; the default is 1.3 times the size
    pub const fn line(self, line: f32) -> Font {
        Font { line, ..self }
    }
    pub fn line_height(&self) -> f32 {
        if self.line > 0. { self.line } else { (self.size * 1.3).round() }
    }
}

impl Text {
    pub fn new() -> Text {
        let mut db = fontdb::Database::new();
        for f in [&include_bytes!("../assets/icons.ttf")[..], &include_bytes!("../assets/icons-filled.ttf")[..], &include_bytes!("../assets/icons-nerd.ttf")[..]] {
            db.load_font_data(f.to_vec());
        }
        // Only the fonts the shell can need: reading every installed one costs time and memory.
        let mut names: Vec<String> = ["Regular", "Medium", "Semibold", "Bold", "Light", "Thin"].iter().map(|w| format!("/usr/local/share/fonts/sf-pro-display/SF-Pro-Display-{w}.otf")).collect();
        let sf = Path::new(&names[0]).exists();
        if !sf {
            names = vec!["/usr/share/fonts/inter/InterVariable.ttf".to_string()];
        }
        for pattern in ["sans", "sans:lang=ja", "sans:lang=ar", "sans:lang=hi", "sans:lang=th", "emoji", "monospace"] {
            if let Ok(o) = std::process::Command::new("fc-match").args(["-f", "%{file}", pattern]).output() {
                names.push(String::from_utf8_lossy(&o.stdout).into());
            }
        }
        let mono = names.last().cloned().unwrap_or_default();
        for n in ["/usr/share/fonts/noto/NotoSans-Regular.ttf", "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf"] {
            names.push(n.into());
        }
        names.sort();
        names.dedup();
        for n in &names {
            if !n.ends_with("Inter.ttc") {
                let _ = db.load_font_file(n);
            }
        }
        let mono = names_mono(&db, &mono);
        db.set_monospace_family(mono);
        let usual = if sf { "SF Pro Display" } else { "Inter Variable" };
        db.set_sans_serif_family(usual);
        Text { fonts: FontSystem::new_with_locale_and_db("en-US".into(), db), swash: SwashCache::new(), layouts: HashMap::new(), usual, weights: vec![] }
    }
    /// Drops everything laid out and drawn
    pub fn forget(&mut self) {
        self.layouts = HashMap::new();
        self.swash = SwashCache::new();
    }
    /// Another font for all text, out of `families()`; the usual one when it is not there
    pub fn set_family(&mut self, name: &str, all: &[(String, String, bool)]) {
        let db = self.fonts.db_mut();
        let mine: Vec<_> = all.iter().filter(|f| f.0 == name).collect();
        for (_, file, _) in &mine {
            let there = db.faces().any(|f| match &f.source {
                fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _) => p == Path::new(file),
                _ => false,
            });
            if !there {
                let _ = db.load_font_file(file);
            }
        }
        self.weights = db.faces().filter(|f| f.style == fontdb::Style::Normal && f.families.iter().any(|n| n.0 == name)).map(|f| f.weight.0).collect();
        db.set_sans_serif_family(if self.weights.is_empty() { self.usual } else { name });
        if mine.iter().any(|f| f.2) {
            self.weights.clear();
        }
        self.layouts.clear();
    }

    /// `width`: wrap or cut there; `lines`: 1 is a single line, more wraps, 0 wraps without end
    fn layout(&mut self, text: &str, mut f: Font, width: Option<f32>, lines: u32, al: Al, s: f32) -> Rc<Buffer> {
        // A weight the font lacks would be drawn in another font.
        if let (0, Some(w)) = (f.family, self.weights.iter().min_by_key(|w| w.abs_diff(f.weight))) {
            f.weight = *w;
        }
        let key = (text.to_string(), (f.size * 64.) as u32, f.weight, width.map_or(u32::MAX, |w| (w * 8.) as u32), lines | (f.family as u32) << 16, al as u8, (s * 256.) as u32 ^ ((f.line * 16.) as u32) << 12);
        if let Some(b) = self.layouts.get(&key) {
            return b.clone();
        }
        if self.layouts.len() > 600 {
            self.layouts.clear();
        }
        if self.swash.image_cache.len() > 3000 {
            self.swash.image_cache.clear();
        }
        let fs = &mut self.fonts;
        let mut b = Buffer::new_empty(Metrics::new(f.size * s, f.line_height() * s));
        b.set_wrap(if lines == 1 { Wrap::None } else { Wrap::WordOrGlyph });
        if width.is_some() && lines > 0 {
            b.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(lines as usize)));
        }
        b.set_size(width.map(|w| (w * s).max(1.)), None);
        let family = match f.family {
            0 => Family::SansSerif,
            1 => Family::Monospace,
            2 => Family::Name("Macshell Icons"),
            4 => Family::Name("Macshell Nerd"),
            _ => Family::Name("Macshell Icons Filled"),
        };
        let align = match al {
            Al::Left => None,
            Al::Center => Some(CtAlign::Center),
            Al::Right => Some(CtAlign::Right),
        };
        let attrs = Attrs::new().family(family).weight(Weight(f.weight));
        let one;
        let text = if lines == 1 && text.contains('\n') {
            one = text.replace('\n', " ");
            &one
        } else {
            text
        };
        b.set_text(text, &attrs, Shaping::Advanced, if width.is_some() { align } else { None });
        b.shape_until_scroll(fs, false);
        let b = Rc::new(b);
        self.layouts.insert(key, b.clone());
        b
    }

    /// Width and height
    pub fn measure(&mut self, text: &str, f: Font, width: Option<f32>, lines: u32) -> (f32, f32) {
        // Measured at 1x: close enough at other scales, and the layout doesn't depend on them.
        let b = self.layout(text, f, width, lines, Al::Left, 1.);
        let (mut w, mut n) = (0f32, 0);
        for run in b.layout_runs() {
            w = w.max(run.line_w);
            n += 1;
        }
        (w.ceil(), n.max(1) as f32 * f.line_height())
    }
    pub fn width(&mut self, text: &str, f: Font) -> f32 {
        self.measure(text, f, None, 1).0
    }
}
/// The family in the file the system uses for "monospace"; other fonts, our icons too, may claim to be one
fn names_mono(db: &fontdb::Database, file: &str) -> String {
    let from = |f: &&fontdb::FaceInfo| match &f.source {
        fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _) => p == Path::new(file),
        _ => false,
    };
    db.faces().find(from).and_then(|f| f.families.first()).map_or("monospace".into(), |f| f.0.clone())
}

pub struct Canvas<'a> {
    pub px: PixmapMut<'a>,
    pub s: f32,
    clip: Option<(R, Option<Mask>)>,
    /// Draws nothing, to find out how wide something is
    pub mute: bool,
    /// Only this box (in real pixels) will be used: what lies outside need not be drawn
    pub only: Option<R>,
}

thread_local!(static ROUND: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) });
/// The theme's corners, times what the views ask for
pub fn set_round(k: f32) {
    ROUND.set(k);
}
/// Circles and pills keep their shape in every theme.
pub fn corner(b: R, radius: f32) -> f32 {
    if radius * 2. >= b.w.min(b.h) - 1.5 { radius } else { radius * ROUND.get() }
}

pub fn rrect(b: R, radius: f32) -> Option<tiny_skia::Path> {
    let rad = radius.min(b.w / 2.).min(b.h / 2.).max(0.);
    if b.w <= 0. || b.h <= 0. {
        return None;
    }
    let mut p = PathBuilder::new();
    if rad < 0.1 {
        p.push_rect(Rect::from_xywh(b.x, b.y, b.w, b.h)?);
        return p.finish();
    }
    let k = rad * 0.5523;
    let (x, y, x2, y2) = (b.x, b.y, b.right(), b.bottom());
    p.move_to(x + rad, y);
    p.line_to(x2 - rad, y);
    p.cubic_to(x2 - rad + k, y, x2, y + rad - k, x2, y + rad);
    p.line_to(x2, y2 - rad);
    p.cubic_to(x2, y2 - rad + k, x2 - rad + k, y2, x2 - rad, y2);
    p.line_to(x + rad, y2);
    p.cubic_to(x + rad - k, y2, x, y2 - rad + k, x, y2 - rad);
    p.line_to(x, y + rad);
    p.cubic_to(x, y + rad - k, x + rad - k, y, x + rad, y);
    p.close();
    p.finish()
}

impl<'a> Canvas<'a> {
    pub fn new(px: PixmapMut<'a>, s: f32) -> Canvas<'a> {
        Canvas { px, s, clip: None, mute: false, only: None }
    }
    /// Nothing of this box, in real pixels, is wanted
    fn unseen(&self, d: R) -> bool {
        self.mute || self.only.is_some_and(|o| d.x > o.right() + 1. || d.right() < o.x - 1. || d.y > o.bottom() + 1. || d.bottom() < o.y - 1.)
    }
    fn unseen_path(&self, p: &tiny_skia::Path, wide: f32) -> bool {
        let b = p.bounds();
        self.unseen(self.dev(r(b.left() - wide, b.top() - wide, b.width() + 2. * wide, b.height() + 2. * wide)))
    }
    fn dev(&self, b: R) -> R {
        r(b.x * self.s, b.y * self.s, b.w * self.s, b.h * self.s)
    }
    /// Everything until the next call stays inside this box. Rounded corners cost a mask.
    pub fn set_clip(&mut self, clip: Option<(R, f32)>) {
        self.clip = clip.and_then(|(b, radius)| {
            let b = self.dev(b);
            let mut m = Mask::new(self.px.width(), self.px.height())?;
            if let Some(p) = rrect(b, corner(b, radius * self.s)) {
                m.fill_path(&p, FillRule::Winding, true, Transform::identity());
            }
            Some((b, Some(m)))
        });
    }
    fn paint(c: Col) -> Paint<'static> {
        let mut p = Paint { anti_alias: true, ..Paint::default() };
        p.set_color(c.skia());
        p
    }
    pub fn path(&mut self, path: &tiny_skia::Path, c: Col) {
        if self.unseen_path(path, 0.) {
            return;
        }
        // `path` is in logical pixels
        let t = Transform::from_scale(self.s, self.s);
        self.px.fill_path(path, &Self::paint(c), FillRule::Winding, t, self.clip.as_ref().and_then(|c| c.1.as_ref()));
    }
    pub fn stroke(&mut self, path: &tiny_skia::Path, width: f32, c: Col) {
        if self.unseen_path(path, width) {
            return;
        }
        let st = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        let t = Transform::from_scale(self.s, self.s);
        self.px.stroke_path(path, &Self::paint(c), &st, t, self.clip.as_ref().and_then(|c| c.1.as_ref()));
    }
    pub fn rect(&mut self, b: R, radius: f32, c: Col) {
        let d = self.dev(b);
        if c.3 <= 0. || self.unseen(d) {
            return;
        }
        // The background of a bar is wide, the part wanted of it small.
        let d = match self.only { Some(o) if radius == 0. => d.and(r(o.x.floor() - 1., o.y.floor() - 1., o.w.ceil() + 3., o.h.ceil() + 3.)), _ => d };
        if let Some(p) = rrect(d, corner(d, radius * self.s)) {
            self.px.fill_path(&p, &Self::paint(c), FillRule::Winding, Transform::identity(), self.clip.as_ref().and_then(|c| c.1.as_ref()));
        }
    }
    /// An outline drawn inside the box
    pub fn border(&mut self, b: R, radius: f32, width: f32, c: Col) {
        if c.3 <= 0. || width <= 0. || self.unseen(self.dev(b)) {
            return;
        }
        let w = (width * self.s).round().max(1.);
        let radius = corner(self.dev(b), radius * self.s);
        let d = self.dev(b).inset(w / 2.);
        if let Some(p) = rrect(d, radius - w / 2.) {
            let st = Stroke { width: w, ..Stroke::default() };
            self.px.stroke_path(&p, &Self::paint(c), &st, Transform::identity(), self.clip.as_ref().and_then(|c| c.1.as_ref()));
        }
    }
    /// Top to bottom gradient
    pub fn gradient(&mut self, b: R, radius: f32, top: Col, bottom: Col) {
        let d = self.dev(b);
        let (Some(p), Some(g)) = (
            rrect(d, corner(d, radius * self.s)),
            LinearGradient::new(Point::from_xy(d.x, d.y), Point::from_xy(d.x, d.bottom()), vec![GradientStop::new(0., top.skia()), GradientStop::new(1., bottom.skia())], SpreadMode::Pad, Transform::identity()),
        ) else {
            return;
        };
        let paint = Paint { shader: g, anti_alias: true, ..Paint::default() };
        self.px.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), self.clip.as_ref().and_then(|c| c.1.as_ref()));
    }
    /// A soft shadow around a box, drawn only outside of it, so glass stays clear.
    pub fn shadow(&mut self, b: R, radius: f32, blur: f32, dy: f32, alpha: f32) {
        let s = self.s;
        let (d, blur) = (self.dev(b), blur * s);
        let rad = corner(d, radius * s);
        let sh = r(d.x, d.y + dy * s, d.w, d.h);
        let (w, h) = (self.px.width() as i32, self.px.height() as i32);
        let dist = |b: R, x: f32, y: f32| {
            let qx = (x - b.cx()).abs() - b.w / 2. + rad;
            let qy = (y - b.cy()).abs() - b.h / 2. + rad;
            (qx.max(0.).powi(2) + qy.max(0.).powi(2)).sqrt() + qx.max(qy).min(0.) - rad
        };
        let data = self.px.data_mut();
        for y in ((sh.y - blur) as i32).max(0)..((sh.bottom() + blur) as i32 + 1).min(h) {
            let fy = y as f32 + 0.5;
            let (x0, x1) = (((sh.x - blur) as i32).max(0), ((sh.right() + blur) as i32 + 1).min(w));
            // Nothing is drawn inside the box, so skip most of it.
            let hole = if fy < d.y + 1. || fy > d.bottom() - 1. { None } else { Some(if fy > d.y + rad && fy < d.bottom() - rad { 1. } else { rad + 1. }) };
            let (h0, h1) = hole.map_or((x1, x1), |i| ((d.x + i) as i32, (d.right() - i) as i32));
            let h0 = h0.clamp(x0, x1.max(x0));
            for x in (x0..h0).chain(h1.max(h0)..x1) {
                let fx = x as f32 + 0.5;
                let outside = (dist(d, fx, fy) + 0.5).clamp(0., 1.);
                if outside <= 0. {
                    continue;
                }
                let t = (0.5 - dist(sh, fx, fy) / (2. * blur)).clamp(0., 1.);
                let a = t * t * (3. - 2. * t) * alpha * outside;
                if a > 0.002 {
                    let i = ((y * w + x) * 4) as usize;
                    for c in &mut data[i..i + 3] {
                        *c = (*c as f32 * (1. - a)) as u8;
                    }
                    data[i + 3] = (data[i + 3] as f32 * (1. - a) + 255. * a) as u8;
                }
            }
        }
    }
    /// Fills the box with the image, cropping what sticks out.
    pub fn image(&mut self, img: &Pixmap, b: R, radius: f32, opacity: f32) {
        let d = self.dev(b);
        if self.unseen(d) {
            return;
        }
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let k = (d.w / iw).max(d.h / ih);
        let exact = (k - 1.).abs() < 0.002;
        let (mut x, mut y) = (d.cx() - iw * k / 2., d.cy() - ih * k / 2.);
        if exact {
            (x, y) = (x.round(), y.round());
        }
        let t = Transform::from_row(if exact { 1. } else { k }, 0., 0., if exact { 1. } else { k }, x, y);
        let q = if exact { FilterQuality::Nearest } else if k > 0.5 { FilterQuality::Bilinear } else { FilterQuality::Bicubic };
        let mut paint = Paint { shader: Pattern::new(img.as_ref(), SpreadMode::Pad, q, opacity, t), anti_alias: radius > 0. || !exact, ..Paint::default() };
        paint.blend_mode = BlendMode::SourceOver;
        let whole = if exact && radius == 0. { r(d.x.round(), d.y.round(), d.w.round(), d.h.round()) } else { d };
        if let Some(p) = rrect(whole, corner(whole, radius * self.s)) {
            self.px.fill_path(&p, &paint, FillRule::Winding, Transform::identity(), self.clip.as_ref().and_then(|c| c.1.as_ref()));
        }
    }
    /// The whole image inside the box, keeping its shape
    pub fn image_fit(&mut self, img: &Pixmap, b: R, radius: f32, opacity: f32) {
        let k = (b.w / img.width() as f32).min(b.h / img.height() as f32);
        self.image(img, b.mid(img.width() as f32 * k, img.height() as f32 * k), radius, opacity);
    }

    fn layout_at(&mut self, t: &mut Text, b: &Buffer, x: f32, y: f32, c: Col) {
        if self.mute {
            return;
        }
        let (w, h) = (self.px.width() as i32, self.px.height() as i32);
        let (cx1, cy1, cx2, cy2) = match &self.clip {
            Some((k, _)) => (k.x as i32, k.y as i32, (k.right() as i32).min(w), (k.bottom() as i32).min(h)),
            None => (0, 0, w, h),
        };
        let (cx1, cy1) = (cx1.max(0), cy1.max(0));
        let data = self.px.data_mut();
        for run in b.layout_runs() {
            if self.only.is_some_and(|o| x > o.right() || x + run.line_w * 1.2 + 8. < o.x) && run.glyphs.first().is_none_or(|g| g.x < 1.) {
                continue;
            }
            if y + run.line_top > cy2 as f32 || y + run.line_top + run.line_height < cy1 as f32 {
                continue;
            }
            for g in run.glyphs {
                let p = g.physical((x, y + run.line_y), 1.);
                let Some(img) = t.swash.get_image(&mut t.fonts, p.cache_key) else { continue };
                let (gx, gy) = (p.x + img.placement.left, p.y - img.placement.top);
                let (gw, gh) = (img.placement.width as i32, img.placement.height as i32);
                let color = matches!(img.content, SwashContent::Color);
                let sub = matches!(img.content, SwashContent::SubpixelMask);
                for row in (cy1 - gy).max(0)..gh.min(cy2 - gy) {
                    for col in (cx1 - gx).max(0)..gw.min(cx2 - gx) {
                        let i = (row * gw + col) as usize;
                        let o = (((gy + row) * w + gx + col) * 4) as usize;
                        let (b, g, r, a) = if color {
                            let q = &img.data[i * 4..i * 4 + 4];
                            let a = q[3] as f32 / 255. * c.3;
                            (q[2] as f32 * a, q[1] as f32 * a, q[0] as f32 * a, a)
                        } else {
                            let m = if sub { img.data[i * 4 + 1] } else { img.data[i] };
                            if m == 0 {
                                continue;
                            }
                            let a = m as f32 / 255. * c.3;
                            (c.2 * 255. * a, c.1 * 255. * a, c.0 * 255. * a, a)
                        };
                        let d = &mut data[o..o + 4];
                        let k = 1. - a;
                        d[0] = (d[0] as f32 * k + b + 0.5) as u8;
                        d[1] = (d[1] as f32 * k + g + 0.5) as u8;
                        d[2] = (d[2] as f32 * k + r + 0.5) as u8;
                        d[3] = (d[3] as f32 * k + a * 255. + 0.5) as u8;
                    }
                }
            }
        }
    }
    /// One line, vertically centered in the box, cut with "…" when too long
    pub fn label(&mut self, t: &mut Text, b: R, text: &str, f: Font, al: Al) {
        if text.is_empty() || b.w <= 0. {
            return;
        }
        let l = t.layout(text, f, Some(b.w), 1, al, self.s);
        let y = (b.y + (b.h - f.line_height()) / 2.) * self.s;
        // Glyphs land on the whole pixel above their baseline; below 100% that is far enough to look crooked.
        let line = l.layout_runs().next().map_or(0., |r| r.line_y);
        let y = if self.s < 1. { (y + line).round() - line + 0.01 } else { y.round() };
        self.layout_at(t, &l, b.x * self.s, y, f.color.unwrap_or(Col::WHITE));
    }
    /// Wrapped text from the top of the box; returns its height
    pub fn para(&mut self, t: &mut Text, x: f32, y: f32, w: f32, text: &str, f: Font, lines: u32, al: Al) -> f32 {
        let l = t.layout(text, f, Some(w), lines, al, self.s);
        self.layout_at(t, &l, x * self.s, (y * self.s).round(), f.color.unwrap_or(Col::WHITE));
        l.layout_runs().count() as f32 * f.line_height()
    }
    /// A laid out text the caller keeps, e.g. an editor
    pub fn buffer(&mut self, t: &mut Text, b: &Buffer, x: f32, y: f32, c: Col) {
        self.layout_at(t, b, x * self.s, y * self.s, c);
    }
    /// A Material Symbols glyph in the middle of the box
    pub fn glyph(&mut self, t: &mut Text, b: R, name: &str, size: f32, filled: bool, c: Col) {
        self.symbol(t, b, name, size, if filled { 3 } else { 2 }, c);
    }
    /// The same from any of the icon fonts
    pub fn symbol(&mut self, t: &mut Text, b: R, name: &str, size: f32, family: u8, c: Col) {
        let f = Font { size, weight: 400, color: Some(c), family, line: size };
        let l = t.layout(name, f, None, 1, Al::Left, self.s);
        let w = l.layout_runs().next().map_or(0., |r| r.line_w);
        let x = (b.cx() * self.s - w / 2.).round();
        self.layout_at(t, &l, x, ((b.cy() - size / 2.) * self.s).round(), c);
    }
    /// Moves everything drawn so far down by `rows` real pixels, up when negative
    pub fn shift(&mut self, rows: i32) {
        let (w, len) = (self.px.width() as usize * 4, self.px.data_mut().len());
        let n = rows.unsigned_abs() as usize * w;
        if n == 0 || n >= len {
            return;
        }
        let d = self.px.data_mut();
        if rows > 0 {
            d.copy_within(..len - n, n);
            d[..n].fill(0);
        } else {
            d.copy_within(n.., 0);
            d[len - n..].fill(0);
        }
    }
    /// Moves everything drawn so far to the right, or left when negative
    pub fn slide(&mut self, cols: i32) {
        let w = self.px.width() as usize * 4;
        let n = (cols.unsigned_abs() as usize * 4).min(w);
        if n == 0 {
            return;
        }
        for l in self.px.data_mut().chunks_exact_mut(w) {
            if cols > 0 {
                l.copy_within(..w - n, n);
                l[..n].fill(0);
            } else {
                l.copy_within(n.., 0);
                l[w - n..].fill(0);
            }
        }
    }
    /// Shrinks everything drawn so far towards the middle of the top (0) or bottom (1).
    pub fn scale(&mut self, k: f32, y: f32) {
        // shortcut: a whole large screen takes too long for one frame, so that only fades
        if k == 1. || self.px.width() * self.px.height() > 2_500_000 {
            return;
        }
        let old = self.px.as_ref().to_owned();
        let (w, h) = (old.width() as f32, old.height() as f32);
        self.px.fill(tiny_skia::Color::TRANSPARENT);
        let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        self.px.draw_pixmap(0, 0, old.as_ref(), &paint, Transform::from_row(k, 0., 0., k, w / 2. * (1. - k), h * y * (1. - k)), None);
    }
    /// Multiplies everything drawn so far, to fade a whole window
    pub fn fade(&mut self, a: f32) {
        let k = (a.clamp(0., 1.) * 256.) as u32;
        for b in self.px.data_mut() {
            *b = ((*b as u32 * k) >> 8) as u8;
        }
    }
}

/// Swaps red and blue, into or out of buffer order
pub fn swap(p: &mut Pixmap) {
    for c in p.data_mut().chunks_exact_mut(4) {
        c.swap(0, 2);
    }
}

pub fn from_rgba(img: image::RgbaImage) -> Pixmap {
    let (w, h) = img.dimensions();
    let mut data = img.into_raw();
    for c in data.chunks_exact_mut(4) {
        let a = c[3] as u32;
        let m = |v: u8| ((v as u32 * a + 127) / 255) as u8;
        (c[0], c[1], c[2]) = (m(c[2]), m(c[1]), m(c[0]));
    }
    Pixmap::from_vec(data, IntSize::from_wh(w, h).unwrap()).unwrap()
}

/// Reads an image file. `fit`: at most this size; `cover`: fills this size and is cropped to it.
pub fn load(path: &Path, w: u32, h: u32, cover: bool) -> Option<Pixmap> {
    let data = std::fs::read(path).ok()?;
    decode(&data, w, h, cover)
}
pub fn decode(data: &[u8], w: u32, h: u32, cover: bool) -> Option<Pixmap> {
    if w == 0 || h == 0 {
        return None;
    }
    let head = &data[..data.len().min(600)];
    if head.windows(4).any(|w| w == b"<svg" || w == b"<?xm") || data.starts_with(&[0x1f, 0x8b]) {
        return svg(data, w, h);
    }
    let mut dec = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?.into_decoder().ok()?;
    let turn = image::ImageDecoder::orientation(&mut dec).ok();
    let mut img = image::DynamicImage::from_decoder(dec).ok()?;
    if let Some(t) = turn {
        img.apply_orientation(t);
    }
    let img = if cover {
        img.resize_to_fill(w, h, image::imageops::FilterType::Triangle)
    } else if img.width() > w || img.height() > h {
        img.resize(w, h, image::imageops::FilterType::CatmullRom)
    } else {
        img
    };
    Some(from_rgba(img.into_rgba8()))
}
pub fn svg(data: &[u8], w: u32, h: u32) -> Option<Pixmap> {
    use resvg::{tiny_skia as ts, usvg};
    let tree = usvg::Tree::from_data(data, &usvg::Options::default(), &usvg::Resolvers::default()).ok()?;
    let k = (w as f32 / tree.size().width()).min(h as f32 / tree.size().height());
    let mut p = ts::Pixmap::new(w, h)?;
    let (x, y) = ((w as f32 - tree.size().width() * k) / 2., (h as f32 - tree.size().height() * k) / 2.);
    resvg::render(&tree, ts::Transform::from_row(k, 0., 0., k, x, y), &mut p.as_mut());
    let mut out = Pixmap::from_vec(p.take(), IntSize::from_wh(w, h)?)?;
    swap(&mut out);
    Some(out)
}

pub trait OneColor {
    /// Only light and dark stay, in this colour.
    fn one_color(&self, c: Col) -> Pixmap;
}
impl OneColor for Pixmap {
    fn one_color(&self, ink: Col) -> Pixmap {
        let mut p = self.clone();
        p.data_mut().chunks_exact_mut(4).for_each(|c| {
            let grey = (c[0] as f32 * 0.11 + c[1] as f32 * 0.59 + c[2] as f32 * 0.3) / (c[3] as f32).max(1.);
            let v = c[3] as f32 * (0.3 + 0.7 * grey);
            (c[0], c[1], c[2], c[3]) = ((v * ink.2) as u8, (v * ink.1) as u8, (v * ink.0) as u8, v as u8);
        });
        p
    }
}
/// Three box blurs, close to a gaussian. For the lock screen; windows are blurred by niri.
pub fn blur(p: &mut Pixmap, radius: usize) {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let mut tmp = vec![0u8; w * h * 4];
    fn pass(src: &[u8], dst: &mut [u8], n: usize, m: usize, step: usize, line: usize, rad: usize) {
        let k = (2 * rad + 1) as u32;
        for l in 0..m {
            for c in 0..4 {
                let at = |i: isize| src[l * line + (i.clamp(0, n as isize - 1) as usize) * step + c] as u32;
                let mut sum: u32 = (-(rad as isize)..=rad as isize).map(at).sum();
                for i in 0..n as isize {
                    dst[l * line + i as usize * step + c] = (sum / k) as u8;
                    sum = sum + at(i + rad as isize + 1) - at(i - rad as isize);
                }
            }
        }
    }
    for _ in 0..3 {
        pass(p.data(), &mut tmp, w, h, 4, w * 4, radius);
        pass(&tmp, p.data_mut(), h, w, w * 4, 4, radius);
    }
}
