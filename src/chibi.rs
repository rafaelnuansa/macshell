//! Small anime characters: they blink, sleep at night, listen along to music, wave, jump and
//! talk, by themselves and when spoken to. Also the item "sys:anime" of the bar.
use crate::{app::{App, Spec}, bar, desktop, doll::{self, Mood, Pose}, extras, gfx::*, media, ui::*, weather};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym as K};
use std::{collections::HashMap, time::Instant};

#[derive(Clone, Copy, PartialEq)]
enum Act {
    Wave,
    Hop,
    Pout,
}
/// Which widget it is about; 0: the one in the bar
type Id = u64;
#[derive(Default)]
pub struct State {
    timer: Option<RegistrationToken>,
    blink: bool,
    round: usize,
    says: Option<(Id, String)>,
    quiet: Option<RegistrationToken>,
    act: Option<(Id, Act, Instant)>,
    /// Clicks in a row, and when the last one was
    pats: Option<(Id, u32, Instant)>,
    held: Option<Id>,
    /// What is being typed to one
    chat: Option<(Id, Input)>,
    /// The minute it last thought of saying something
    minute: String,
    drawn: HashMap<(&'static str, Mood, Pose, bool, bool, u32), Img>,
}
pub const KINDS: [&str; 2] = ["anime", "chibi"];
const WAVE: u128 = 1400;
const HOP: u128 = 760;

fn asleep(a: &App) -> bool {
    let hour: u32 = bar::time("%H", None).parse().unwrap_or(12);
    a.store.bool("anime", "sleep", true) && !(6..23).contains(&hour) && !media::active(a).is_some_and(|p| p.playing)
}
fn look(a: &App, key: Id) -> (Mood, Pose) {
    let c = &a.s.chibi;
    let act = c.act.filter(|x| x.0 == key).map(|x| (x.1, x.2.elapsed().as_millis()));
    match act {
        _ if c.held == Some(key) => (Mood::Wow, Pose::Held),
        Some((Act::Hop, t)) if t < HOP => (Mood::Happy, Pose::Jump),
        Some((Act::Wave, t)) if t < WAVE => (Mood::Happy, Pose::Wave(t / 230 % 2 == 0)),
        Some((Act::Pout, _)) => (Mood::Pout, Pose::Stand),
        _ if c.says.as_ref().is_some_and(|s| s.0 == key) => (Mood::Talk, Pose::Stand),
        _ if asleep(a) => (Mood::Asleep, Pose::Sit),
        _ if c.blink => (if media::active(a).is_some_and(|p| p.playing) { Mood::Happy } else { Mood::Blink }, Pose::Stand),
        _ => (Mood::Open, Pose::Stand),
    }
}
/// Fits it into `b`, standing on its lower edge. `whole`: from head to foot, or else the bust
pub fn draw(a: &mut App, ui: &mut Ui, b: R, id: &str, key: Id, whole: bool) {
    let (who, (mood, pose)) = (doll::find(id), look(a, key));
    let music = media::active(a).is_some_and(|p| p.playing);
    let tall = if whole { 1.42 } else { 1.12 };
    let w = b.w.min(b.h / tall);
    let px = (w * ui.c.s).round() as u32;
    let mut y = b.bottom() - w * tall;
    if let (Some((_, act, from)), false) = (a.s.chibi.act.filter(|x| x.0 == key), ui.th.calm) {
        let t = from.elapsed().as_millis();
        if act == Act::Hop && t < HOP {
            // Twice up and down
            y -= (t as f32 / HOP as f32 * std::f32::consts::TAU).sin().abs() * w * 0.09;
        }
        // One frame more, to be back at rest
        if t < match act { Act::Hop => HOP, Act::Wave => WAVE, Act::Pout => 0 } {
            ui.again();
        }
    }
    let l = &mut a.s.chibi.drawn;
    // A few sizes and moods are all there is; other screens or sizes start again.
    if l.len() > 40 {
        l.clear();
    }
    let img = l.entry((who.id, mood, pose, music, whole, px)).or_insert_with(|| {
        let s = if whole { doll::chibi(who, mood, pose, music) } else { doll::bust(who, mood, music) };
        Img::new(svg(s.as_bytes(), px, (px as f32 * tall).round() as u32).unwrap_or_else(|| tiny_skia::Pixmap::new(1, 1).unwrap()))
    }).clone();
    ui.c.image(&img, r(b.cx() - w / 2., y, w, w * tall), 0., 1.);
}
/// What it says, in a bubble that ends at `y`
pub fn bubble(a: &App, ui: &mut Ui, b: R, y: f32, key: Id) {
    let Some(t) = says(a, key).map(String::from) else { return };
    let f = font(12.).medium();
    let most = ui.w - 8. - 20.;
    let (tw, th) = ui.measure(&t, f, most, 3);
    let tw = tw.min(most) + 1.;
    let s = r(b.cx() - tw / 2. - 10., (y - th - 10.).max(2.), tw + 20., th + 10.);
    ui.c.shadow(s, 13., 8., 2., 0.25);
    ui.c.rect(s, 13., Col::WHITE);
    ui.c.rect(r(s.cx() - 3., s.bottom() + 2., 6., 6.), 3., Col::WHITE);
    ui.para(s.x + 10., s.y + 5., tw, &t, f.color(Col::hex(0x2a2030)), 3, Al::Center);
}
fn says(a: &App, key: Id) -> Option<&str> {
    a.s.chibi.says.as_ref().filter(|s| s.0 == key).map(|s| s.1.as_str())
}
fn redraw(a: &mut App) {
    if extras::is_on(a, "anime") {
        a.redraw("bar");
    }
    desktop::redraw(a, &KINDS);
}
fn say(a: &mut App, key: Id, text: String, act: Option<Act>) {
    let mut t = a.s.chibi.quiet.take();
    a.cancel(&mut t);
    // Longer ones need more time to read.
    let wait = 2400 + 60 * text.chars().count() as u64;
    let c = &mut a.s.chibi;
    c.says = Some((key, text));
    c.act = act.map(|x| (key, x, Instant::now()));
    a.s.chibi.quiet = Some(a.after(wait, |a| {
        let c = &mut a.s.chibi;
        (c.quiet, c.says, c.act) = (None, None, None);
        redraw(a);
    }));
    redraw(a);
}
fn hello() -> &'static str {
    match bar::time("%H", None).parse().unwrap_or(12) { 5..=10 => "Good morning!", 11..=17 => "Good afternoon!", 18..=22 => "Good evening!", _ => "Still awake? Rest soon!" }
}
/// A click: it jumps and says something. Too many of them it does not like.
pub fn pat(a: &mut App, key: Id) {
    let c = &mut a.s.chibi;
    c.round += 1;
    let n = c.pats.filter(|p| p.0 == key && p.2.elapsed().as_millis() < 1200).map_or(1, |p| p.1 + 1);
    c.pats = Some((key, n, Instant::now()));
    if n > 4 {
        return say(a, key, "Hey! That's enough!".into(), Some(Act::Pout));
    }
    let round = c.round;
    let l = [hello(), if key == 0 { "You're doing great!" } else { "Right-click me and we can talk!" }, "Ganbatte!", "Drink some water~", "Hehe, that tickles!", "Time for a short break?", "One thing at a time.", "Nya~"];
    say(a, key, l[(round - 1) % l.len()].into(), Some(Act::Hop));
}
/// The pointer came over it
pub fn greet(a: &mut App, key: Id) {
    let c = &a.s.chibi;
    if c.says.is_none() && c.held.is_none() && !a.theme.calm && !asleep(a) {
        a.s.chibi.act = Some((key, Act::Wave, Instant::now()));
        redraw(a);
    }
}
/// It is carried to another place, or put down.
pub fn hold(a: &mut App, key: Id, on: bool) {
    a.s.chibi.held = on.then_some(key);
    say(a, key, if on { "Whoa, where are we going?" } else { "I like it here!" }.into(), (!on).then_some(Act::Hop));
}
/// With each new minute: now and then one of those in sight says something.
pub fn minute(a: &mut App) {
    let now = bar::time("%H:%M", None);
    let every = match a.store.str("anime", "chatter", "some") { "off" => return, "often" => 5, _ => 15 };
    let n: usize = now[3..].parse().unwrap_or(1);
    if a.s.chibi.minute == now || n % every != 0 || a.s.chibi.says.is_some() || asleep(a) {
        return;
    }
    let l = desktop::in_sight(a, &KINDS);
    if l.is_empty() {
        return;
    }
    a.s.chibi.round += 1;
    a.s.chibi.minute = now;
    let round = a.s.chibi.round;
    let b = &a.s.battery;
    let text = match round % 4 {
        _ if b.present && !b.plugged && b.level <= 20 => format!("Only {}% left. Where is the charger?", b.level),
        0 => answer(a, "music").filter(|_| media::active(a).is_some_and(|p| p.playing)).unwrap_or_else(|| "It's so quiet. Some music?".into()),
        1 => "Don't forget to stretch!".into(),
        2 => format!("It's {} already!", bar::time("%H:%M", None)),
        _ => "How is it going?".into(),
    };
    say(a, l[round % l.len()], text, Some(Act::Wave));
}
/// Blinks while one can be seen
pub fn update(a: &mut App) {
    let mut t = a.s.chibi.timer.take();
    a.cancel(&mut t);
    let shown = extras::is_on(a, "anime") || !desktop::in_sight(a, &KINDS).is_empty();
    if !shown || a.theme.calm || a.wl.lock.is_some() {
        if a.s.chibi.blink {
            a.s.chibi.blink = false;
            redraw(a);
        }
        return;
    }
    let c = &mut a.s.chibi;
    c.round += 1;
    // Not quite regular
    let wait = if c.blink { 140 } else { 2600 + (c.round * 1237 % 2900) as u64 };
    a.s.chibi.timer = Some(a.after(wait, |a| {
        (a.s.chibi.timer, a.s.chibi.blink) = (None, !a.s.chibi.blink);
        redraw(a);
        update(a);
    }));
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let z = bar::height() - 3.;
    let words = says(a, 0).filter(|_| bar::side().is_none()).map(String::from);
    let f = font(12.).medium();
    let tw = words.as_ref().map_or(0., |t| ui.width(t, f) + 8.);
    let w = z * 0.9 + tw + 10.;
    let x = right - w;
    bar::button(ui, x, w, false, |a, n| if n == 3 { crate::ipc::shell(a, &["settings", "open", "desktop"]); } else { pat(a, 0) });
    let who = a.store.str("anime", "who", "yuki").to_string();
    draw(a, ui, r(x + 5., 2., z * 0.9, z), &who, 0, false);
    if let Some(t) = words {
        ui.text(r(x + 9. + z * 0.9, 0., tw, bar::height()), &t, f, Al::Left);
    }
    x
}

// ---- talking with one
/// What a sentence is about, by the words in it: English, and the same in Indonesian
fn topic(q: &str) -> &'static str {
    const WORDS: [(&str, &[&str]); 13] = [
        ("time", &["time", "clock", "jam", "pukul"]), ("date", &["date", "day", "tanggal", "hari"]), ("battery", &["battery", "power", "charge", "baterai", "batre", "batere"]),
        ("weather", &["weather", "rain", "sunny", "temperature", "cuaca", "hujan", "suhu", "panas"]), ("music", &["music", "song", "playing", "lagu", "musik"]),
        ("name", &["name", "who", "nama", "siapa"]), ("joke", &["joke", "funny", "lucu", "lelucon"]), ("love", &["love", "cute", "pretty", "suka", "sayang", "cinta", "imut"]),
        ("thanks", &["thanks", "thank", "thx", "makasih", "terima", "arigato"]), ("tired", &["tired", "sad", "stress", "stressed", "sleepy", "capek", "lelah", "sedih", "ngantuk"]),
        ("how", &["how", "kabar"]), ("bye", &["bye", "goodbye", "night", "dadah"]), ("hello", &["hello", "hi", "hey", "halo", "hai", "hei", "pagi", "siang", "sore", "malam"]),
    ];
    let q = q.to_lowercase();
    let l: Vec<&str> = q.split(|c: char| !c.is_alphanumeric()).collect();
    WORDS.iter().find(|w| w.1.iter().any(|x| l.contains(x))).map_or("", |w| w.0)
}
/// "open firefox": the part after the verb
fn wanted(q: &str) -> Option<String> {
    let q = q.trim().to_lowercase();
    let rest = ["open ", "start ", "launch ", "run ", "buka ", "jalankan "].iter().find_map(|v| q.strip_prefix(v))?;
    Some(rest.trim().to_string()).filter(|r| !r.is_empty())
}
fn answer(a: &mut App, q: &str) -> Option<String> {
    if let Some(name) = wanted(q) {
        let l = &a.s.apps.list;
        let shown = || l.iter().filter(|e| !e.hidden);
        let e = shown().find(|e| e.name.to_lowercase() == name).or_else(|| shown().find(|e| e.name.to_lowercase().contains(&name))).cloned();
        return Some(match e {
            Some(e) => {
                a.launch(&e, None);
                format!("Here comes {}!", e.name)
            }
            None => format!("I can't find an app called {name}."),
        });
    }
    let b = &a.s.battery;
    Some(match topic(q) {
        "time" => format!("It's {}.", bar::time("%H:%M", None)),
        "date" => format!("It's {}.", bar::time("%A, %-d %B", None)),
        "battery" if !b.present => "This computer has no battery.".into(),
        "battery" => format!("{}%{}", b.level, if b.plugged { ", and it's plugged in." } else if b.level <= 20 { ". It needs the charger!" } else { ". That will do for now." }),
        "weather" => match &a.s.weather.now {
            Some(w) => format!("{} in {}.", weather::degrees(a, w.temp), w.city),
            None => {
                weather::shown(a);
                "Let me look outside. Ask me again in a moment!".into()
            }
        },
        "music" => match media::active(a) {
            Some(p) if p.playing && p.artist.is_empty() => format!("♪ {}", p.title),
            Some(p) if p.playing => format!("♪ {} by {}", p.title, p.artist),
            _ => "Nothing is playing.".into(),
        },
        "joke" => "Why do programmers like the dark? Light attracts bugs!".into(),
        "love" => "Ehehe… you make me blush!".into(),
        "thanks" => "You're welcome!".into(),
        "tired" => "Take a break. You did a lot today, and I'm proud of you.".into(),
        "how" => "I'm great! And you?".into(),
        "bye" => "Good night! See you soon.".into(),
        "hello" => hello().into(),
        _ => return None,
    })
}
/// Opens a line to type in, next to it
pub fn talk(a: &mut App, key: Id) {
    let Some((out, b)) = desktop::place_of(a, key) else { return };
    let o = a.out(&out);
    let (w, h) = (270., 56.);
    let x = (b.cx() - w / 2.).clamp(4., (o.w as f32 - w - 4.).max(4.));
    // Below it, or above where there is no room
    let y = if b.bottom() + h < o.h as f32 { b.bottom() } else { b.y - h - 24. };
    let margin = (y.max(0.) as i32, 0, 0, x as i32);
    a.open_popup(Spec { size: (w as u32, h as u32), margin, fade: 100, ..Spec::layer("chat", &out, view).keys(typed) }, 0., Some(|a| a.s.chibi.chat = None));
    a.s.chibi.chat = Some((key, Input::default()));
    say(a, key, "I'm listening!".into(), Some(Act::Wave));
}
fn typed(a: &mut App, _: u32, k: &crate::ui::Key) {
    match k.sym {
        K::Escape => a.close_popup(),
        K::Return | K::KP_Enter if !k.repeat => {
            let Some((key, i)) = &mut a.s.chibi.chat else { return };
            let (key, q) = (*key, i.text.trim().to_string());
            i.clear();
            if q.is_empty() {
                return a.close_popup();
            }
            a.s.chibi.round += 1;
            let text = if topic(&q) == "name" {
                format!("I'm {}! Nice to meet you.", desktop::who(a, key))
            } else {
                let odd = a.s.chibi.round % 2 == 0;
                answer(a, &q).unwrap_or_else(|| if odd { "Hmm, I don't know that yet." } else { "Ask me about the time, the weather, music or the battery, or say “open Files”." }.into())
            };
            let act = matches!(topic(&q), "love" | "thanks" | "joke").then_some(Act::Hop);
            say(a, key, text, act);
        }
        _ => if let Some((_, i)) = &mut a.s.chibi.chat {
            i.key(k);
        },
    }
}
fn view(a: &mut App, ui: &mut Ui) {
    let Some((_, i)) = &a.s.chibi.chat else { return };
    let b = ui.all().inset(8.);
    let th = ui.th;
    ui.c.shadow(b, 14., 8., 2., 0.3);
    ui.c.rect(b, 14., th.raised.a(1.));
    ui.input(b.inset(4.), i, "Say something…", true, |_| {});
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn understands() {
        for (q, t) in [("What time is it?", "time"), ("jam berapa sekarang", "time"), ("Is it going to rain", "weather"), ("Halo!", "hello"), ("which", ""), ("", "")] {
            assert_eq!(topic(q), t, "{q}");
        }
        assert_eq!(wanted(" Open Firefox "), Some("firefox".into()));
        assert!(wanted("open").is_none() && wanted("opener").is_none());
    }
}
