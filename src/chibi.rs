//! Small anime characters: they blink, sleep at night, listen along to music, wave, jump and
//! talk, by themselves and when spoken to. Also the item "sys:anime" of the bar.
use crate::{app::{App, Spec}, bar, brain::{self, tr}, desktop, memory::{self, Lesson}, doll::{self, Mood, Pose}, extras, gfx::*, media, ui::*, weather};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym as K, shell::wlr_layer::Anchor};
use std::{collections::HashMap, path::Path, time::Instant};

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
    /// Lines of the talk that are scrolled away below
    back: usize,
    /// Who walks: from, to, since when
    walk: Option<(Id, f32, f32, Instant)>,
    /// Waits for an answer
    busy: Option<Id>,
    /// Characters from the user's own files; None while loading, or when it is no picture
    own: HashMap<(String, u32), Option<Img>>,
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
        _ if c.walk.is_some_and(|w| w.0 == key) => {
            let w = c.walk.unwrap();
            (if c.blink { Mood::Blink } else { Mood::Open }, Pose::Walk(w.3.elapsed().as_millis() / 240 % 2 == 0, w.2 < w.1))
        }
        _ if asleep(a) => (Mood::Asleep, Pose::Sit),
        _ if c.blink => (if media::active(a).is_some_and(|p| p.playing) { Mood::Happy } else { Mood::Blink }, Pose::Stand),
        _ => (Mood::Open, Pose::Stand),
    }
}
/// Fits it into `b`, standing on its lower edge. `whole`: from head to foot, or else the bust
pub fn draw(a: &mut App, ui: &mut Ui, b: R, id: &str, key: Id, whole: bool) {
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
    if id.starts_with('/') {
        return picture(a, ui, r(b.x, b.y + y - (b.bottom() - w * tall), b.w, b.h), id, px);
    }
    let (who, (mood, pose)) = (doll::find(id), look(a, key));
    let l = &mut a.s.chibi.drawn;
    // A few sizes and moods are all there is; other screens or sizes start again.
    if l.len() > 120 {
        l.clear();
    }
    let img = l.entry((who.id, mood, pose, music, whole, px)).or_insert_with(|| {
        let s = if whole { doll::chibi(who, mood, pose, music) } else { doll::bust(who, mood, music) };
        Img::new(svg(s.as_bytes(), px, (px as f32 * tall).round() as u32).unwrap_or_else(|| tiny_skia::Pixmap::new(1, 1).unwrap()))
    }).clone();
    ui.c.image(&img, r(b.cx() - w / 2., y, w, w * tall), 0., 1.);
}
/// A character from a file, best a PNG without background
fn picture(a: &mut App, ui: &mut Ui, b: R, path: &str, px: u32) {
    let key = (path.to_string(), px);
    if !a.s.chibi.own.contains_key(&key) {
        if a.s.chibi.own.len() > 12 {
            a.s.chibi.own.clear();
        }
        a.s.chibi.own.insert(key.clone(), None);
        a.bg(move || (load(Path::new(&key.0), px, px * 3 / 2, false), key), |a, (p, key)| {
            a.s.chibi.own.insert(key, p.map(Img::new));
            redraw(a);
        });
        return;
    }
    let Some(i) = &a.s.chibi.own[&key] else { return ui.glyph(b, "image", 34., Col::WHITE.a(0.6)) };
    let (w, h) = (i.width() as f32, i.height() as f32);
    let k = (b.w / w).min(b.h / h);
    ui.c.image(i, r(b.cx() - w * k / 2., b.bottom() - h * k, w * k, h * k), 0., 1.);
}
pub fn name_of(who: &str) -> String {
    if who.starts_with('/') {
        return Path::new(who).file_stem().map_or(String::new(), |s| s.to_string_lossy().replace(['_', '-'], " "));
    }
    doll::find(who).name.into()
}
/// What it says, in a bubble that ends at `y`
pub fn bubble(a: &App, ui: &mut Ui, b: R, y: f32, key: Id) {
    // Longer ones are read in the window of the talk.
    let long = |t: &&str| t.len() < 70 || a.s.chibi.chat.as_ref().is_none_or(|c| c.0 != key);
    let Some(t) = says(a, key).filter(long).map(String::from) else { return };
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
    let wait = (2400 + 60 * text.chars().count() as u64).min(12_000);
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
fn hello(a: &App) -> &'static str {
    match bar::time("%H", None).parse().unwrap_or(12) {
        5..=10 => tr(a, "Good morning!", "Selamat pagi!"),
        11..=14 => tr(a, "Good afternoon!", "Selamat siang!"),
        15..=17 => tr(a, "Good afternoon!", "Selamat sore!"),
        18..=22 => tr(a, "Good evening!", "Selamat malam!"),
        _ => tr(a, "Still awake? Rest soon!", "Belum tidur? Istirahat ya!"),
    }
}
fn hello_you(a: &mut App) -> String {
    memory::load(a);
    let (h, n) = (hello(a), &a.s.memory.name);
    if n.is_empty() { h.into() } else { format!("{}, {n}{}", h.trim_end_matches('!'), if h.ends_with('!') { "!" } else { "" }) }
}
/// A click: it jumps and says something. Too many of them it does not like.
pub fn pat(a: &mut App, key: Id) {
    let c = &mut a.s.chibi;
    c.round += 1;
    let n = c.pats.filter(|p| p.0 == key && p.2.elapsed().as_millis() < 1200).map_or(1, |p| p.1 + 1);
    c.pats = Some((key, n, Instant::now()));
    if n > 4 {
        return say(a, key, tr(a, "Hey! That's enough!", "Hei! Sudah dong!").into(), Some(Act::Pout));
    }
    let round = c.round;
    let hi = hello_you(a);
    let l = [
        hi.as_str(), if key == 0 { tr(a, "You're doing great!", "Kamu hebat!") } else { tr(a, "Right-click me and we can talk!", "Klik kanan aku, kita ngobrol yuk!") },
        tr(a, "Ganbatte!", "Semangat!"), tr(a, "Drink some water~", "Jangan lupa minum~"), tr(a, "Hehe, that tickles!", "Hihi, geli!"), tr(a, "Time for a short break?", "Istirahat sebentar yuk?"),
        tr(a, "One thing at a time.", "Pelan-pelan saja, satu-satu."), "Nya~",
    ];
    say(a, key, l[(round - 1) % l.len()].to_string(), Some(Act::Hop));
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
    say(a, key, if on { tr(a, "Whoa, where are we going?", "Eh, kita mau ke mana?") } else { tr(a, "I like it here!", "Aku suka di sini!") }.into(), (!on).then_some(Act::Hop));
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
        _ if b.present && !b.plugged && b.level <= 20 => format!("{} {}%. {}", tr(a, "Battery at", "Baterai tinggal"), b.level, tr(a, "Where is the charger?", "Charger-nya mana?")),
        0 => answer(a, "music").filter(|_| media::active(a).is_some_and(|p| p.playing)).unwrap_or_else(|| tr(a, "It's so quiet. Some music?", "Sepi nih. Putar musik yuk?").into()),
        1 => tr(a, "Don't forget to stretch!", "Jangan lupa peregangan ya!").into(),
        2 => format!("{} {}!", tr(a, "Already", "Sudah jam"), bar::time("%H:%M", None)),
        _ => tr(a, "How is it going?", "Gimana, lancar?").into(),
    };
    say(a, l[round % l.len()], text, Some(Act::Wave));
}
/// Now and then one of them takes a walk.
fn stroll(a: &mut App) {
    // Counted in blinks, some four seconds each
    let every = match a.store.str("anime", "walk", "some") { "off" => return, "often" => 3, _ => 9 };
    let round = a.s.chibi.round;
    if round % every != 0 || a.s.chibi.walk.is_some() || a.s.chibi.chat.is_some() || asleep(a) {
        return;
    }
    let l = desktop::in_sight(a, &["chibi"]);
    if l.is_empty() {
        return;
    }
    let id = l[round / every % l.len()];
    if let Some((from, to)) = desktop::way(a, id, round * 31 + id as usize * 7) {
        a.s.chibi.walk = Some((id, from, to, Instant::now()));
        step(a);
    }
}
fn step(a: &mut App) {
    let c = &a.s.chibi;
    let Some((id, from, to, since)) = c.walk else { return };
    // Someone talks to it, carries it, or a window came over it.
    let stop = c.held == Some(id) || c.says.as_ref().is_some_and(|s| s.0 == id) || c.chat.is_some() || a.popup() == "GlobalMenu" || a.theme.calm || !desktop::in_sight(a, &["chibi"]).contains(&id);
    let gone = since.elapsed().as_secs_f32() * 48.;
    if stop || gone >= (to - from).abs() {
        a.s.chibi.walk = None;
        return redraw(a);
    }
    desktop::step_to(a, id, from + gone * (to - from).signum());
    a.after(33, step);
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
        stroll(a);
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
/// Starts the app with that name, or one that has it in its name
pub fn open_app(a: &mut App, name: &str) -> String {
    let l = &a.s.apps.list;
    let shown = || l.iter().filter(|e| !e.hidden);
    let e = shown().find(|e| e.name.to_lowercase() == name).or_else(|| shown().find(|e| e.name.to_lowercase().contains(name))).cloned();
    match e {
        Some(e) => {
            a.launch(&e, None);
            if brain::id(a) { format!("Siap, {} dibuka!", e.name) } else { format!("Here comes {}!", e.name) }
        }
        None if brain::id(a) => format!("Aku tidak menemukan aplikasi {name}."),
        None => format!("I can't find an app called {name}."),
    }
}
/// What it knows without a language model
fn answer(a: &mut App, q: &str) -> Option<String> {
    let b = &a.s.battery;
    Some(match topic(q) {
        "time" => format!("{} {}.", tr(a, "It's", "Sekarang jam"), bar::time("%H:%M", None)),
        "date" if brain::id(a) => {
            // The system may have no Indonesian locale.
            let n = |f: &str| bar::time(f, None).parse::<usize>().unwrap_or(0);
            let day = ["Minggu", "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu"][n("%w") % 7];
            let month = ["Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember"][(n("%m") + 11) % 12];
            format!("Hari ini {day}, {} {month}.", n("%d"))
        }
        "date" => format!("It's {}.", bar::time("%A, %-d %B", None)),
        "battery" if !b.present => tr(a, "This computer has no battery.", "Komputer ini tidak punya baterai.").into(),
        "battery" => format!("{}%{}", b.level, if b.plugged { tr(a, ", and it's plugged in.", ", dan sedang dicolok.") } else if b.level <= 20 { tr(a, ". It needs the charger!", ". Cepat dicas!") } else { tr(a, ". That will do for now.", ". Masih aman.") }),
        "weather" => match &a.s.weather.now {
            Some(w) => format!("{} {} {}.", weather::degrees(a, w.temp), tr(a, "in", "di"), w.city),
            None => {
                weather::shown(a);
                tr(a, "Let me look outside. Ask me again in a moment!", "Aku lihat ke luar dulu ya. Tanya lagi sebentar lagi!").into()
            }
        },
        "music" => match media::active(a) {
            Some(p) if p.playing && p.artist.is_empty() => format!("♪ {}", p.title),
            Some(p) if p.playing => format!("♪ {} {} {}", p.title, tr(a, "by", "dari"), p.artist),
            _ => tr(a, "Nothing is playing.", "Tidak ada lagu yang diputar.").into(),
        },
        "joke" => tr(a, "Why do programmers like the dark? Light attracts bugs!", "Kenapa programmer suka gelap? Soalnya terang mengundang bug!").into(),
        "love" => tr(a, "Ehehe… you make me blush!", "Ehehe… aku jadi malu!").into(),
        "thanks" => tr(a, "You're welcome!", "Sama-sama!").into(),
        "tired" => tr(a, "Take a break. You did a lot today, and I'm proud of you.", "Istirahat dulu ya. Kamu sudah kerja keras hari ini, aku bangga!").into(),
        "how" => tr(a, "I'm great! And you?", "Aku baik! Kamu gimana?").into(),
        "bye" => tr(a, "Good night! See you soon.", "Dadah! Sampai ketemu lagi.").into(),
        "hello" => hello_you(a),
        _ => return None,
    })
}
const WIDE: f32 = 384.;
const HIGH: f32 = 300.; // of what was said
const TOP: f32 = 58.;
/// Opens the talk, beside it
pub fn talk(a: &mut App, key: Id) {
    let Some((out, b)) = desktop::place_of(a, key) else { return };
    memory::load(a);
    let o = a.out(&out);
    let (w, h) = (o.w as f32, o.h as f32);
    let x = if b.right() + WIDE < w { b.right() } else { (b.x - WIDE).max(0.) };
    // Up from the feet, as long as all of it has room
    let below = (h - b.bottom()).min(h - HIGH - TOP - 120.).max(4.);
    let margin = (0, 0, below as i32, x as i32);
    a.open_popup(Spec { size: (WIDE as u32, (HIGH + TOP + 84.) as u32), anchor: Anchor::BOTTOM | Anchor::LEFT, margin, fade: 120, ..Spec::layer("chat", &out, view).keys(typed) }, 0., Some(|a| a.s.chibi.chat = None));
    a.s.chibi.chat = Some((key, Input::default()));
    a.s.chibi.back = 0;
    say(a, key, tr(a, "I'm listening!", "Aku dengerin!").into(), Some(Act::Wave));
}
fn note(a: &mut App, key: Id, mine: bool, text: &str) {
    let who = desktop::who(a, key);
    memory::note(a, &who, mine, text);
    a.s.chibi.back = 0;
    a.redraw("chat");
}
fn reply(a: &mut App, key: Id, text: String, act: Option<Act>) {
    note(a, key, false, &text);
    say(a, key, text, act);
}
/// Sends what is typed
fn send(a: &mut App) {
    if a.s.chibi.busy.is_some() {
        return;
    }
    let Some((key, i)) = &mut a.s.chibi.chat else { return };
    let (key, q) = (*key, i.text.trim().to_string());
    if !q.is_empty() {
        i.clear();
        tell(a, key, &q);
    }
}
fn typed(a: &mut App, _: u32, k: &crate::ui::Key) {
    match k.sym {
        K::Escape => a.close_popup(),
        K::Return | K::KP_Enter if !k.repeat => send(a),
        _ => if let Some((_, i)) = &mut a.s.chibi.chat {
            i.key(k);
        },
    }
}
fn tell(a: &mut App, key: Id, q: &str) {
    note(a, key, true, q);
    let name = desktop::who(a, key);
    let act = matches!(topic(q), "love" | "thanks" | "joke").then_some(Act::Hop);
    if let Some(l) = memory::lesson(q) {
        let text = match l {
            Lesson::Name(n) => {
                a.s.memory.name = n.clone();
                memory::save(a);
                format!("{} {n}!", tr(a, "Got it. Nice to meet you,", "Oke, aku ingat. Salam kenal,"))
            }
            Lesson::Fact(f) => {
                memory::learn(a, &f);
                tr(a, "Got it, I'll remember that!", "Sip, aku ingat ya!").into()
            }
            Lesson::Recall => {
                let m = &a.s.memory;
                let mut l = if m.name.is_empty() { vec![] } else { vec![format!("{} {}", tr(a, "Your name is", "Namamu"), m.name)] };
                l.extend(m.facts.iter().rev().take(6).cloned());
                if l.is_empty() { tr(a, "Not much yet. Tell me about you!", "Belum banyak. Ceritain dong tentang kamu!").into() } else { l.join(". ") + "." }
            }
            Lesson::Forget => {
                memory::forget(a);
                tr(a, "All forgotten.", "Semua sudah aku lupakan.").into()
            }
        };
        return reply(a, key, text, Some(Act::Hop));
    }
    if let Some(d) = brain::asked(q) {
        let done = tr(a, "Okay, done!", "Oke, siap!");
        let text = brain::act(a, d).unwrap_or_else(|| done.into());
        return reply(a, key, text, Some(Act::Hop));
    }
    if brain::service(a).id != "off" {
        a.s.chibi.busy = Some(key);
        say(a, key, tr(a, "Hmm, let me think…", "Hmm, aku pikir dulu…").into(), None);
        if topic(q) == "weather" {
            weather::shown(a);
        }
        let talk = a.s.memory.talks.get(&name).cloned().unwrap_or_default();
        return brain::ask(a, &name, &talk, move |a, text| {
            a.s.chibi.busy = None;
            reply(a, key, text, act);
        });
    }
    a.s.chibi.round += 1;
    let odd = a.s.chibi.round % 2 == 0;
    let text = if topic(q) == "name" { format!("{} {name}! {}", tr(a, "I'm", "Aku"), tr(a, "Nice to meet you.", "Salam kenal ya.")) } else {
        answer(a, q).unwrap_or_else(|| if odd {
            tr(a, "Hmm, I don't know that yet. With a language model I could, see Settings, Characters.", "Hmm, aku belum tahu. Dengan AI aku bisa, nyalakan di Settings, Characters.")
        } else {
            tr(a, "Ask me about the time, the weather, music or the battery, or say “open Files”.", "Tanya aku soal jam, cuaca, musik, atau baterai, atau bilang “buka Files”.")
        }.into())
    };
    reply(a, key, text, act);
}
fn view(a: &mut App, ui: &mut Ui) {
    let Some(key) = a.s.chibi.chat.as_ref().map(|c| c.0) else { return };
    let th = ui.th;
    let b = ui.all().inset(12.);
    ui.input_only(vec![b]);
    ui.panel(b, 22.);
    ui.c.rect(b, 22., th.raised.a(0.55));
    let (name, face) = (desktop::who(a, key), desktop::face(a, key));
    let busy = a.s.chibi.busy == Some(key);

    // Who it is
    let p = r(b.x + 12., b.y + 9., 40., 40.);
    ui.c.rect(p, 20., th.primary.a(0.25));
    draw(a, ui, p.inset(2.), &face, key, false);
    ui.text(r(p.right() + 10., b.y + 10., 180., 20.), &name, font(14.).bold(), Al::Left);
    let state = if busy { tr(a, "typing…", "sedang mengetik…") } else if brain::service(a).id == "off" { tr(a, "here for you", "siap menemani") } else { tr(a, "online, with AI", "online, pakai AI") };
    ui.c.rect(r(p.right() + 10., b.y + 36., 7., 7.), 3.5, th.green);
    ui.text(r(p.right() + 22., b.y + 30., 200., 18.), state, font(11.).color(th.ink.a(0.6)), Al::Left);
    let mut x = b.right() - 40.;
    let who = name.clone();
    let acts: [(&str, Box<dyn Fn(&mut App)>); 2] = [("close", Box::new(|a| a.close_popup())), ("delete", Box::new(move |a| {
        a.s.memory.talks.remove(&who);
        memory::save(a);
        a.redraw("chat");
    }))];
    for (glyph, f) in acts {
        let q = r(x, b.y + 15., 28., 28.);
        if ui.click(q, f) {
            ui.c.rect(q, 14., th.ink.a(0.12));
        }
        ui.glyph(q, glyph, 17., th.ink.a(0.7));
        x -= 32.;
    }
    ui.c.rect(r(b.x, b.y + TOP, b.w, 1.), 0., th.ink.a(0.1));

    // What was said, from the last one up
    let field = r(b.x + 12., b.bottom() - 46., b.w - 62., 34.);
    let area = r(b.x, b.y + TOP + 1., b.w, field.y - b.y - TOP - 9.);
    let talk = a.s.memory.talks.get(&name).cloned().unwrap_or_default();
    let most = talk.len().saturating_sub(1);
    ui.scroll(area, move |a, dy| {
        let c = &mut a.s.chibi;
        c.back = if dy < 0. { (c.back + 1).min(most) } else { c.back.saturating_sub(1) };
        a.redraw("chat");
    });
    let (f, wide) = (font(13.), b.w - 110.);
    ui.set_clip(Some((area, 0.)));
    let mut y = area.bottom();
    if busy {
        let q = r(b.x + 46., y - 32., 54., 28.);
        ui.c.rect(q, 14., th.ink.a(0.1));
        for i in 0..3 {
            ui.c.rect(r(q.x + 14. + i as f32 * 10., q.cy() - 3., 6., 6.), 3., th.ink.a(0.3 + 0.2 * i as f32));
        }
        y -= 38.;
    }
    let l: Vec<_> = talk.iter().rev().skip(a.s.chibi.back).collect();
    for (n, (mine, t)) in l.iter().enumerate() {
        let (w, h) = ui.measure(t, f, wide, 20);
        let w = w.min(wide) + 1.;
        y -= h + 16.;
        let q = r(if *mine { b.right() - w - 38. } else { b.x + 46. }, y, w + 26., h + 14.);
        ui.c.rect(q, 16., if *mine { th.primary } else { th.ink.a(0.1) });
        // The last of several in a row has the face, and the corner that points to who said it.
        if n == 0 || l[n - 1].0 != *mine {
            if !mine {
                let p = r(b.x + 12., q.bottom() - 28., 28., 28.);
                ui.c.rect(p, 14., th.primary.a(0.2));
                draw(a, ui, p.inset(1.), &face, u64::MAX, false);
            }
        }
        ui.para(q.x + 13., q.y + 7., w, t, f.color(if *mine { th.on } else { th.ink }), 20, Al::Left);
        y -= if l.get(n + 1).is_some_and(|x| x.0 == *mine) { 3. } else { 9. };
        if y < area.y {
            break;
        }
    }
    ui.set_clip(None);
    if talk.is_empty() && !busy {
        ui.text(r(b.x, area.y + 26., b.w, 20.), tr(a, "What shall we talk about?", "Mau ngobrol apa?"), font(14.).medium(), Al::Center);
        let l = if brain::id(a) { ["Halo!", "Jam berapa sekarang?", "Gimana cuacanya?", "Ingatkan aku 10 menit lagi untuk minum", "Apa yang kamu ingat?"] } else { ["Hello!", "What time is it?", "How is the weather?", "Remind me in 10 minutes to drink", "What do you remember?"] };
        let mut y = area.y + 60.;
        for t in l {
            let w = ui.width(t, font(12.)) + 28.;
            let q = r(b.cx() - w / 2., y, w, 28.);
            let over = ui.click(q, move |a| tell(a, key, t));
            ui.c.rect(q, 14., th.primary.a(if over { 0.35 } else { 0.18 }));
            ui.text(q, t, font(12.), Al::Center);
            y += 35.;
        }
    }

    // What to say
    let Some((_, i)) = &a.s.chibi.chat else { return };
    ui.c.rect(field, 17., th.ink.a(0.09));
    ui.input_text(r(field.x + 14., field.y, field.w - 28., field.h), i, tr(a, "Say something…", "Tulis sesuatu…"), font(13.), true);
    let q = r(b.right() - 46., field.y, 34., 34.);
    let ready = !busy && !i.text.trim().is_empty();
    ui.click(q, send);
    ui.c.rect(q, 17., th.primary.a(if ready { 1. } else { 0.3 }));
    ui.glyph(q, "send", 17., th.on);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn understands() {
        for (q, t) in [("What time is it?", "time"), ("jam berapa sekarang", "time"), ("Is it going to rain", "weather"), ("Halo!", "hello"), ("hari apa ini", "date"), ("selamat malam", "hello"), ("which", ""), ("", "")] {
            assert_eq!(topic(q), t, "{q}");
        }
    }
}
