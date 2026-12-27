//! Spotlight: apps, files, sums, settings, actions and the clipboard behind one text field
use crate::{app::{App, Spec, output}, apps::Entry, gfx::*, ipc::{Answer, shell}, sys, ui::*};
use serde_json::{Value, json};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::{keyboard::Keysym as K, pointer::CursorIcon}};
use std::{rc::Rc, time::{Duration, Instant}};

#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Mode {
    #[default]
    All,
    Apps,
    Files,
    Actions,
    Clipboard,
}
use Mode::*;
const MODES: [(Mode, &str, &str, &str); 4] = [
    (Apps, "apps", "apps", "Applications"),
    (Files, "files", "folder", "Files"),
    (Actions, "actions", "bolt", "Actions"),
    (Clipboard, "clipboard", "content_paste", "Clipboard"),
];
fn mode_id(m: Mode) -> &'static str {
    MODES.iter().find(|x| x.0 == m).map_or("all", |x| x.1)
}

enum Row {
    Head(&'static str),
    Hint(&'static str),
    Hit(Hit),
}
#[derive(Clone)]
struct Hit {
    key: String,
    icon: String,
    name: String,
    sub: String,
    tag: &'static str,
    big: bool,
    run: Do,
}
#[derive(Clone)]
enum Do {
    App(Rc<Entry>, Option<usize>),
    /// A command of the shell
    Call(Vec<&'static str>),
    Power(&'static str),
    Copy(String),
    Clip(String),
    Open(String),
}
impl Row {
    fn hit(&self) -> Option<&Hit> {
        if let Row::Hit(h) = self { Some(h) } else { None }
    }
    fn height(&self) -> f32 {
        match self {
            Row::Head(_) => 28.,
            Row::Hint(_) => 56.,
            Row::Hit(h) => if h.big { 60. } else { 42. },
        }
    }
}

pub struct State {
    mode: Mode,
    input: Input,
    /// All apps show before anything is typed
    list: bool,
    rows: Vec<Row>,
    /// Only hits then, no headers
    grid: bool,
    current: Option<usize>,
    /// The selection was moved by hand, so later results leave it alone
    moved: bool,
    scroll: f32,
    files: Vec<String>,
    folders: Vec<String>,
    sum: Option<String>,
    /// Answers for an older number are dropped
    seq: u64,
    wait: Option<RegistrationToken>,
    width: Tween,
    height: Tween,
    /// Rows that slide under a resting pointer must not take the selection
    rest: Option<(f32, f32)>,
}
impl Default for State {
    fn default() -> State {
        State { mode: All, input: Input::default(), list: false, rows: vec![], grid: false, current: None, moved: false, scroll: 0., files: vec![], folders: vec![], sum: None, seq: 0, wait: None, width: Tween::still(0.), height: Tween::still(0.), rest: None }
    }
}
impl State {
    fn circles(&self) -> bool {
        self.mode == All && self.input.text.is_empty() && !self.list
    }
    fn hit(&self) -> Option<&Hit> {
        self.rows.get(self.current?)?.hit()
    }
    fn content(&self) -> f32 {
        if self.grid { self.rows.len().div_ceil(COLUMNS) as f32 * CELL } else { self.rows.iter().map(Row::height).sum() }
    }
}

const PILL: f32 = 56.;
const GAP: f32 = 10.;
const PAD: f32 = 28.;
const COLUMNS: usize = 6;
const CELL: f32 = 108.;
/// Left, top and width of the open card on the screen, and how high the results may get
fn place(a: &App, out: &str) -> (f32, f32, f32, f32) {
    let o = a.out(out);
    let w = (a.store.num("spotlight", "width", 680.) as f32).min(o.w as f32 - 48.);
    let y = (o.h as f32 * a.store.num("spotlight", "topPercent", 22.) as f32 / 100.).round();
    (((o.w as f32 - w) / 2.).round(), y, w, (o.h as f32 - y - PILL - 96.).clamp(120., 440.))
}
fn is_open(a: &App) -> bool {
    a.popup() == "Spotlight"
}

pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["toggle"] | ["toggleMode", _] | ["close"] if is_open(a) => a.close_popup(),
        ["close"] => {}
        ["toggle"] => open(a, "all", ""),
        ["toggleMode", m] | ["open", m] => open(a, m, ""),
        ["open", m, q] => open(a, m, q),
        _ => return None,
    }
    Some(String::new())
}
fn open(a: &mut App, mode: &str, query: &str) {
    a.s.apps.refresh();
    let out = a.focused_output();
    let (x, y, w, body) = place(a, &out);
    let size = ((w + 2. * PAD) as u32, (PILL + body + 2. * PAD) as u32);
    let spec = Spec { size, margin: ((y - PAD) as i32, 0, 0, (x - PAD) as i32), fade: 120, ..Spec::layer("Spotlight", &out, view).keys(key) };
    a.open_popup(spec, 0., Some(|a| {
        a.s.spotlight.seq += 1;
        let mut t = a.s.spotlight.wait.take();
        a.cancel(&mut t);
        a.cursor(CursorIcon::Default);
    }));
    let mode = MODES.iter().find(|m| m.1 == mode).map_or(All, |m| m.0);
    let input = Input { from: None, ..Input::new(query) };
    let list = a.store.bool("spotlight", "list", false);
    a.s.spotlight = State { mode, input, list, seq: a.s.spotlight.seq, ..State::default() };
    refresh(a);
    // Opens at its size, without growing into it
    let (w, h) = target(a, w, body);
    let s = &mut a.s.spotlight;
    (s.width, s.height) = (Tween::still(w), Tween::still(h));
}
fn target(a: &App, full: f32, body: f32) -> (f32, f32) {
    let s = &a.s.spotlight;
    let w = if s.circles() { full - MODES.len() as f32 * (PILL + GAP) } else { full };
    let h = if s.grid { (s.content().max(CELL) + 20.).min(body) } else if s.rows.is_empty() { 0. } else { (s.content() + 16.).min(body) };
    (w, h)
}
fn set_mode(a: &mut App, m: Mode) {
    a.s.spotlight.mode = m;
    refresh(a);
}

// ---- searching
/// The text or the mode changed
fn refresh(a: &mut App) {
    let s = &mut a.s.spotlight;
    s.seq += 1;
    s.sum = None;
    let (q, mode, seq) = (s.input.text.trim().to_string(), s.mode, s.seq);
    let files = !q.is_empty() && (mode == Files || mode == All && q.chars().count() > 1);
    // Files found before stay while they still fit, so the list doesn't flicker while typing.
    let low = q.to_lowercase();
    let keep = |p: &String| files && split(p).1.to_lowercase().contains(&low);
    s.files.retain(keep);
    s.folders.retain(keep);
    let mut t = s.wait.take();
    a.cancel(&mut t);
    if mode == Clipboard {
        crate::clip::refresh(a);
    }
    rebuild(a, true);
    let sum = if mode == All { expression(&q) } else { None };
    if !files && sum.is_none() {
        return;
    }
    // Not for every key while typing fast
    a.s.spotlight.wait = Some(a.after(if sum.is_some() { 50 } else { 80 }, move |a| {
        a.s.spotlight.wait = None;
        if let Some(e) = sum {
            a.bg(move || output(&["timeout", "3", "env", "LC_ALL=C.UTF-8", "qalc", "-t", &e]), move |a, (t, ok)| {
                let t = t.trim().replace('−', "-").replace(['\u{2009}', '\u{202f}', '\u{a0}'], " ");
                if a.s.spotlight.seq == seq && ok && !t.is_empty() {
                    a.s.spotlight.sum = Some(t);
                    rebuild(a, true);
                }
            });
        }
        if files {
            let n = if mode == Files { ["25", "10"] } else { ["5", "3"] };
            find(a, "file", n[0], &q, |s| &mut s.files);
            find(a, "dir", n[1], &q, |s| &mut s.folders);
        }
    }));
}
fn find(a: &mut App, kind: &'static str, limit: &'static str, q: &str, list: fn(&mut State) -> &mut Vec<String>) {
    let (seq, q) = (a.s.spotlight.seq, q.to_string());
    a.bg(move || {
        let t = output(&["timeout", "4", "dsearch", "search", "--json", "--fuzzy", "-n", limit, "-t", kind, "--", &q]).0;
        let v: Value = serde_json::from_str(&t).unwrap_or_default();
        v["hits"].as_array().into_iter().flatten().filter_map(|h| h["id"].as_str().map(String::from)).collect::<Vec<_>>()
    }, move |a, l| if a.s.spotlight.seq == seq {
        *list(&mut a.s.spotlight) = l;
        rebuild(a, false);
    });
}
pub fn clip_ready(a: &mut App) {
    if is_open(a) && a.s.spotlight.mode == Clipboard {
        rebuild(a, false);
    }
}
fn wants_grid(a: &App) -> bool {
    let m = a.s.spotlight.mode;
    a.store.get("spotlight", "views")[mode_id(m)].as_str().unwrap_or(if m == Apps { "grid" } else { "list" }) == "grid"
}
fn rebuild(a: &mut App, reset: bool) {
    let old = if reset || !a.s.spotlight.moved { None } else { a.s.spotlight.hit().map(|h| h.key.clone()) };
    let mut rows = build(a);
    if a.theme.kit == Kit::Omarchy {
        // Walker shows a name and nothing else.
        for r in &mut rows {
            if let Row::Hit(h) = r {
                if h.tag == "Application" {
                    (h.sub, h.tag) = (String::new(), "");
                }
            }
        }
    }
    // Hints always use the list
    let grid = wants_grid(a) && rows.iter().any(|r| r.hit().is_some());
    if grid {
        rows.retain(|r| r.hit().is_some());
    }
    let s = &mut a.s.spotlight;
    let find = |f: &dyn Fn(&Hit) -> bool| rows.iter().position(|r| r.hit().is_some_and(f));
    s.current = old.as_ref().and_then(|k| find(&|h| h.key == *k)).or_else(|| find(&|_| true));
    (s.rows, s.grid) = (rows, grid);
    if reset {
        (s.scroll, s.moved) = (0., false);
    }
    a.redraw("Spotlight");
}
fn build(a: &mut App) -> Vec<Row> {
    let q = a.s.spotlight.input.text.trim().to_string();
    let mut out = vec![];
    let off: Vec<String> = a.store.get("spotlight", "off").as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
    let all = matches!(a.s.spotlight.mode, All);
    let mut add = |title: &'static str, l: Vec<Hit>| if !l.is_empty() && !(all && off.iter().any(|o| o == title)) {
        out.push(Row::Head(title));
        out.extend(l.into_iter().map(Row::Hit));
    };
    let hits = |l: &[String], folder: bool| l.iter().map(|p| file(p, folder)).collect::<Vec<_>>();
    let hint;
    match a.s.spotlight.mode {
        Apps => {
            add("Applications", apps(a, &q));
            hint = "No matching applications";
        }
        Files => {
            add("Folders", hits(&a.s.spotlight.folders, true));
            add("Files", hits(&a.s.spotlight.files, false));
            hint = if q.is_empty() { "Type to search your files" } else if crate::apps::on_path("dsearch") { "No matching files" } else { "File search needs dsearch" };
        }
        Actions => {
            add("Actions", actions(&q));
            hint = "No matching actions";
        }
        Clipboard => {
            let Some(l) = &a.s.clip.entries else { return out };
            let low = q.to_lowercase();
            add("Clipboard History", l.iter().filter(|e| low.is_empty() || e.text.to_lowercase().contains(&low)).take(crate::clip::SHOWN).map(|e| Hit {
                key: format!("clip:{}", e.id),
                icon: if e.image { "material:image" } else { "material:notes" }.into(),
                name: if e.text.is_empty() { "Empty".into() } else { e.text.clone() },
                sub: String::new(),
                tag: "Copy",
                big: false,
                run: Do::Clip(e.id.clone()),
            }).collect());
            hint = "Nothing in the clipboard history";
        }
        All => {
            if q.is_empty() {
                if a.s.spotlight.list {
                    out.extend(apps(a, "").into_iter().map(Row::Hit));
                }
                return out;
            }
            let more = q.chars().count() > 1;
            let mut apps = apps(a, &q);
            apps.truncate(a.store.num("spotlight", "apps", 6.) as usize);
            let mut acts = if more && !off.iter().any(|o| o == "Actions") { actions(&q) } else { vec![] };
            acts.truncate(3);
            if let Some(v) = &a.s.spotlight.sum {
                add("Calculator", vec![Hit { key: "calc".into(), icon: "accessories-calculator".into(), name: v.clone(), sub: format!("{q} ="), tag: "Copy", big: true, run: Do::Copy(v.clone()) }]);
            }
            let from = if apps.is_empty() { &mut acts } else { &mut apps };
            if !from.is_empty() {
                let top = from.remove(0);
                add("Top Hit", vec![Hit { big: true, ..top }]);
            }
            add("Applications", apps);
            add("Actions", acts);
            if more {
                add("Settings", pages(&q));
            }
            add("Folders", hits(&a.s.spotlight.folders, true));
            add("Files", hits(&a.s.spotlight.files, false));
            let url = a.store.str("spotlight", "webSearchUrl", "https://www.google.com/search?q=%s").replace("%s", &encode(&q));
            add("Web", vec![Hit { key: "web".into(), icon: "material:travel_explore".into(), name: q, sub: "Search the web".into(), tag: "Browser", big: false, run: Do::Open(url) }]);
            return out;
        }
    }
    if out.is_empty() {
        out.push(Row::Hint(hint));
    }
    out
}
/// Best first: the name, the start of a word, anywhere in the name, then keywords
pub fn score(e: &Entry, q: &str) -> u32 {
    let name = e.name.to_lowercase();
    if name == q {
        5
    } else if name.starts_with(q) {
        4
    } else if name.split([' ', '-', '_', '.']).any(|w| w.starts_with(q)) {
        3
    } else if name.contains(q) {
        2
    } else {
        (e.generic.to_lowercase().contains(q) || e.keywords.iter().any(|k| k.to_lowercase().starts_with(q))) as u32
    }
}
fn apps(a: &App, q: &str) -> Vec<Hit> {
    let q = q.to_lowercase();
    let own: Vec<Hit> = [
        ("settings", "Settings", "preferences-system", vec!["settings", "open", ""]),
        ("monitor", "Activity Monitor", "utilities-system-monitor", vec!["apps", "monitor"]),
        ("notes", "Notes", "accessories-text-editor", vec!["notes", "open"]),
    ].into_iter().filter(|c| c.1.to_lowercase().contains(&q)).map(|c| Hit { key: format!("core:{}", c.0), icon: c.2.into(), name: c.1.into(), sub: String::new(), tag: "Application", big: false, run: Do::Call(c.3) }).collect();
    let app = |e: &Rc<Entry>| Hit {
        key: format!("app:{}", e.id),
        icon: if e.icon.is_empty() { e.id.clone() } else { e.icon.clone() },
        name: e.name.clone(),
        sub: if e.comment.is_empty() { e.generic.clone() } else { e.comment.clone() },
        tag: "Application",
        big: false,
        run: Do::App(e.clone(), None),
    };
    // The list is sorted by name, and sorting keeps that order among equals.
    let all = a.s.apps.list.iter().filter(|e| !e.hidden);
    if q.is_empty() {
        let mut l: Vec<Hit> = all.map(app).chain(own).collect();
        l.sort_by_cached_key(|h| h.name.to_lowercase());
        return l;
    }
    let mut found: Vec<(u32, &Rc<Entry>)> = all.map(|e| (score(e, &q), e)).filter(|s| s.0 > 0).collect();
    found.sort_by_key(|(s, e)| std::cmp::Reverse((*s, a.store.num("usage", &e.id, 0.) as u64)));
    let mut l: Vec<Hit> = found.iter().map(|f| app(f.1)).collect();
    if q.chars().count() > 2 {
        for &(_, e) in found.iter().take(3) {
            l.extend(e.actions.iter().enumerate().take(3).map(|(i, x)| Hit { key: format!("action:{}:{}", e.id, x.name), icon: if x.icon.is_empty() { e.icon.clone() } else { x.icon.clone() }, name: x.name.clone(), sub: e.name.clone(), tag: "Action", big: false, run: Do::App(e.clone(), Some(i)) }));
        }
    }
    // One of ours whose name starts with the query goes before looser matches.
    let starts = |h: &Hit| h.name.to_lowercase().starts_with(&q);
    let rank = |h: &Hit| match (starts(h), h.key.starts_with("core:")) { (true, false) => 0, (true, true) => 1, (false, false) => 2, _ => 3 };
    l.extend(own);
    l.sort_by_cached_key(rank);
    l
}
fn pages(q: &str) -> Vec<Hit> {
    let q = q.to_lowercase();
    [
        ("wallpaper", "Wallpaper", "material:wallpaper", "background picture desktop"),
        ("appearance", "Appearance", "material:contrast", "dark light accent colour color motion"),
        ("dock", "Dock", "material:dock_to_bottom", "icons size"),
        ("notifications", "Notifications", "material:notifications", "focus do not disturb"),
        ("lock", "Lock Screen", "material:lock", "sleep idle password"),
        ("weather", "Weather & Clock", "material:partly_cloudy_day", "city temperature time 24"),
        ("display", "Displays", "material:light_mode", "brightness night shift monitor resolution scale mirror"),
        ("windows", "Windows", "material:web_asset", "rules floating"),
    ].into_iter().filter(|p| p.1.to_lowercase().contains(&q) || p.3.contains(&q)).take(3).map(|p| Hit { key: format!("setting:{}", p.0), icon: p.2.into(), name: p.1.into(), sub: String::new(), tag: "Setting", big: false, run: Do::Call(vec!["settings", "open", p.0]) }).collect()
}
fn actions(q: &str) -> Vec<Hit> {
    let q = q.to_lowercase();
    // Restart, Shut Down and Log Out ask first, in the logo menu's dialog.
    let all: [(&str, &str, &str, &[&str], Do); 12] = [
        ("do:theme", "material:contrast", "Toggle Dark Mode", &["light mode", "theme"], Do::Call(vec!["look", "toggle"])),
        ("do:night", "material:nightlight", "Toggle Night Shift", &["night mode"], Do::Call(vec!["night", "toggle"])),
        ("do:dnd", "material:do_not_disturb_on", "Toggle Do Not Disturb", &["focus", "notifications"], Do::Call(vec!["notifications", "focus"])),
        ("do:shot", "material:screenshot_region", "Take Screenshot", &["capture", "record"], Do::Call(vec!["screenshot", "toolbar"])),
        ("do:shotfull", "material:screenshot_monitor", "Capture Entire Screen", &["screenshot"], Do::Call(vec!["screenshot", "screen"])),
        ("do:cleanup", "material:apps", "Clean Up Desktop", &["arrange", "tidy", "sort"], Do::Call(vec!["desktop", "cleanUp"])),
        ("do:wallpaper", "material:wallpaper", "Change Wallpaper", &["background"], Do::Call(vec!["settings", "open", "wallpaper"])),
        ("power:lock", "material:lock", "Lock Screen", &["lock"], Do::Call(vec!["lock", "lock"])),
        ("power:suspend", "material:bedtime", "Sleep", &["suspend", "sleep"], Do::Power("suspend")),
        ("power:restart", "material:restart_alt", "Restart", &["reboot", "restart"], Do::Call(vec!["logoMenu", "ask", "restart"])),
        ("power:shutdown", "material:power_settings_new", "Shut Down", &["power off", "shutdown"], Do::Call(vec!["logoMenu", "ask", "shutdown"])),
        ("power:logout", "material:logout", "Log Out", &["log out", "quit"], Do::Call(vec!["logoMenu", "ask", "logout"])),
    ];
    all.into_iter().filter(|x| x.2.to_lowercase().contains(&q) || x.3.iter().any(|k| k.starts_with(&q))).map(|x| Hit { key: x.0.into(), icon: x.1.into(), name: x.2.into(), sub: if x.0.starts_with("do:") { "System" } else { "Power" }.into(), tag: "Action", big: false, run: x.4 }).collect()
}
pub fn split(path: &str) -> (&str, &str) {
    let p = path.trim_end_matches('/').rsplit_once('/').unwrap_or(("", path));
    (if p.0.is_empty() { "/" } else { p.0 }, p.1)
}
pub fn file_icon(name: &str, folder: bool) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        _ if folder => "folder",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg" | "bmp" | "avif" => "image-x-generic",
        "mp4" | "mkv" | "webm" | "mov" | "avi" => "video-x-generic",
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" => "audio-x-generic",
        "zip" | "tar" | "gz" | "xz" | "zst" | "7z" | "rar" => "package-x-generic",
        "pdf" => "application-pdf",
        "doc" | "docx" | "odt" | "rtf" => "x-office-document",
        "xls" | "xlsx" | "ods" | "csv" => "x-office-spreadsheet",
        "ppt" | "pptx" | "odp" => "x-office-presentation",
        _ => "text-x-generic",
    }
}
fn file(path: &str, folder: bool) -> Hit {
    let (dir, name) = split(path);
    let icon = file_icon(name, folder);
    let sub = match dir.strip_prefix(&sys::home()) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
        _ => dir.into(),
    };
    Hit { key: format!("file:{path}"), icon: icon.into(), name: name.into(), sub, tag: if folder { "Folder" } else { "File" }, big: false, run: Do::Open(path.into()) }
}
fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// What qalc should work out, when the text reads as maths or a unit conversion
fn expression(q: &str) -> Option<String> {
    let q = q.trim().to_lowercase();
    let digit = |c: char| c.is_ascii_digit();
    if q.len() > 120 || !q.contains(digit) {
        return None;
    }
    // "10 km to miles", "100 usd in eur"
    let words: Vec<&str> = q.split_whitespace().collect();
    let unit = |s: &str| s.starts_with(|c: char| c.is_ascii_lowercase() || "°µ".contains(c)) && s.chars().all(|c| c.is_ascii_alphanumeric() || "°µ/^".contains(c));
    if let [first, .., via, to] = words[..] {
        let at = first.find(|c: char| !digit(c) && !".,".contains(c)).unwrap_or(first.len());
        let (n, glued) = first.split_at(at);
        let from = match words.len() { 3 => glued, 4 if glued.is_empty() => words[1], _ => "" };
        if !n.is_empty() && ["to", "in", "ke"].contains(&via) && unit(from) && unit(to) {
            // "-": no mixed units like "6 mi + 376 yd"
            return Some(format!("{} {from} to -{to}", decimal(n)));
        }
    }
    let mut q = q.replace('×', "*").replace('÷', "/");
    // "3 x 4" and "20% of 50"
    let c: Vec<char> = q.chars().collect();
    q = c.iter().enumerate().map(|(i, &ch)| {
        let before = c[..i].iter().rev().find(|c| **c != ' ').is_some_and(|c| digit(*c) || *c == ')');
        let after = c[i + 1..].iter().find(|c| **c != ' ').is_some_and(|c| digit(*c) || *c == '(');
        if ch == 'x' && before && after { '*' } else { ch }
    }).collect();
    if let Some((x, y)) = q.split_once('%') {
        if let Some(rest) = y.trim_start().strip_prefix("of ") {
            q = format!("{x}%*{}", rest.trim_start());
        }
    }
    // Only numbers, operators and known functions
    let (mut bare, mut word, mut named) = (String::new(), String::new(), false);
    for ch in q.chars().chain([' ']) {
        if ch.is_alphabetic() {
            word.push(ch);
            continue;
        }
        if !word.is_empty() {
            if !["sqrt", "cbrt", "sin", "cos", "tan", "asin", "acos", "atan", "log", "ln", "exp", "abs", "pi", "e"].contains(&word.as_str()) {
                return None;
            }
            named = true;
            word.clear();
        }
        bare.push(ch);
    }
    let bare: String = bare.chars().filter(|c| *c != ' ').collect();
    if !bare.chars().all(|c| digit(c) || ".,+-*/^%()!".contains(c)) || bare.ends_with(['+', '-', '*', '/', '^', '(', '.', ',']) && !q.ends_with(char::is_alphabetic) {
        return None;
    }
    let parts: Vec<&str> = q.split('-').collect();
    if parts.len() == 3 && parts.iter().all(|p| (1..5).contains(&p.len()) && p.chars().all(digit)) {
        return None; // a date
    }
    let v: Vec<char> = bare.chars().collect();
    if !named && !v.windows(2).any(|w| (digit(w[0]) || ")%!".contains(w[0])) && "+-*/^%!".contains(w[1])) {
        return None;
    }
    let q = decimal(&q);
    // A leading dash would read as an option of qalc.
    Some(if q.starts_with('-') { format!("0{q}") } else { q })
}
fn decimal(s: &str) -> String {
    if s.contains('.') { s.replace(',', "") } else { s.replace(',', ".") }
}

// ---- acting on the selection
fn activate(a: &mut App, i: Option<usize>, reveal: bool) {
    let Some(h) = i.and_then(|i| a.s.spotlight.rows.get(i)).and_then(Row::hit).cloned() else { return };
    a.close_popup();
    match h.run {
        Do::App(e, action) => a.launch(&e, action),
        Do::Call(c) => shell(a, &c),
        Do::Power(p) => sys::power(a, p),
        Do::Copy(t) => {
            crate::clip::copy(t);
            crate::clip::toast(a, "Copied to clipboard", "");
        }
        Do::Clip(id) => crate::clip::restore(a, &id),
        Do::Open(p) if reveal && h.key.starts_with("file:") => sys::open_path(a, split(&p).0),
        Do::Open(p) => sys::open_path(a, &p),
    }
}
/// Where a row or cell is within the list
fn spot(s: &State, i: usize) -> (f32, f32) {
    if s.grid { ((i / COLUMNS) as f32 * CELL, CELL) } else { (s.rows[..i].iter().map(Row::height).sum(), s.rows[i].height()) }
}
/// Height of the visible part of the list
fn shown(s: &State) -> f32 {
    s.height.to - if s.grid { 16. } else { 12. }
}
fn step(a: &mut App, d: i32) {
    let s = &mut a.s.spotlight;
    let Some(c) = s.current else { return };
    let mut n = c as i32 + d;
    while s.rows.get(n as usize).is_some_and(|r| r.hit().is_none()) {
        n += d.signum();
    }
    if n < 0 || n as usize >= s.rows.len() {
        if d < 0 && !s.grid {
            s.scroll = 0.;
        }
        return;
    }
    (s.current, s.moved) = (Some(n as usize), true);
    let (y, h) = spot(s, n as usize);
    // The first hit brings its header along
    let y0 = if !s.grid && n <= 1 { 0. } else { y };
    s.scroll = s.scroll.min(y0).max(y + h - shown(s));
}
fn cycle(a: &mut App, d: i32) {
    let l = [All, Apps, Files, Actions, Clipboard];
    let i = l.iter().position(|m| *m == a.s.spotlight.mode).unwrap() as i32;
    set_mode(a, l[((i + d + 5) % 5) as usize]);
}
fn toggle_view(a: &mut App) {
    if a.s.spotlight.circles() {
        return;
    }
    let to = if wants_grid(a) { "list" } else { "grid" };
    let mut v = a.store.get("spotlight", "views").clone();
    if !v.is_object() {
        v = json!({});
    }
    v[mode_id(a.s.spotlight.mode)] = to.into();
    a.set("spotlight", "views", v);
    rebuild(a, false);
    let (_, _, w, body) = place(a, &a.focused_output());
    let (_, h) = target(a, w, body);
    a.s.spotlight.height = Tween::still(h);
    step(a, 0);
}
/// The rest of the name of the selected hit, when it starts with the text
fn ghost(s: &State) -> Option<String> {
    let h = s.hit().filter(|h| h.key != "web" && !s.input.text.is_empty())?;
    let n = s.input.text.chars().count();
    let head: String = h.name.chars().take(n).collect();
    (head.to_lowercase() == s.input.text.to_lowercase()).then(|| h.name.chars().skip(n).collect())
}
fn key(a: &mut App, _: u32, k: &Key) {
    let s = &a.s.spotlight;
    let (empty, down) = (s.input.text.is_empty(), if s.grid { COLUMNS as i32 } else { 1 });
    match k.sym {
        K::Escape if empty => return a.close_popup(),
        K::Escape => {
            a.s.spotlight.input.clear();
            return refresh(a);
        }
        // A held Enter does nothing
        K::Return | K::KP_Enter => return if !k.repeat { activate(a, a.s.spotlight.current, k.ctrl) },
        K::Down if s.circles() => return set_mode(a, Apps),
        K::Down => return step(a, down),
        K::Up => return step(a, -down),
        K::Tab => match ghost(s).filter(|g| !g.is_empty()) {
            Some(g) => {
                let i = &mut a.s.spotlight.input;
                *i = Input { from: None, ..Input::new(&(std::mem::take(&mut i.text) + &g)) };
                return refresh(a);
            }
            None => return cycle(a, 1),
        },
        K::ISO_Left_Tab => return cycle(a, -1),
        K::BackSpace if empty && s.mode != All => return set_mode(a, All),
        K::Left | K::Right if s.grid && !k.ctrl && !k.shift => return step(a, if k.sym == K::Left { -1 } else { 1 }),
        K::g if k.ctrl => return toggle_view(a),
        K::j | K::n if k.ctrl => return step(a, down),
        K::k | K::p if k.ctrl => return step(a, -down),
        K::_1 | K::_2 | K::_3 | K::_4 if k.ctrl => return set_mode(a, MODES[(k.sym.raw() - K::_1.raw()) as usize].0),
        _ => {}
    }
    let old = a.s.spotlight.input.text.clone();
    if a.s.spotlight.input.key(k) && a.s.spotlight.input.text != old {
        refresh(a);
    }
}

// ---- drawing
const TEXT: Font = font(23.);
/// Icon, glyph, or the first letter when there is neither
fn icon(ui: &mut Ui, b: R, h: &Hit, smaller: f32) {
    let g = h.icon.starts_with("material:");
    if !ui.icon(if g { b.inset(smaller / 2.) } else { b }, &h.icon, 1.) {
        let first: String = h.name.chars().take(1).flat_map(char::to_uppercase).collect();
        ui.text(b, &first, font(b.w * 0.55).bold(), Al::Center);
    }
}
fn thumb(a: &App, h: &Hit) -> Option<Img> {
    match &h.run {
        Do::Clip(id) => a.s.clip.thumbs.get(id).cloned(),
        _ => None,
    }
}
fn hover(a: &mut App, i: usize, e: Ev) {
    let s = &mut a.s.spotlight;
    match e.what {
        What::Move => {
            let old = s.rest.replace((e.x, e.y));
            if old.is_some_and(|o| o != (e.x, e.y)) && s.current != Some(i) {
                (s.current, s.moved) = (Some(i), true);
                a.redraw("Spotlight");
            }
        }
        What::Release(1, true) => activate(a, Some(i), a.wl.mods.ctrl),
        _ => {}
    }
}
fn view(a: &mut App, ui: &mut Ui) {
    let (_, _, full, body) = place(a, &ui.out);
    ui.resize(full + 2. * PAD, PILL + body + 2. * PAD);
    let th = ui.th;
    let (dim, mark) = (th.ink.a(0.55), th.ink.a(if th.light { 0.09 } else { 0.13 }));
    let (tw, tb) = target(a, full, body);
    let s = &mut a.s.spotlight;
    s.width.go(tw, 200, Ease::Out);
    s.height.go(tb, 160, Ease::Out);
    let (w, bh) = (ui.tween(&a.s.spotlight.width.clone()), ui.tween(&a.s.spotlight.height.clone()));
    let card = r(PAD, PAD, w.round(), PILL + bh.round());
    let circles = a.s.spotlight.circles();
    let slot = |i: usize| r(PAD + full - (MODES.len() - i) as f32 * (PILL + GAP) + GAP, PAD, PILL, PILL);
    let mut solid = vec![card];
    if circles && w <= tw + 1. {
        for (i, (mode, _, glyph, label)) in MODES.into_iter().enumerate() {
            let b = slot(i);
            solid.push(b);
            ui.panel(b, PILL / 2.);
            if ui.click(b, move |a| set_mode(a, mode)) {
                ui.c.rect(b, PILL / 2., mark);
                let t = r(b.x - 30., b.bottom() + 6., PILL + 60., 18.);
                for (dx, dy) in [(-1., 0.), (1., 0.), (0., -1.), (0., 1.)] {
                    ui.text(r(t.x + dx, t.y + dy, t.w, t.h), label, font(12.).color(Col::BLACK.a(0.3)), Al::Center);
                }
                ui.text(t, label, font(12.).color(Col::WHITE), Al::Center);
            }
            ui.glyph(b, glyph, 24., th.ink);
        }
    }
    ui.input_only(solid);
    ui.panel(card, PILL / 2.);
    ui.hover(card);

    // The text field
    let s = &a.s.spotlight;
    let (lead, hold) = MODES.iter().find(|m| m.0 == s.mode).map_or(("search", if th.kit == Kit::Omarchy { "Search…" } else { "Spotlight Search" }.into()), |m| (m.2, format!("Search {}", m.3)));
    ui.glyph(r(card.x + 18., card.y, 26., PILL), lead, 26., dim);
    let mut right = card.right() - 14.;
    if let Some(h) = s.hit().filter(|_| !s.input.text.is_empty()) {
        let b = r(right - 34., card.y + 11., 34., 34.);
        match thumb(a, h) {
            Some(t) => ui.c.image(&t, b, 6., 1.),
            None => icon(ui, b, h, 8.),
        }
        right -= 42.;
    }
    if !circles {
        let b = r(right - 34., card.y + 11., 34., 34.);
        if ui.click(b, toggle_view) {
            ui.c.rect(b, 10., mark);
        }
        ui.glyph(b, if wants_grid(a) { "view_list" } else { "grid_view" }, 22., dim);
        right -= 34.;
    }
    let line = r(card.x + 56., card.y, right - 12. - card.x - 56., PILL);
    let typed = ui.width(&format!("{}|", s.input.text), TEXT) - ui.width("|", TEXT);
    if let Some(g) = ghost(s).filter(|_| typed < line.w - 40.) {
        ui.text(r(line.x + typed + 1., line.y, line.w - typed - 1., PILL), &format!("{g} — Open"), TEXT.color(dim), Al::Left);
    }
    ui.input_text(line, &s.input, &hold, TEXT, true);
    let over = r(line.x - 12., line.y, line.w + 12., PILL);
    ui.enter(over, |a, on| a.cursor(if on { CursorIcon::Text } else { CursorIcon::Default }));
    ui.on(over, move |a, e| point(a, e, line));

    if bh < 1. || a.s.spotlight.rows.is_empty() {
        return;
    }
    ui.c.rect(r(card.x + 18., card.y + PILL - 1., card.w - 36., 1.), 0., th.edge.a(th.edge.3 * 0.6));
    let s = &a.s.spotlight;
    let grid = s.grid;
    let area = r(PAD + 10., card.y + PILL + if grid { 8. } else { 6. }, full - 20., (bh - if grid { 16. } else { 12. }).max(0.)).and(card);
    let max = (s.content() - shown(s)).max(0.);
    let top = s.scroll.clamp(0., max);
    ui.set_clip(Some((area, 0.)));
    ui.list(area, move |a, dy| {
        a.s.spotlight.scroll = (top + dy).clamp(0., max);
        a.redraw("Spotlight");
    });
    // New icons are read from disk. After a while the frame goes out and the rest follows.
    let mut spent = Duration::ZERO;
    let mut y = area.y - top;
    let cw = (area.w / COLUMNS as f32).floor();
    for (i, row) in s.rows.iter().enumerate() {
        let b = if grid { r(area.x + (i % COLUMNS) as f32 * cw, area.y - top + (i / COLUMNS) as f32 * CELL, cw, CELL) } else { r(area.x, y, area.w, row.height()) };
        y += b.h;
        if b.bottom() <= area.y {
            continue;
        }
        if b.y >= area.bottom() {
            break;
        }
        let h = match row {
            Row::Head(t) => {
                ui.text(r(b.x + 10., b.bottom() - 21., b.w - 10., 16.), t, font(12.).semi().color(dim), Al::Left);
                continue;
            }
            Row::Hint(t) => {
                ui.text(b, t, font(14.).semi().color(dim), Al::Center);
                continue;
            }
            Row::Hit(h) => h,
        };
        let on = s.current == Some(i);
        ui.on(b, move |a, e| hover(a, i, e));
        let mut picture = |ui: &mut Ui, b: R, less: f32| match thumb(a, h) {
            Some(t) => ui.c.image(&t, b, b.w * 0.18, 1.),
            None if spent > Duration::from_millis(14) => ui.again(),
            None => {
                let t = Instant::now();
                icon(ui, b, h, less);
                spent += t.elapsed();
            }
        };
        if grid {
            let c = b.inset(3.);
            if on {
                ui.c.rect(c, 16., mark);
            }
            picture(ui, r(c.cx() - 27., c.y + 10., 54., 54.), 0.);
            ui.text(r(c.x + 6., c.y + 71., c.w - 12., 16.), &h.name, font(12.), Al::Center);
            continue;
        }
        if on && th.kit == Kit::Omarchy {
            ui.c.rect(r(b.x, b.y + 4., 3., b.h - 8.), 0., th.primary);
        }
        if on {
            ui.c.rect(b, 12., mark);
        }
        let z = if h.big { 42. } else { 28. };
        picture(ui, r(b.x + 10., b.cy() - z / 2., z, z), if h.big { 10. } else { 6. });
        let tw = ui.width(h.tag, font(12.)) + if on { 22. } else { 2. };
        ui.text(r(b.right() - 12. - tw, b.y, tw, b.h), h.tag, font(12.).color(dim), Al::Left);
        if on {
            ui.glyph(r(b.right() - 27., b.y, 15., b.h), "keyboard_return", 15., dim);
        }
        let (f, g) = if h.big { (font(17.).semi(), font(13.).color(dim)) } else { (font(14.).medium(), font(11.).color(dim)) };
        let x = b.x + 10. + z + 12.;
        let w = b.right() - 12. - tw - 12. - x;
        let (fh, gh) = (f.line_height(), if h.sub.is_empty() { 0. } else { g.line_height() });
        let t = b.cy() - (fh + gh) / 2.;
        ui.text(r(x, t, w, fh), &h.name, f, Al::Left);
        ui.text(r(x, t + fh, w, gh), &h.sub, g, Al::Left);
    }
    ui.set_clip(None);
}
/// Mouse in the text: click, drag, double click for everything
fn point(a: &mut App, e: Ev, line: R) {
    if !matches!(e.what, What::Press(1) | What::Drag) {
        return;
    }
    let text = a.s.spotlight.input.text.clone();
    let (at, from) = (a.s.spotlight.input.at, a.s.spotlight.input.from);
    let t = &mut a.gfx().text;
    let bar = t.width("|", TEXT);
    let ends: Vec<f32> = std::iter::once(0).chain(text.char_indices().map(|(i, c)| i + c.len_utf8())).map(|n| t.width(&format!("{}|", &text[..n]), TEXT) - bar).collect();
    let x = e.x - line.x + (ends[at] + 2. - line.w).max(0.);
    let n = ends.windows(2).position(|w| x < (w[0] + w[1]) / 2.).unwrap_or(ends.len() - 1);
    let i = &mut a.s.spotlight.input;
    i.at = n;
    i.from = if e.what == What::Drag { Some(from.unwrap_or(at)).filter(|f| *f != n) } else { None };
    a.redraw("Spotlight");
}
#[cfg(test)]
mod tests {
    #[test]
    fn sums() {
        let e = |q| super::expression(q).unwrap_or_default();
        assert_eq!(e("2+2"), "2+2");
        assert_eq!(e("3 x 4"), "3 * 4");
        assert_eq!(e("20% of 50"), "20%*50");
        assert_eq!(e("10 km to miles"), "10 km to -miles");
        assert_eq!(e("10km to miles"), "10 km to -miles");
        assert_eq!(e("sqrt(16)"), "sqrt(16)");
        assert_eq!(e("2*pi"), "2*pi");
        assert_eq!(e("1,5+2"), "1.5+2");
        assert_eq!(e("-3+5"), "0-3+5");
        for no in ["2+", "12", "2026-12-25", "firefox 3", "7zip", "mp3", "3d"] {
            assert_eq!(e(no), "", "{no}");
        }
    }
}
