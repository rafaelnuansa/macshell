//! Small anime characters: they blink, sleep at night, listen along to music, wave, jump and
//! talk, by themselves and when spoken to. Also the item "sys:anime" of the bar.
use crate::{app::{App, Spec}, bar, brain::{self, tr}, desktop, doll::{self, Mood, Pose}, extras, gfx::*, media, ui::*, weather};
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
    /// What was said with each, oldest first: (by the user?, text)
    talks: HashMap<Id, Vec<(bool, String)>>,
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
    let l = [
        hello(a), if key == 0 { tr(a, "You're doing great!", "Kamu hebat!") } else { tr(a, "Right-click me and we can talk!", "Klik kanan aku, kita ngobrol yuk!") },
        tr(a, "Ganbatte!", "Semangat!"), tr(a, "Drink some water~", "Jangan lupa minum~"), tr(a, "Hehe, that tickles!", "Hihi, geli!"), tr(a, "Time for a short break?", "Istirahat sebentar yuk?"),
        tr(a, "One thing at a time.", "Pelan-pelan saja, satu-satu."), "Nya~",
    ];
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
        "hello" => hello(a).into(),
        _ => return None,
    })
}
const WIDE: f32 = 320.;
const HIGH: f32 = 330.; // of what was said
/// Opens the talk, beside it
pub fn talk(a: &mut App, key: Id) {
    let Some((out, b)) = desktop::place_of(a, key) else { return };
    let o = a.out(&out);
    let (w, h) = (o.w as f32, o.h as f32);
    let x = if b.right() + WIDE < w { b.right() } else { (b.x - WIDE).max(0.) };
    // It grows upwards from the feet, as long as all of it has room.
    let below = (h - b.bottom()).min(h - HIGH - 90.).max(4.);
    let margin = (0, 0, below as i32, x as i32);
    a.open_popup(Spec { size: (WIDE as u32, 60), anchor: Anchor::BOTTOM | Anchor::LEFT, margin, fade: 100, ..Spec::layer("chat", &out, view).keys(typed) }, 0., Some(|a| a.s.chibi.chat = None));
    a.s.chibi.chat = Some((key, Input::default()));
    say(a, key, tr(a, "I'm listening!", "Aku dengerin!").into(), Some(Act::Wave));
}
fn note(a: &mut App, key: Id, mine: bool, text: &str) {
    let l = a.s.chibi.talks.entry(key).or_default();
    l.push((mine, text.into()));
    if l.len() > 30 {
        l.remove(0);
    }
    a.redraw("chat");
}
fn reply(a: &mut App, key: Id, text: String, act: Option<Act>) {
    note(a, key, false, &text);
    say(a, key, text, act);
}
fn typed(a: &mut App, _: u32, k: &crate::ui::Key) {
    match k.sym {
        K::Escape => a.close_popup(),
        K::Return | K::KP_Enter if !k.repeat => {
            let busy = a.s.chibi.busy.is_some();
            let Some((key, i)) = &mut a.s.chibi.chat else { return };
            let (key, q) = (*key, i.text.trim().to_string());
            if q.is_empty() {
                return a.close_popup();
            }
            if busy {
                return;
            }
            i.clear();
            tell(a, key, &q);
        }
        _ => if let Some((_, i)) = &mut a.s.chibi.chat {
            i.key(k);
        },
    }
}
fn tell(a: &mut App, key: Id, q: &str) {
    note(a, key, true, q);
    let name = desktop::who(a, key);
    let act = matches!(topic(q), "love" | "thanks" | "joke").then_some(Act::Hop);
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
        let talk = a.s.chibi.talks[&key].clone();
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
    let Some((key, i)) = &a.s.chibi.chat else { return };
    let th = ui.th;
    let f = font(13.);
    let most = WIDE - 96.;
    // From the last one back, as many as fit
    let mut l: Vec<(bool, &str, f32, f32)> = vec![];
    let mut high = 0.;
    let dots = (a.s.chibi.busy == Some(*key)).then_some((false, "…"));
    for (mine, t) in dots.into_iter().chain(a.s.chibi.talks.get(key).into_iter().flatten().rev().map(|x| (x.0, x.1.as_str()))) {
        let (w, h) = ui.measure(t, f, most, 14);
        if high + h + 20. > HIGH && !l.is_empty() {
            break;
        }
        high += h + 20.;
        l.push((mine, t, w.min(most) + 1., h));
    }
    let pad = if l.is_empty() { 0. } else { 10. };
    ui.resize(WIDE, high + pad + 40. + 8. + 24.);
    let b = ui.all().inset(12.);
    ui.input_only(vec![b]);
    ui.c.shadow(b, 18., 10., 3., 0.3);
    ui.c.rect(b, 18., th.raised.a(1.));
    ui.c.border(b, 18., th.line, th.edge);
    let mut y = b.y + pad;
    for (mine, t, w, h) in l.into_iter().rev() {
        let q = r(if mine { b.right() - w - 34. } else { b.x + 10. }, y, w + 24., h + 14.);
        ui.c.rect(q, 14., if mine { th.primary } else { th.ink.a(0.1) });
        ui.para(q.x + 12., q.y + 7., w, t, f.color(if mine { th.on } else { th.ink }), 14, Al::Left);
        y += h + 20.;
    }
    ui.input(r(b.x + 8., b.bottom() - 40., b.w - 16., 32.), i, tr(a, "Say something…", "Tulis sesuatu…"), true, |_| {});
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
