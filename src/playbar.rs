//! Now Playing in the bar: several looks, and the lyrics sung along
use crate::{app::App, bar, battery::arc, extras, gfx::*, media, playing, ui::*, wave};

pub const STYLES: [(&str, &str); 7] = [("icon", "Icon"), ("cover", "Cover"), ("lines", "Two lines"), ("pill", "Capsule"), ("ring", "Ring"), ("controls", "Buttons"), ("text", "Text only")];
#[derive(Default)]
pub struct State {
    width: Option<Tween>,
    /// The line that is shown, the one before it, and how far they have changed places
    line: (String, String, Option<Tween>),
    /// The line is longer than its room and moves
    long: bool,
}
fn style(a: &App) -> &str {
    if bar::side().is_some() { "icon" } else { a.store.str("media", "bar", "icon") }
}
pub fn on(a: &App) -> bool {
    extras::is_on(a, "media")
}
pub fn sings(a: &App) -> bool {
    on(a) && bar::side().is_none() && a.store.bool("media", "words", false)
}
pub fn wants_art(a: &App) -> bool {
    on(a) && matches!(style(a), "cover" | "lines" | "ring" | "pill")
}
/// The visualizer: its look, or None
fn wave_of(a: &App) -> Option<&str> {
    Some(a.store.str("media", "wave", "off")).filter(|w| *w != "off" && bar::side().is_none())
}
pub fn waves(a: &App) -> bool {
    on(a) && wave_of(a).is_some()
}
/// Ready-made looks of the bar: style, title, visualizer, where that is, buttons, lyrics
pub const COMBOS: [(&str, [&str; 6]); 8] = [
    ("Title", ["icon", "on", "off", "after", "off", ""]),
    ("Cover and buttons", ["cover", "on", "off", "after", "all", ""]),
    ("Visualizer", ["cover", "off", "bars", "after", "off", ""]),
    ("Cover, visualizer, play", ["cover", "on", "bars", "after", "play", ""]),
    ("Title on the visualizer", ["cover", "on", "fill", "behind", "off", ""]),
    ("Karaoke", ["cover", "on", "mirror", "before", "off", "on"]),
    ("Small player", ["ring", "off", "mirror", "after", "all", ""]),
    ("Everything", ["ring", "on", "bars", "before", "all", "on"]),
];
fn combo(a: &App) -> [&str; 6] {
    let s = |k, or| a.store.str("media", k, or);
    [s("bar", "icon"), if extras::texts(a, "media") { "on" } else { "off" }, s("wave", "off"), s("waveAt", "after"), s("keys", "off"), if a.store.bool("media", "words", false) { "on" } else { "" }]
}
pub fn combo_at(a: &App) -> Option<usize> {
    let now = combo(a);
    // Where a visualizer would be says nothing while there is none.
    COMBOS.iter().position(|c| (0..6).all(|i| c.1[i] == now[i] || i == 3 && now[2] == "off"))
}
pub fn choose(a: &mut App, i: usize) {
    let c = COMBOS[i].1;
    for (k, v) in ["bar", "", "wave", "waveAt", "keys"].into_iter().zip(c).filter(|k| !k.0.is_empty()) {
        a.set("media", k, v.into());
    }
    a.set("media", "words", (c[5] == "on").into());
    extras::set_text(a, "media", c[1] == "on");
}
/// How often it has to look at the time, in milliseconds
pub fn pace(a: &App) -> Option<u64> {
    if sings(a) && playing::timed(a) {
        let moves = a.store.bool("media", "karaoke", true) || a.s.playbar.long && a.store.str("media", "long", "scroll") == "scroll";
        return Some(if moves { 70 } else { 250 });
    }
    (on(a) && matches!(style(a), "pill" | "ring")).then_some(1000)
}
/// What is drawn
pub struct Song {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// How far the song is, 0..1
    pub at: f32,
    /// The line and how much of it is sung
    pub line: Option<(String, f32)>,
}
pub fn sample() -> Song {
    Song { title: "Yellow".into(), artist: "Coldplay".into(), playing: true, at: 0.4, line: Some(("Look at the stars, look how they shine for you".into(), 0.45)) }
}
fn song(a: &App) -> Option<Song> {
    let p = media::active(a)?;
    Some(Song {
        title: p.title.clone(), artist: p.artist.clone(), playing: p.playing,
        at: if p.length > 0 { media::position(a) as f32 / (p.length / 1000).max(1) as f32 } else { 0. },
        line: if sings(a) && p.playing { playing::sung(a) } else { None },
    })
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let Some(s) = song(a) else { return right };
    let w = draw(a, ui, &s, right, false);
    right - w
}
/// Draws it with its right edge at `right`; returns the width. `still`: only a picture, for the settings
pub fn draw(a: &mut App, ui: &mut Ui, s: &Song, right: f32, still: bool) -> f32 {
    let (h, th) = (bar::height(), ui.th);
    let style = style(a).to_string();
    let words = a.store.bool("media", "words", false);
    let line = s.line.as_ref().filter(|_| words);
    let most = a.store.num("media", "width", a.store.num("extras", "width", 200.)) as f32;
    let two = style == "lines";
    let plain = if s.artist.is_empty() || two { s.title.clone() } else { format!("{} – {}", s.title, s.artist) };
    let text = match line {
        Some(l) => l.0.clone(),
        None if extras::hidden(a, "media") => String::new(),
        None => plain,
    };
    let small = if two { if line.is_some() { s.title.clone() } else { s.artist.clone() } } else { String::new() };
    let mut f = font(if two { 12. } else { 13. }).medium();
    if line.is_some() && a.store.bool("media", "bold", false) {
        f = f.bold();
    }
    let sf = font(10.);
    let mut full = if text.is_empty() { 0. } else { ui.width(&text, f) };
    let long = a.store.str("media", "long", "scroll").to_string();
    if line.is_some() && long == "shrink" && full > most {
        // Smaller letters, but never too small to read
        f.size *= (most / full).max(0.72);
        full = ui.width(&text, f);
    }
    let own = full.max(if small.is_empty() { 0. } else { ui.width(&small, sf) }).min(most);
    let fixed = line.is_some() && a.store.str("media", "fit", "adapt") == "fixed";
    let target = if fixed { most } else { own };
    let tw = if still || ui.c.mute && a.s.playbar.width.is_none() { target } else {
        let t = a.s.playbar.width.get_or_insert(Tween::still(target));
        t.go(target, 260, Ease::Out);
        let t = *t;
        ui.tween(&t)
    };
    let z = (h - 10.).min(22.);
    let lead = match style.as_str() { "text" => 0., "controls" => 66., "icon" => 17., _ => z };
    let gap = if tw > 0. && lead > 0. { 6. } else { 0. };
    let pad = if style == "pill" { 9. } else { 7. };
    // What comes with it: the visualizer, and buttons at the end
    let wave = wave_of(a).map(String::from);
    let place = a.store.str("media", "waveAt", "after").to_string();
    let behind = place == "behind" && tw > 0.;
    let ww = if wave.is_some() && !behind { a.store.num("media", "waveWidth", 44.) as f32 } else { 0. };
    let wg = if ww > 0. { 7. } else { 0. };
    let kw = match a.store.str("media", "keys", "off") { _ if style == "controls" => 0., "all" => 66., "play" => 24., _ => 0. };
    let first = if place == "before" { ww + wg } else { 0. };
    let w = 2. * pad + lead + gap + tw + ww + wg + if kw > 0. { kw + 4. } else { 0. };
    let x = right - w;
    let (out, open) = (ui.out.clone(), a.popup() == playing::NAME);
    if !still {
        bar::button(ui, x, w, open, move |a, n| if n == 1 { playing::toggle(a, &out, Some(x)) } else { media::play_pause(a) });
        ui.scroll(r(x, 0., w, h), extras::song_wheel);
    }
    let color = crate::skins::tone(&th, a.store.str("media", "color", "text")).unwrap_or(th.ink);
    let cy = h / 2.;
    let at = r(x + pad, ((h - lead.min(z)) / 2.).round(), z, z);
    match style.as_str() {
        "icon" => ui.glyph(r(x + pad, 0., 17., h), if s.playing { "music_note" } else { "pause" }, 17., color),
        "cover" | "lines" => playing::cover(a, ui, at, 5.),
        "pill" => {
            let b = r(x + 1., cy - 12., w - 2., 24.);
            ui.c.rect(b, 12., th.ink.a(0.14));
            ui.set_clip(Some((r(b.x, b.y, b.w * s.at.clamp(0., 1.), b.h), 0.)));
            ui.c.rect(b, 12., color.a(0.22));
            ui.set_clip(None);
            playing::cover(a, ui, r(at.x - 2., cy - 9., 18., 18.), 9.);
        }
        "ring" => {
            playing::cover(a, ui, at.inset(3.), z);
            for (k, c) in [(1., color.a(0.25)), (s.at.clamp(0.01, 1.), color)] {
                if let Some(p) = arc(at.cx(), at.cy(), z / 2. - 1., k) { ui.c.stroke(&p, 2., c) }
            }
        }
        "controls" => keys(ui, x + pad, true, s.playing, color, still),
        _ => {}
    }
    if kw > 0. {
        keys(ui, right - pad - kw + 2., kw > 30., s.playing, color, still);
    }
    if let Some(k) = wave {
        let c = crate::skins::tone(&th, a.store.str("media", "waveColor", "accent")).unwrap_or(th.primary);
        let high = (h - 14.).min(20.);
        let at = x + pad + lead + if place == "before" { if lead > 0. { 7. } else { 0. } } else { gap + tw + wg };
        let b = if behind { r(x + pad + lead + gap, 3., tw, h - 6.) } else { r(at, cy - high / 2., ww, high) };
        wave::draw(a, ui, b, &k, if behind { c.a(0.4) } else { c }, still);
    }
    if tw <= 0. {
        return w;
    }
    let b = r(x + pad + lead + gap + first, if two { cy - 13. } else { 0. }, tw, if two { 14. } else { h });
    if two {
        ui.text(r(b.x, cy + 1., tw + 1., 12.), &small, sf.color(th.ink.a(0.65)), Al::Left);
    }
    let Some((_, k)) = line else {
        a.s.playbar.long = false;
        ui.text(r(b.x, b.y, tw + 1., b.h), &text, f.color(color), Al::Left);
        return w;
    };
    let sings = a.store.bool("media", "karaoke", true);
    let sung = full * k;
    if still {
        sing(ui, b, &text, f, color, sings.then_some(sung), shift(sung, full, most, &long), 1., 0.);
        return w;
    }
    // A new line pushes the old one out.
    let l = &mut a.s.playbar.line;
    if l.0 != text && !ui.c.mute {
        *l = (text.clone(), std::mem::take(&mut l.0), Some(Tween::new(0., 1., 260, Ease::Out)));
    }
    let (old, turn) = (l.1.clone(), l.2.unwrap_or(Tween::still(1.)));
    a.s.playbar.long = full > most + 1.;
    let t = ui.tween(&turn);
    if t < 1. {
        let ow = ui.width(&old, f);
        sing(ui, b, &old, f, color, None, shift(ow, ow, most, &long), 1. - t, -t * 9.);
    }
    sing(ui, b, &text, f, color, sings.then_some(sung), shift(sung, full, most, &long), t, (1. - t) * 9.);
    w
}
/// Back, play and next, or play alone
fn keys(ui: &mut Ui, x: f32, all: bool, playing: bool, color: Col, still: bool) {
    let keys: [(&str, fn(&mut App)); 3] = [("fast_rewind", media::previous), (if playing { "pause" } else { "play_arrow" }, media::play_pause), ("fast_forward", media::next)];
    for (n, (icon, act)) in keys.into_iter().filter(|k| all || k.0.starts_with('p')).enumerate() {
        let b = r(x + 22. * n as f32, 0., 22., bar::height());
        let over = !still && ui.click(b, act);
        ui.glyph_filled(b, icon, if icon.starts_with('p') { 20. } else { 16. }, color.a(if over { 1. } else { 0.85 }));
    }
}
/// How far a long line has moved, so that the part being sung is in the middle
fn shift(sung: f32, full: f32, room: f32, long: &str) -> f32 {
    if long == "cut" { 0. } else { (sung - room / 2.).clamp(0., (full - room).max(0.)) }
}
/// One line, bright as far as `sung`
fn sing(ui: &mut Ui, b: R, text: &str, f: Font, c: Col, sung: Option<f32>, shift: f32, k: f32, dy: f32) {
    // Moved lines get room to their end; others are cut with "…".
    let width = if shift > 0. || sung.is_some() { 4000. } else { b.w + 1. };
    let t = r(b.x - shift, b.y + dy, width, b.h);
    ui.set_clip(Some((r(b.x, 0., b.w, ui.h), 0.)));
    ui.text(t, text, f.color(c.a(k * if sung.is_some() { 0.45 } else { 1. })), Al::Left);
    if let Some(s) = sung.map(|s| (s - shift).clamp(0., b.w)).filter(|s| *s > 0.) {
        ui.set_clip(Some((r(b.x, 0., s, ui.h), 0.)));
        ui.text(t, text, f.color(c.a(k)), Al::Left);
    }
    ui.set_clip(None);
}
/// The same on a piece of bar, for the settings
pub fn preview(a: &mut App, ui: &mut Ui, b: R) {
    let (s, h) = (ui.c.s, bar::height());
    let Some(mut p) = tiny_skia::Pixmap::new((b.w * s) as u32, (h * s) as u32) else { return };
    let song = sample();
    ui.c.mute = true;
    let w = draw(a, ui, &song, 0., true);
    ui.c.mute = false;
    let mut sub = ui.part(p.as_mut(), s, b.w, h);
    draw(a, &mut sub, &song, ((b.w + w) / 2.).min(b.w), true);
    drop(sub);
    ui.c.image(&p, r(b.x, b.cy() - h / 2., p.width() as f32 / s, p.height() as f32 / s), 0., 1.);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn combos_differ() {
        for (i, c) in COMBOS.iter().enumerate() {
            assert!(STYLES.iter().any(|s| s.0 == c.1[0]) && wave::STYLES.iter().any(|s| s.0 == c.1[2]), "{}", c.0);
            assert!(!COMBOS[..i].iter().any(|o| o.1 == c.1), "{}", c.0);
        }
    }
    #[test]
    fn long_lines_follow() {
        assert_eq!([0., 100., 200., 300.].map(|s| shift(s, 300., 200., "scroll")), [0., 0., 100., 100.]);
        assert_eq!((shift(50., 90., 200., "scroll"), shift(300., 300., 200., "cut")), (0., 0.));
    }
}
