//! Now Playing: cover, controls and lyrics of what plays, in a popup on the bar.
//! Lyrics come from the player, from an .lrc file beside the music, or from lrclib.net.
use crate::{app::{App, Spec, output}, bar, battery::arc, gfx::*, ipc::shell, media::{self, Player}, panel, playbar, ui::*, wave};
use serde_json::Value;
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym as K};
use std::time::Instant;

pub const NAME: &str = "playing";
const W: f32 = 340.;
const PAD: f32 = 26.;
const COVER: f32 = 104.;
const WORDS: f32 = 216.;

/// Layouts of the popup
pub const STYLES: [(&str, &str); 9] = [("card", "Card"), ("side", "Side by side"), ("wide", "Banner"), ("wave", "Visualizer"), ("poster", "Poster"), ("glow", "Glow"), ("disc", "Record"), ("lyrics", "Lyrics"), ("compact", "Compact")];
fn style(a: &App) -> &'static str {
    let own = a.store.str("media", "style", "theme");
    STYLES.iter().find(|s| s.0 == own).map_or(match a.theme.style { "android17" | "material" | "chromeos" => "glow", "ipados" => "poster", _ => "card" }, |s| s.0)
}
fn width(look: &str) -> f32 {
    match look { "side" => 600., "wide" => 480., _ => W }
}
/// The visualizer of the popup shows.
pub fn waves(a: &App) -> bool {
    a.popup() == NAME && style(a) == "wave"
}
/// A line and when it is sung, in milliseconds
type Line = (Option<i64>, String);
#[derive(Default)]
pub struct State {
    timer: Option<RegistrationToken>,
    ticks: u32,
    /// Second and line that are on screen
    shown: (i64, Option<usize>),
    lines: Vec<Line>,
    /// Track the lines belong to
    of: String,
    looking: bool,
    /// How far the lines are scrolled, and when that was done by hand
    at: Option<Tween>,
    hand: Option<Instant>,
    /// Where the handle is held, 0..1
    seek: Option<f32>,
    /// At the right (or left) side of the screen instead of on the bar
    side: Option<bool>,
}

/// `x`: where it hangs on the bar; without one at its right end
pub fn toggle(a: &mut App, out: &str, x: Option<f32>) {
    if a.popup() == NAME {
        return a.close_popup();
    }
    let out = if out.is_empty() { a.focused_output() } else { out.into() };
    let w = width(style(a));
    let most = a.out(&out).w as f32 - w - 8.;
    let (anchor, margin) = bar::hang(x.unwrap_or(most).min(most).max(8.), 6., PAD);
    a.s.playing.side = panel::place(a, "media");
    let (spec, dim) = match a.s.playing.side {
        Some(s) => (panel::spec(a, "media", s, NAME, &out, view), panel::dim(a, "media")),
        None => (Spec { size: ((w + 2. * PAD) as u32, 200), anchor, margin, fade: 110, ..Spec::layer(NAME, &out, view) }, 0.),
    };
    a.open_popup(spec.keys(key), dim, Some(|a| {
        a.after(0, changed);
        a.redraw("bar");
    }));
    a.s.playing.hand = None;
    a.s.playing.at = None;
    changed(a);
    a.redraw("bar");
}
fn key(a: &mut App, _: u32, k: &Key) {
    match k.sym {
        K::Escape => a.close_popup(),
        K::space => media::play_pause(a),
        K::Right => media::next(a),
        K::Left => media::previous(a),
        _ => {}
    }
}
/// The player told something new
pub fn changed(a: &mut App) {
    let mut t = a.s.playing.timer.take();
    a.cancel(&mut t);
    a.redraw("bar");
    wave::update(a);
    let popup = a.popup() == NAME;
    if popup || playbar::wants_art(a) {
        media::want_art(a);
    }
    if popup || playbar::sings(a) {
        want_words(a);
    }
    if live(a) {
        media::read_position(a);
        tick(a);
    }
    a.redraw(NAME);
}
/// Something shows how far the song is.
pub fn live(a: &App) -> bool {
    pace(a).is_some()
}
fn pace(a: &App) -> Option<u64> {
    let popup = (a.popup() == NAME).then_some(250);
    [popup, playbar::pace(a)].into_iter().flatten().min()
}
pub fn timed(a: &App) -> bool {
    a.s.playing.lines.first().is_some_and(|l| l.0.is_some())
}
/// The line that is sung now and how much of it, 0..1; None between them
pub fn sung(a: &App) -> Option<(String, f32)> {
    part(&a.s.playing.lines, media::position(a))
}
fn part(l: &[Line], ms: i64) -> Option<(String, f32)> {
    let i = line_at(l, ms)?;
    let (from, text) = (l[i].0?, &l[i].1);
    if text.is_empty() {
        return None;
    }
    let next = l.get(i + 1).and_then(|n| n.0).unwrap_or(from + 5000);
    // Files only say when a line begins. A pause after it is not sung.
    let long = (next - from).min(1200 + text.chars().count() as i64 * 110).max(1);
    Some((text.clone(), ((ms + 150 - from) as f32 / (long as f32 * 0.95)).clamp(0., 1.)))
}
/// Looks at the time while it plays; the popup is drawn only when another second or line has come
fn tick(a: &mut App) {
    let Some(pace) = pace(a).filter(|_| media::active(a).is_some_and(|p| p.playing)) else { return };
    let ms = media::position(a);
    let s = &mut a.s.playing;
    s.ticks += 1;
    let now = (ms / 1000, line_at(&s.lines, ms));
    let again = s.ticks % (3000 / pace) as u32 == 0;
    let line = s.shown.1 != now.1;
    if s.shown != now {
        s.shown = now;
        a.redraw(NAME);
    }
    // While a line is being sung the bar moves with it, and rests in the pauses.
    if line || pace == 1000 || pace < 250 && part(&a.s.playing.lines, ms - 200).is_some_and(|p| p.1 < 1.) {
        a.redraw("bar");
    }
    if again {
        media::read_position(a);
    }
    a.s.playing.timer = Some(a.after(pace, tick));
}
fn line_at(l: &[Line], ms: i64) -> Option<usize> {
    l.iter().rposition(|l| l.0.is_some_and(|t| t <= ms + 150))
}

// ---- lyrics
fn want_words(a: &mut App) {
    let Some(p) = media::active(a).cloned() else { return };
    let online = a.store.bool("media", "lyrics", true);
    let of = format!("{online}\n{}\n{}\n{}", p.title, p.artist, p.length / 1_000_000);
    if a.s.playing.of == of {
        return;
    }
    let s = &mut a.s.playing;
    (s.of, s.looking, s.at, s.hand) = (of.clone(), true, None, None);
    s.lines.clear();
    a.bg(move || find(&p, online), move |a, l| if a.s.playing.of == of {
        (a.s.playing.lines, a.s.playing.looking) = (l, false);
        a.redraw("bar");
        // The bar may have lines to follow now.
        changed(a);
    });
}
fn find(p: &Player, online: bool) -> Vec<Line> {
    if !p.words.trim().is_empty() {
        return lines(&p.words);
    }
    if let Some(t) = p.url.strip_prefix("file://").and_then(|f| std::fs::read_to_string(std::path::PathBuf::from(media::plain(f)).with_extension("lrc")).ok()) {
        return lines(&t);
    }
    let (title, artist) = names(&p.title, &p.artist);
    if !online || title.is_empty() || artist.is_empty() {
        return vec![];
    }
    let (t, n) = (format!("track_name={title}"), format!("artist_name={artist}"));
    let text = output(&["curl", "-sf", "--max-time", "12", "--max-filesize", "4000000", "--get", "https://lrclib.net/api/search", "--data-urlencode", &t, "--data-urlencode", &n]).0;
    choose(&serde_json::from_str(&text).unwrap_or_default(), p.length as f64 / 1e6)
}
/// Title and artist without what video sites add to them
fn names(title: &str, artist: &str) -> (String, String) {
    let mut t = String::new();
    let mut deep = 0;
    for c in title.chars() {
        match c {
            '(' | '[' => deep += 1,
            ')' | ']' => deep = (deep - 1).max(0),
            _ if deep == 0 => t.push(c),
            _ => {}
        }
    }
    let t = if t.trim().is_empty() { title.trim() } else { t.trim() };
    let who = artist.trim_end_matches(" - Topic").trim_end_matches("VEVO").trim();
    // "Artist - Title" by a channel with any name
    match t.split_once(" - ") {
        Some((a, b)) => (b.trim().into(), a.trim().into()),
        None => (t.into(), who.into()),
    }
}
/// Timed lines only from a recording of the same length; others would run ahead or behind.
fn choose(found: &Value, length: f64) -> Vec<Line> {
    let l = found.as_array().map_or(&[][..], |l| l);
    let off = |v: &Value| (v["duration"].as_f64().unwrap_or(0.) - length).abs();
    let timed = l.iter().filter(|v| v["syncedLyrics"].is_string() && off(v) <= 3.).min_by(|a, b| off(a).total_cmp(&off(b)));
    let text = timed.and_then(|v| v["syncedLyrics"].as_str()).or_else(|| l.iter().find_map(|v| v["plainLyrics"].as_str()));
    text.map_or(vec![], lines)
}
/// Without the times some files have before each word, "<01:02.50>"
fn untimed(s: &str) -> String {
    let mut parts = s.split('<');
    let mut t = parts.next().unwrap_or("").to_string();
    for p in parts {
        match p.split_once('>') {
            Some((n, rest)) if n.chars().all(|c| c.is_ascii_digit() || matches!(c, ':' | '.')) => t += rest,
            _ => { t.push('<'); t += p; }
        }
    }
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// LRC, "[01:02.50]words", or plain text
fn lines(text: &str) -> Vec<Line> {
    let mut v: Vec<Line> = vec![];
    for l in text.lines() {
        let (mut rest, mut times, mut tag) = (l.trim(), vec![], false);
        while let Some((t, r)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            let time = t.split_once(':').and_then(|(m, s)| Some(m.parse::<i64>().ok()? * 60_000 + (s.parse::<f64>().ok()? * 1000.) as i64));
            match time {
                Some(t) => times.push(t),
                // "[ar:Somebody]"; anything else belongs to the words, as "[Chorus]" does
                None if t.contains(':') => tag = true,
                None => break,
            }
            rest = r.trim_start();
        }
        if times.is_empty() && !tag {
            v.push((None, rest.into()));
        }
        let rest = untimed(rest);
        v.extend(times.into_iter().map(|t| (Some(t), rest.clone())));
    }
    if v.iter().any(|l| l.0.is_some()) {
        v.retain(|l| l.0.is_some());
        v.sort_by_key(|l| l.0);
    }
    v
}

// ---- drawing
fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
/// The picture of what plays, or a note
pub fn cover(a: &App, ui: &mut Ui, b: R, radius: f32) {
    let ink = ui.th.ink;
    let small = b.w * ui.c.s <= 70.;
    match if small { &a.s.media.small } else { &a.s.media.art } {
        Some(i) => ui.c.image(i, b, radius, 1.),
        None => {
            ui.c.rect(b, radius, ink.a(0.12));
            ui.glyph(b, "music_note", b.w * 0.5, ink.a(0.5));
        }
    }
}
/// The cover as a soft ground of its colours, dark enough for white text
pub fn glow(a: &mut App, ui: &mut Ui, b: R, radius: f32) {
    if let Some(i) = &a.s.media.art {
        let mut p = tiny_skia::Pixmap::new(6, 6).unwrap();
        let d = i.data();
        let (w, h) = (i.width() as usize, i.height() as usize);
        for (n, o) in p.data_mut().chunks_exact_mut(4).enumerate() {
            let (cx, cy) = (n % 6, n / 6);
            let (mut sum, mut count) = ([0u32; 4], 0);
            for y in (cy * h / 6..(cy + 1) * h / 6).step_by(4) {
                for x in (cx * w / 6..(cx + 1) * w / 6).step_by(4) {
                    let q = (y * w + x) * 4;
                    (0..4).for_each(|k| sum[k] += d[q + k] as u32);
                    count += 1;
                }
            }
            (0..4).for_each(|k| o[k] = (sum[k] / count.max(1)) as u8);
        }
        ui.c.image(&p, b, radius, 1.);
    } else {
        let c = ui.th.primary;
        ui.c.gradient(b, radius, c.mix(Col::BLACK, 0.2), c.mix(Col::BLACK, 0.6));
    }
    ui.c.rect(b, radius, Col::BLACK.a(0.42));
    let th = &mut ui.th;
    (th.ink, th.primary, th.on, th.card, th.light) = (Col::WHITE, Col::WHITE, Col::BLACK, Col::WHITE.a(0.08), false);
}
fn view(a: &mut App, ui: &mut Ui) {
    let old = ui.th;
    let p = media::active(a).cloned();
    let some = !a.s.playing.lines.is_empty();
    let side = a.s.playing.side;
    // A panel at the side is high and narrow.
    let look = match style(a) { "side" | "wide" | "compact" if side.is_some() => "poster", l => l };
    // Height of the cover part and of the lyrics
    let (mut top, mut lyrics) = match look { "poster" => (220. + 58., 150.), "disc" => (190. + 58., 130.), "lyrics" => (48. + 14., 330.), "compact" => (56. + 12., 0.), "wave" => (56. + 14. + 96. + 12., 0.), _ => (COVER + 14., WORDS) };
    let mut z = match look { "disc" => 190., "poster" => 220., _ => 0. };
    let (b, round) = if let Some(s) = side {
        let (b, round) = panel::frame(a, ui, "media", s);
        if z > 0. {
            z = (b.w - 32.).min(b.h * 0.4);
            top = z + 58.;
        }
        lyrics = (b.h - 32. - top - 34. - 46.).max(0.);
        (b, round)
    } else {
        let tail = if lyrics == 0. { 0. } else if some { lyrics + 14. } else { 40. };
        let h = match look {
            _ if p.is_none() => 96.,
            "side" => 220. + 58. + 34. + 46. + 16.,
            "wide" => 132. + 32.,
            "compact" => 16. + top + 44.,
            _ => 16. + top + 34. + 46. + tail,
        };
        let w = width(look);
        ui.resize(w + 2. * PAD, h + 2. * PAD);
        let b = r(PAD, PAD, w, h);
        ui.input_only(vec![b]);
        ui.panel(b, 24.);
        (b, 24.)
    };
    let Some(p) = p else {
        let (th, y) = (ui.th, b.y + if side.is_some() { b.h / 2. - 48. } else { 0. });
        ui.glyph(r(b.x, y + 16., b.w, 34.), "music_note", 28., th.ink.a(0.4));
        ui.text(r(b.x, y + 54., b.w, 20.), "Nothing is playing", font(13.).color(th.dim()), Al::Center);
        ui.th = old;
        return;
    };
    if look == "glow" {
        glow(a, ui, b, round);
    }
    let th = ui.th;
    let (x, mut y, full) = (b.x + 16., b.y + 16., b.w - 32.);
    let title = if p.title.is_empty() { "Unknown title" } else { &p.title };
    let settings = |ui: &mut Ui, x: f32, y: f32| ui.icon_button(r(x, y, 28., 28.), "settings", 16., true, |a| {
        a.close_popup();
        shell(a, &["settings", "open", "media"]);
    });
    if look == "wide" {
        cover(a, ui, r(x, y, 132., 132.), 14.);
        let (tx, tw) = (x + 148., full - 148.);
        ui.text(r(tx, y + 2., tw - 34., 22.), title, font(16.).bold(), Al::Left);
        ui.text(r(tx, y + 25., tw - 34., 17.), &p.artist, font(13.).color(th.dim()), Al::Left);
        settings(ui, tx + tw - 28., y);
        progress(a, ui, &p, tx, y + 54., tw);
        buttons(ui, &p, tx + tw / 2., y + 94., 38.);
        ui.th = old;
        return;
    }
    // Two columns: what plays, and its words
    let wide = if look == "side" { 220. } else { full };
    match look {
        "poster" | "disc" | "side" => {
            let z = if look == "side" { 220. } else { z };
            top = z + 58.;
            let c = r(x + (wide - z) / 2., y, z, z);
            if look == "disc" {
                ui.c.rect(c, z / 2., Col::hex(0x141416));
                for i in 1..6 {
                    ui.c.border(c.inset(8. + 6. * i as f32), z, 1., Col::WHITE.a(0.07));
                }
                cover(a, ui, c.inset(z * 0.24), z);
                ui.c.rect(c.mid(12., 12.), 6., Col::hex(0x141416));
                let v = if p.length > 0 { media::position(a) as f32 / (p.length / 1000).max(1) as f32 } else { 0. };
                if let Some(q) = arc(c.cx(), c.cy(), z / 2. - 4., v.clamp(0.005, 1.)) { ui.c.stroke(&q, 4., th.primary) }
            } else {
                cover(a, ui, c, 16.);
            }
            ui.text(r(x, y + z + 12., wide, 21.), title, font(16.).bold(), Al::Center);
            ui.text(r(x, y + z + 33., wide, 17.), &p.artist, font(13.).color(th.dim()), Al::Center);
        }
        "lyrics" | "compact" | "wave" => {
            let z = if look == "lyrics" { 48. } else { 56. };
            cover(a, ui, r(x, y, z, z), 10.);
            let keys = if look == "compact" { 102. } else { 0. };
            let (tx, tw) = (x + z + 12., wide - z - 12. - keys);
            let ty = y + (z - 36.) / 2.;
            ui.text(r(tx, ty, tw, 19.), title, font(14.).bold(), Al::Left);
            ui.text(r(tx, ty + 19., tw, 17.), &p.artist, font(12.).color(th.dim()), Al::Left);
            if keys > 0. {
                buttons(ui, &p, x + wide - 50., y + 10., 32.);
            }
            if look == "wave" {
                let kind = match a.store.str("media", "wave", "off") { "off" => "bars", k => k }.to_string();
                let c = crate::skins::tone(&th, a.store.str("media", "waveColor", "accent")).unwrap_or(th.primary);
                wave::draw(a, ui, r(x, y + z + 14., wide, 96.), &kind, c, false);
            }
        }
        _ => {
            cover(a, ui, r(x, y, COVER, COVER), 12.);
            let (tx, tw) = (x + COVER + 14., wide - COVER - 14.);
            let big = font(15.).bold();
            let th2 = ui.height(title, big, tw, 2);
            let rows = [&p.artist, &p.album].into_iter().filter(|s| !s.is_empty()).count() as f32;
            let mut ty = y + ((COVER - th2 - rows * 18. - 22.) / 2.).max(0.);
            ty += ui.para(tx, ty, tw, title, big, 2, Al::Left) + 3.;
            for (s, f) in [(&p.artist, font(13.)), (&p.album, font(12.).color(th.dim()))] {
                if !s.is_empty() {
                    ui.text(r(tx, ty, tw, 17.), s, f, Al::Left);
                    ty += 18.;
                }
            }
            ui.text(r(tx, ty + 2., tw, 15.), &p.app, font(11.).color(th.ink.a(0.45)), Al::Left);
        }
    }
    y += top;
    progress(a, ui, &p, x, y, wide);
    if look != "compact" {
        y += 34.;
        buttons(ui, &p, x + wide / 2., y, 38.);
        settings(ui, x + wide - 28., y + 4.);
        y += 46.;
        let (area, size) = if look == "side" { (r(x + wide + 16., b.y + 16., full - wide - 16., b.h - 32.), 17.) } else { (r(x, y, full, lyrics), if look == "lyrics" { 19. } else if side.is_some() { 16. } else { 14. }) };
        if some && area.h > 60. {
            words(a, ui, area, size);
        } else if area.h > 0. {
            let s = if a.s.playing.looking { "Looking for lyrics…" } else { "No lyrics found" };
            let y = if look == "side" { area.cy() - 12. } else { y };
            ui.text(r(area.x, y, area.w, 24.), s, font(12.).color(th.dim()), Al::Center);
        }
    }
    ui.th = old;
}
/// Where the song is, with both times below
fn progress(a: &mut App, ui: &mut Ui, p: &Player, x: f32, y: f32, w: f32) {
    let th = ui.th;
    let (at, all) = (media::position(a), p.length / 1000);
    let bar = r(x, y, w, 16.);
    let held = a.s.playing.seek;
    let v = held.unwrap_or(if all > 0 { at as f32 / all as f32 } else { 0. }).clamp(0., 1.);
    if p.can_seek && all > 0 {
        let knob = ui.slider_look(bar, v);
        ui.slide_area(bar, v, knob, move |a, k, done| {
            a.s.playing.seek = (!done).then_some(k);
            if done {
                media::seek(a, (k as f64 * all as f64) as i64);
            }
            a.redraw(NAME);
        });
        // A turn of the wheel would jump around in the song.
        ui.hits.pop();
    } else {
        ui.progress(r(x, y + 6., w, 5.), v, th.primary);
    }
    let small = font(11.).color(th.dim());
    ui.text(r(x, y + 17., 80., 14.), &clock(held.map_or(at, |k| (k as f64 * all as f64) as i64)), small, Al::Left);
    if all > 0 {
        ui.text(r(x + w - 80., y + 17., 80., 14.), &clock(all), small, Al::Right);
    }
}
/// Back, play and next around `mid`, `step` apart
fn buttons(ui: &mut Ui, p: &Player, mid: f32, y: f32, step: f32) {
    let z = step.min(36.);
    ui.icon_button(r(mid - step - z / 2., y + 18. - z / 2., z, z), "fast_rewind", z * 0.67, p.can_previous || p.can_seek, media::previous);
    ui.icon_button(r(mid - step / 2. - 1., y + 17. - step / 2., step + 2., step + 2.), if p.playing { "pause" } else { "play_arrow" }, step * 0.84, true, media::play_pause);
    ui.icon_button(r(mid + step - z / 2., y + 18. - z / 2., z, z), "fast_forward", z * 0.67, p.can_next, media::next);
}
/// The layouts in small, for the settings
pub fn miniature(ui: &mut Ui, b: R, id: &str) {
    let th = ui.th;
    let (ink, dim) = (th.ink.a(0.75), th.ink.a(0.3));
    let p = b.inset(6.);
    ui.c.rect(p, 7., th.ink.a(0.08));
    let line = |ui: &mut Ui, x: f32, y: f32, w: f32, c: Col| ui.c.rect(r(x, y, w, 3.), 1.5, c);
    let art = |ui: &mut Ui, q: R, round: f32| ui.c.gradient(q, round, Col::hex(0xf7a8c4), Col::hex(0x5b6ee1));
    let (x, y, w) = (p.x + 7., p.y + 7., p.w - 14.);
    match id {
        "poster" => { art(ui, r(p.cx() - 14., y, 28., 28.), 4.); line(ui, p.cx() - 16., y + 32., 32., ink); line(ui, x, y + 38., w, dim); }
        "disc" => {
            let c = r(p.cx() - 15., y - 1., 30., 30.);
            ui.c.rect(c, 15., Col::hex(0x141416));
            art(ui, c.inset(8.), 7.);
            line(ui, p.cx() - 16., y + 32., 32., ink);
            line(ui, x, y + 38., w, dim);
        }
        "side" => { art(ui, r(x, y, 26., 26.), 4.); line(ui, x, y + 31., 26., ink); line(ui, x, y + 38., 26., dim); for (i, k) in [0.8, 1., 0.6, 0.9].into_iter().enumerate() { line(ui, x + 34., y + 4. + 10. * i as f32, (w - 34.) * k, if i == 1 { ink } else { dim }) } }
        "wide" => { let c = p.cy() - 13.; art(ui, r(x, c, 26., 26.), 4.); line(ui, x + 32., c + 2., w - 36., ink); line(ui, x + 32., c + 9., w - 46., dim); line(ui, x + 32., c + 21., w - 32., dim); }
        "wave" => { art(ui, r(x, y, 10., 10.), 2.); line(ui, x + 15., y + 4., 26., ink); for (i, k) in [8., 16., 22., 12., 18., 24., 14., 9., 17., 11.].into_iter().enumerate() { ui.c.rect(r(x + i as f32 * w / 10., y + 40. - k, w / 10. - 2., k), 1.5, th.primary) } }
        "lyrics" => { art(ui, r(x, y, 9., 9.), 2.); line(ui, x + 13., y + 3., 24., dim); for (i, k) in [0.7, 0.9, 0.5].into_iter().enumerate() { ui.c.rect(r(x, y + 15. + 9. * i as f32, w * k, 5.), 2.5, if i == 1 { ink } else { dim }) } }
        "compact" => { art(ui, r(x, p.cy() - 9., 14., 14.), 3.); line(ui, x + 19., p.cy() - 7., 22., ink); line(ui, x + 19., p.cy() - 1., 15., dim); line(ui, x, p.cy() + 10., w, dim); }
        _ => {
            if id == "glow" {
                art(ui, p, 7.);
                ui.c.rect(p, 7., Col::BLACK.a(0.35));
            }
            let (ink, dim) = if id == "glow" { (Col::WHITE, Col::WHITE.a(0.5)) } else { (ink, dim) };
            art(ui, r(x, y, 20., 20.), 4.);
            line(ui, x + 26., y + 5., w - 30., ink);
            line(ui, x + 26., y + 12., w - 40., dim);
            line(ui, x, y + 26., w, dim);
            line(ui, x, y + 34., w * 0.7, dim);
        }
    }
}
fn words(a: &mut App, ui: &mut Ui, b: R, size: f32) {
    let th = ui.th;
    ui.card(b, 14.);
    let area = b.inset(8.);
    let f = if size > 16. { font(size).bold() } else { font(size).semi() };
    let lines = std::mem::take(&mut a.s.playing.lines);
    let now = line_at(&lines, media::position(a));
    let hs: Vec<f32> = lines.iter().map(|l| if l.1.is_empty() { 12. } else { ui.height(&l.1, f, area.w - 12., 0) + 8. }).collect();
    let most = (hs.iter().sum::<f32>() - area.h).max(0.);
    // The line being sung stays in the middle, unless someone reads elsewhere.
    let free = a.s.playing.hand.is_some_and(|t| t.elapsed().as_secs() < 5);
    let mut at = a.s.playing.at.unwrap_or(Tween::still(0.));
    if let (Some(i), false) = (now, free) {
        at.go((hs[..i].iter().sum::<f32>() + hs[i] / 2. - area.h / 2.).clamp(0., most), 350, Ease::Out);
    }
    a.s.playing.at = Some(at);
    let from = ui.tween(&at);
    ui.list(b, move |a, dy| {
        a.s.playing.at = Some(Tween::still((from + dy).clamp(0., most)));
        a.s.playing.hand = Some(Instant::now());
        a.redraw(NAME);
    });
    ui.set_clip(Some((area, 6.)));
    let mut y = area.y - from;
    for (i, ((t, s), h)) in lines.iter().zip(hs).enumerate() {
        let k = r(area.x, y, area.w, h);
        y += h;
        if k.bottom() < area.y || k.y > area.bottom() || s.is_empty() {
            continue;
        }
        let mut c = th.ink.a(if t.is_none() { 0.85 } else if now == Some(i) { 1. } else { 0.42 });
        if let Some(t) = *t {
            let go = move |a: &mut App| { a.s.playing.hand = None; media::seek(a, t) };
            if ui.click(k, go) && now != Some(i) {
                c = th.ink.a(0.7);
            }
        }
        ui.para(k.x + 6., k.y + 4., k.w - 12., s, f.color(c), 0, Al::Left);
    }
    ui.set_clip(None);
    a.s.playing.lines = lines;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lrc() {
        let l = lines("[ar:Me]\n[00:12.50]two\n[00:01.00][01:00.00]one\n");
        assert_eq!(l, [(Some(1000), "one".into()), (Some(12500), "two".into()), (Some(60000), "one".into())]);
        assert_eq!([0, 1000, 13000].map(|t| line_at(&l, t)), [None, Some(0), Some(1)]);
        assert_eq!(lines("[Chorus]\nla"), [(None, "[Chorus]".into()), (None, "la".into())]);
    }
    #[test]
    fn singing() {
        let l = lines("[00:01.00]<00:01.00>la <00:01.50>la <3\n[00:03.00]\n[00:10.00]end");
        assert_eq!(l[0].1, "la la <3");
        let k = part(&l, 1850).unwrap();
        assert!(k.0 == "la la <3" && k.1 > 0.4 && k.1 < 0.6, "{k:?}");
        assert!(part(&l, 500).is_none() && part(&l, 5000).is_none() && part(&l, 20000).unwrap().1 == 1.);
    }
    #[test]
    fn who() {
        let n = |t, a| { let (t, a) = names(t, a); format!("{t}/{a}") };
        assert_eq!([n("Yellow", "Coldplay"), n("Coldplay - Yellow (Official Video) [4K]", "ColdplayVEVO"), n("(Intro)", "X - Topic")], ["Yellow/Coldplay", "Yellow/Coldplay", "(Intro)/X"]);
    }
    #[test]
    fn same_length() {
        let v = serde_json::json!([{"duration": 200., "syncedLyrics": "[00:01.00]live", "plainLyrics": "text"}, {"duration": 181., "syncedLyrics": "[00:01.00]right", "plainLyrics": "x"}]);
        assert_eq!(choose(&v, 180.)[0].1, "right");
        assert_eq!(choose(&v, 90.), [(None, "text".into())]);
    }
}
