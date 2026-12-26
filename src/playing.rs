//! Now Playing: cover, controls and lyrics of what plays, in a popup on the bar.
//! Lyrics come from the player, from an .lrc file beside the music, or from lrclib.net.
use crate::{app::{App, Spec, output}, bar, gfx::*, ipc::shell, media::{self, Player}, ui::*};
use serde_json::Value;
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym as K};
use std::time::Instant;

pub const NAME: &str = "playing";
const W: f32 = 340.;
const PAD: f32 = 26.;
const IN: f32 = W - 32.;
const COVER: f32 = 104.;
const WORDS: f32 = 216.;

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
}

/// `x`: where it hangs on the bar; without one at its right end
pub fn toggle(a: &mut App, out: &str, x: Option<f32>) {
    if a.popup() == NAME {
        return a.close_popup();
    }
    let out = if out.is_empty() { a.focused_output() } else { out.into() };
    let most = a.out(&out).w as f32 - W - 8.;
    let (anchor, margin) = bar::hang(x.unwrap_or(most).min(most).max(8.), 6., PAD);
    let spec = Spec { size: ((W + 2. * PAD) as u32, 200), anchor, margin, fade: 110, ..Spec::layer(NAME, &out, view).keys(key) };
    a.open_popup(spec, 0., Some(|a| {
        let mut t = a.s.playing.timer.take();
        a.cancel(&mut t);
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
    if a.popup() != NAME {
        return;
    }
    media::want_art(a);
    media::read_position(a);
    want_words(a);
    let mut t = a.s.playing.timer.take();
    a.cancel(&mut t);
    tick(a);
    a.redraw(NAME);
}
/// Four looks a second while it plays; drawn only when another second or line has come
fn tick(a: &mut App) {
    if a.popup() != NAME || !media::active(a).is_some_and(|p| p.playing) {
        return;
    }
    let ms = media::position(a);
    let s = &mut a.s.playing;
    s.ticks += 1;
    let now = (ms / 1000, line_at(&s.lines, ms));
    let again = s.ticks % 12 == 0;
    if s.shown != now {
        s.shown = now;
        a.redraw(NAME);
    }
    if again {
        media::read_position(a);
    }
    a.s.playing.timer = Some(a.after(250, tick));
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
        a.redraw(NAME);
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
        v.extend(times.into_iter().map(|t| (Some(t), rest.to_string())));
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
    match &a.s.media.art {
        Some(i) => ui.c.image(i, b, radius, 1.),
        None => {
            ui.c.rect(b, radius, ink.a(0.12));
            ui.glyph(b, "music_note", b.w * 0.5, ink.a(0.5));
        }
    }
}
fn view(a: &mut App, ui: &mut Ui) {
    let th = ui.th;
    let p = media::active(a).cloned();
    let empty = a.s.playing.lines.is_empty();
    let h = if p.is_none() { 96. } else { 16. + COVER + 14. + 34. + 46. + if empty { 40. } else { WORDS + 14. } };
    ui.resize(W + 2. * PAD, h + 2. * PAD);
    let b = r(PAD, PAD, W, h);
    ui.input_only(vec![b]);
    ui.panel(b, 24.);
    let Some(p) = p else {
        ui.glyph(r(b.x, b.y + 16., b.w, 34.), "music_note", 28., th.ink.a(0.4));
        return ui.text(r(b.x, b.y + 54., b.w, 20.), "Nothing is playing", font(13.).color(th.dim()), Al::Center);
    };
    let (x, mut y) = (b.x + 16., b.y + 16.);
    cover(a, ui, r(x, y, COVER, COVER), 12.);
    let (tx, tw) = (x + COVER + 14., IN - COVER - 14.);
    let title = if p.title.is_empty() { "Unknown title" } else { &p.title };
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
    y += COVER + 14.;

    let (at, all) = (media::position(a), p.length / 1000);
    let bar = r(x, y, IN, 16.);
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
        ui.progress(r(x, y + 6., IN, 5.), v, th.primary);
    }
    let small = font(11.).color(th.dim());
    ui.text(r(x, y + 17., 80., 14.), &clock(held.map_or(at, |k| (k as f64 * all as f64) as i64)), small, Al::Left);
    if all > 0 {
        ui.text(r(x + IN - 80., y + 17., 80., 14.), &clock(all), small, Al::Right);
    }
    y += 34.;
    let mid = b.cx();
    ui.icon_button(r(mid - 74., y, 36., 36.), "fast_rewind", 24., p.can_previous || p.can_seek, media::previous);
    ui.icon_button(r(mid - 20., y - 2., 40., 40.), if p.playing { "pause" } else { "play_arrow" }, 32., true, media::play_pause);
    ui.icon_button(r(mid + 38., y, 36., 36.), "fast_forward", 24., p.can_next, media::next);
    ui.icon_button(r(x + IN - 28., y + 4., 28., 28.), "settings", 16., true, |a| {
        a.close_popup();
        shell(a, &["settings", "open", "media"]);
    });
    y += 46.;
    if empty {
        let s = if a.s.playing.looking { "Looking for lyrics…" } else { "No lyrics found" };
        return ui.text(r(x, y, IN, 24.), s, font(12.).color(th.dim()), Al::Center);
    }
    words(a, ui, r(x, y, IN, WORDS));
}
fn words(a: &mut App, ui: &mut Ui, b: R) {
    let th = ui.th;
    ui.card(b, 14.);
    let area = b.inset(8.);
    let f = font(14.).semi();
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
