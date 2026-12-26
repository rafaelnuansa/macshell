//! Notifications: the D-Bus server, the history and the banners
use crate::{app::{App, Spec, Tx}, gfx::*, ui::*};
use cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping, Weight, Wrap};
use serde::de::{Deserialize, Deserializer, Error, IgnoredAny, SeqAccess, Visitor};
use serde_json::{Value, json};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, shell::wlr_layer::{Anchor, Layer}};
use tiny_skia::Pixmap;
use std::{collections::HashMap, path::Path, rc::Rc, sync::atomic::{AtomicU32, Ordering}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use zbus::zvariant::{Signature, Type};

const IFACE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const HISTORY: usize = 100; // without a setting
const PICTURES: usize = 30; // older entries lose theirs, to save memory
const THUMB: u32 = 80;
// Why a notification closed, as in the specification
const EXPIRED: u32 = 1;
pub const DISMISSED: u32 = 2;
const BY_APP: u32 = 3;

#[derive(Default)]
pub struct Data {
    pub uid: u64,
    pub id: u32, // on D-Bus; 0 for our own and those of earlier runs
    pub time: i64, // ms
    app_name: String,
    entry: String,
    icon_name: String,
    /// Name and icon to show
    pub app: String,
    pub icon: String,
    pub title: String,
    pub body: String,
    urgency: u8,
    actions: Vec<(String, String)>,
    resident: bool,
    wait: u64, // ms on screen
    pub picture: Option<Img>,
}
impl Data {
    pub fn group(&self) -> String {
        (if self.entry.is_empty() { &self.app_name } else { &self.entry }).to_lowercase()
    }
    fn critical(&self) -> bool {
        self.urgency == 2
    }
}
pub struct Note {
    pub data: Rc<Data>,
    /// Stays in the history
    pub kept: bool,
    popup: bool,
    live: bool, // the app can still get its actions
    timer: Option<RegistrationToken>,
}
#[derive(Default)]
pub struct State {
    /// Newest first
    pub notes: Vec<Note>,
    next: u64,
    saving: Option<RegistrationToken>,
    win: u32,
    cards: Vec<Card>,
    /// The group under the pointer, whose countdown waits
    hover: Option<String>,
    drag: Option<(u64, f32, bool)>, // card, start, moved
    wheel: Option<(u64, Instant)>,
    settle: Option<RegistrationToken>,
}

// ---- D-Bus
type Raw = (i32, i32, i32, bool, i32, i32, Bytes); // width, height, stride, alpha, bits, channels
/// Read in one go; a `Vec<u8>` would come byte by byte.
struct Bytes(Vec<u8>);
impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Bytes, D::Error> {
        struct V;
        impl Visitor<'_> for V {
            type Value = Bytes;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("bytes")
            }
            fn visit_bytes<E: Error>(self, b: &[u8]) -> Result<Bytes, E> {
                Ok(Bytes(b.to_vec()))
            }
        }
        d.deserialize_bytes(V)
    }
}
/// The hints that matter. zvariant's own `Value` would take 100 bytes per byte of a picture.
enum Hint {
    Str(String),
    Num(i64),
    Picture(Raw),
    Other,
}
impl Type for Hint {
    const SIGNATURE: &'static Signature = &Signature::Variant;
}
impl<'de> Deserialize<'de> for Hint {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Hint, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Hint;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a variant")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<Hint, A::Error> {
                fn next<'de, T: Deserialize<'de>, A: SeqAccess<'de>>(s: &mut A) -> Result<T, A::Error> {
                    s.next_element()?.ok_or_else(|| A::Error::custom("empty variant"))
                }
                let sig: Signature = next(&mut s)?;
                Ok(match sig.to_string().as_str() {
                    "s" => Hint::Str(next(&mut s)?),
                    "b" => Hint::Num(next::<bool, A>(&mut s)? as i64),
                    "y" => Hint::Num(next::<u8, A>(&mut s)? as i64),
                    "i" => Hint::Num(next::<i32, A>(&mut s)? as i64),
                    "u" => Hint::Num(next::<u32, A>(&mut s)? as i64),
                    "(iiibiiay)" => Hint::Picture(next(&mut s)?),
                    _ => {
                        next::<IgnoredAny, A>(&mut s)?;
                        Hint::Other
                    }
                })
            }
        }
        d.deserialize_any(V)
    }
}
struct Server {
    tx: Tx,
    last: AtomicU32,
}
#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)]
    fn notify(&self, app_name: String, replaces_id: u32, app_icon: String, summary: String, body: String, actions: Vec<String>, mut hints: HashMap<String, Hint>, expire_timeout: i32) -> u32 {
        // Ids of an earlier run mean nothing here.
        let id = if replaces_id > 0 && replaces_id <= self.last.load(Ordering::Relaxed) { replaces_id } else { self.last.fetch_add(1, Ordering::Relaxed) + 1 };
        let mut text = |k: &str| match hints.remove(k) {
            Some(Hint::Str(s)) => s,
            _ => String::new(),
        };
        let entry = text("desktop-entry").trim_end_matches(".desktop").to_string();
        let old = text("image_path");
        let mut path = Some(text("image-path")).filter(|p| !p.is_empty()).unwrap_or(old);
        let num = |k: &str| match hints.get(k) {
            Some(Hint::Num(n)) => *n,
            _ => 0,
        };
        let (urgency, transient, resident) = (if hints.contains_key("urgency") { num("urgency") as u8 } else { 1 }, num("transient") != 0, num("resident") != 0);
        let mut picture = ["image-data", "image_data"].iter().find_map(|k| match hints.get(*k) {
            Some(Hint::Picture(p)) => raw(p),
            _ => None,
        });
        let mut icon_name = app_icon;
        if !path.is_empty() && !is_path(&path) {
            icon_name = std::mem::take(&mut path);
        }
        for p in [&path, &icon_name] {
            if picture.is_none() && is_path(p) {
                picture = file(p);
            }
        }
        if let (None, "", Some(Hint::Picture(p))) = (&picture, icon_name.as_str(), hints.get("icon_data")) {
            picture = raw(p);
        }
        let actions: Vec<(String, String)> = actions.chunks_exact(2).map(|c| (c[0].clone(), cut(&c[1], 60))).collect();
        let wait = if expire_timeout > 0 { (expire_timeout as u64).clamp(3000, 20000) } else { 0 };
        let (title, body) = (cut(&summary, 300), cut(&body, 3000));
        self.tx.send(move |a| {
            if a.s.shot.mute_niri.is_some_and(|t| t > Instant::now()) && app_name.eq_ignore_ascii_case("niri") {
                return;
            }
            let wait = if wait > 0 { wait } else { (a.store.num("notifications", "seconds", 5.) * 1000.) as u64 };
            let muted = a.s.apps.lookup(if entry.is_empty() { &app_name } else { &entry }).is_some_and(|e| a.store.get("notifications", "muted").as_array().is_some_and(|l| l.iter().any(|m| *m == *e.id)));
            let d = Data { id, app_name, entry, icon_name, title, body, urgency, actions, resident, wait, picture: picture.map(Rc::new), ..Data::default() };
            // With the center open they appear there.
            let popup = !muted && (!focus(a) && a.popup() != "notifications" || d.critical() && a.store.bool("notifications", "urgent", true));
            if popup && a.store.bool("notifications", "sound", false) {
                crate::app::run(&["pw-play", "/usr/share/sounds/freedesktop/stereo/message.oga"]);
            }
            show(a, d, popup, !transient);
        });
        id
    }
    fn close_notification(&self, id: u32) {
        self.tx.send(move |a| {
            if let Some(uid) = a.s.notify.notes.iter().find(|n| n.live && n.data.id == id).map(|n| n.data.uid) {
                finish(a, uid, BY_APP, true);
            }
        });
    }
    fn get_capabilities(&self) -> Vec<&str> {
        vec!["actions", "body", "body-hyperlinks", "body-markup", "icon-static", "persistence"]
    }
    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("macshell", "macshell", env!("CARGO_PKG_VERSION"), "1.2")
    }
    #[zbus(signal)]
    async fn notification_closed(e: &zbus::object_server::SignalEmitter<'_>, id: u32, reason: u32) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn action_invoked(e: &zbus::object_server::SignalEmitter<'_>, id: u32, action_key: &str) -> zbus::Result<()>;
}
fn cut(s: &str, n: usize) -> String {
    s.trim().chars().take(n).collect()
}
fn is_path(p: &str) -> bool {
    p.starts_with('/') || p.starts_with("file:")
}
fn file(p: &str) -> Option<Pixmap> {
    let mut bytes = vec![];
    match p.strip_prefix("file://") {
        None => bytes = p.as_bytes().to_vec(),
        Some(u) => {
            let mut it = u.as_bytes().iter();
            while let Some(&b) = it.next() {
                let rest = it.as_slice();
                let hex = rest.get(..2).filter(|_| b == b'%').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
                bytes.push(hex.unwrap_or(b));
                if hex.is_some() {
                    it.nth(1);
                }
            }
        }
    }
    let p = Path::new(std::str::from_utf8(&bytes).ok()?);
    let m = p.metadata().ok()?;
    if !m.is_file() || m.len() > 40 << 20 {
        return None;
    }
    load(p, THUMB, THUMB, true)
}
fn raw((w, h, stride, _, bits, channels, Bytes(data)): &Raw) -> Option<Pixmap> {
    let [w, h, stride, n] = [*w, *h, *stride, *channels].map(|v| usize::try_from(v).unwrap_or(0));
    if *bits != 8 || !(n == 3 || n == 4) || w == 0 || h == 0 || w > 8192 || h > 8192 || stride < w * n || data.len() < stride * (h - 1) + w * n {
        return None;
    }
    let img = image::RgbaImage::from_fn(w as u32, h as u32, |x, y| {
        let p = &data[y as usize * stride + x as usize * n..];
        image::Rgba([p[0], p[1], p[2], if n == 4 { p[3] } else { 255 }])
    });
    Some(from_rgba(image::DynamicImage::from(img).resize_to_fill(THUMB, THUMB, image::imageops::FilterType::Triangle).into_rgba8()))
}
fn signal<B: serde::Serialize + zbus::zvariant::DynamicType>(a: &App, name: &str, body: &B) {
    if let Some(c) = &a.s.dbus.session {
        if let Err(e) = c.emit_signal(None::<&str>, PATH, IFACE, name, body) {
            eprintln!("notifications: {e}");
        }
    }
}

pub fn start(a: &mut App) {
    load_history(a);
    let Some(c) = &a.s.dbus.session else { return };
    let server = Server { tx: a.tx.clone(), last: AtomicU32::new(0) };
    // Without flags: when another server has the name, ours gets it as soon as that one quits.
    let r = c.object_server().at(PATH, server).and_then(|_| c.request_name_with_flags(IFACE, Default::default()));
    match r {
        Ok(zbus::fdo::RequestNameReply::InQueue) => eprintln!("notifications: another server is running"),
        Ok(_) => {}
        Err(e) => eprintln!("notifications: {e}"),
    }
}

// ---- the list
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}
/// Do not disturb
pub fn focus(a: &App) -> bool {
    a.store.bool("notifications", "focus", false)
}
pub fn set_focus(a: &mut App, on: bool) {
    a.set("notifications", "focus", on.into());
}
fn resolve(a: &mut App, d: &mut Data) {
    let name = if d.entry.is_empty() { &d.app_name } else { &d.entry };
    let e = a.s.apps.lookup(name);
    d.app = e.as_ref().map_or(d.app_name.clone(), |e| e.name.clone());
    d.icon = e.map(|e| e.icon.clone()).filter(|i| !i.is_empty()).unwrap_or(d.icon_name.clone());
}
fn show(a: &mut App, mut d: Data, popup: bool, kept: bool) {
    resolve(a, &mut d);
    d.time = now();
    // An update takes the place of what it replaces.
    if let Some(i) = a.s.notify.notes.iter().position(|n| n.data.uid == d.uid || d.id > 0 && n.data.id == d.id) {
        let mut old = a.s.notify.notes.remove(i);
        d.uid = old.data.uid;
        a.cancel(&mut old.timer);
    } else {
        a.s.notify.next += 1;
        d.uid = a.s.notify.next;
    }
    let (uid, live) = (d.uid, d.id > 0);
    let held = a.s.notify.hover == Some(d.group());
    let most = a.store.num("notifications", "history", HISTORY as f64) as usize;
    let l = &mut a.s.notify.notes;
    l.insert(0, Note { data: Rc::new(d), kept, popup, live, timer: None });
    for n in l.iter_mut().skip(PICTURES) {
        if let Some(d) = Rc::get_mut(&mut n.data) {
            d.picture = None;
        }
    }
    let extra: Vec<u64> = l.iter().filter(|n| n.kept).skip(most).map(|n| n.data.uid).collect();
    for e in extra {
        finish(a, e, EXPIRED, false);
    }
    if !popup && !kept {
        return finish(a, uid, EXPIRED, false);
    }
    if popup && !held {
        arm(a, uid);
    }
    changed(a);
}
fn note(a: &mut App, uid: u64) -> Option<&mut Note> {
    a.s.notify.notes.iter_mut().find(|n| n.data.uid == uid)
}
/// (Re)starts the countdown of a banner
fn arm(a: &mut App, uid: u64) {
    pause(a, uid);
    let Some(d) = note(a, uid).map(|n| n.data.clone()) else { return };
    if d.critical() {
        return;
    }
    let t = a.after(d.wait, move |a| {
        let Some(n) = note(a, uid) else { return };
        n.timer = None;
        n.popup = false;
        // Those in the history keep their actions.
        if n.kept { changed(a) } else { finish(a, uid, EXPIRED, false) }
    });
    note(a, uid).unwrap().timer = Some(t);
}
fn pause(a: &mut App, uid: u64) {
    let mut t = note(a, uid).and_then(|n| n.timer.take());
    a.cancel(&mut t);
}
/// Takes a notification off the screen and tells its app. `keep`: it stays in the history
pub fn finish(a: &mut App, uid: u64, reason: u32, keep: bool) {
    pause(a, uid);
    let Some(n) = note(a, uid) else { return };
    n.popup = false;
    let (id, live, keep) = (n.data.id, std::mem::take(&mut n.live), keep && n.kept);
    if !keep {
        a.s.notify.notes.retain(|n| n.data.uid != uid);
    }
    if live {
        signal(a, "NotificationClosed", &(id, reason));
    }
    changed(a);
}
pub fn clear(a: &mut App) {
    let all: Vec<u64> = a.s.notify.notes.iter().filter(|n| n.kept).map(|n| n.data.uid).collect();
    for u in all {
        finish(a, u, DISMISSED, false);
    }
}
/// The center has opened: it shows them all.
pub fn hide_banners(a: &mut App) {
    let all: Vec<u64> = a.s.notify.notes.iter().filter(|n| n.popup).map(|n| n.data.uid).collect();
    for u in all {
        pause(a, u);
        if note(a, u).is_some_and(|n| { n.popup = false; !n.kept }) {
            finish(a, u, EXPIRED, false);
        }
    }
    changed(a);
}
/// Clicked: the default action, or else the app's window, or (`launch`) the app
pub fn activate(a: &mut App, uid: u64, launch: bool) {
    let Some(n) = note(a, uid) else { return };
    let (d, live) = (n.data.clone(), n.live);
    if live && d.actions.iter().any(|x| x.0 == "default") {
        signal(a, "ActionInvoked", &(d.id, "default"));
    } else if d.id > 0 || d.time > 0 && launch {
        let e = a.s.apps.lookup(if d.entry.is_empty() { &d.app_name } else { &d.entry });
        let wins = a.s.niri.windows.clone();
        let win = wins.iter().find(|w| {
            let same = |n: &str| !n.is_empty() && n.eq_ignore_ascii_case(&w.app_id);
            same(&d.entry) || same(&d.app_name) || e.as_ref().is_some_and(|e| a.s.apps.lookup(&w.app_id).is_some_and(|o| o.id == e.id))
        });
        match (win, e) {
            (Some(w), _) => a.focus_window(w.id),
            (None, Some(e)) if launch => a.launch(&e, None),
            _ => {}
        }
    }
    finish(a, uid, DISMISSED, false);
}
fn invoke(a: &mut App, uid: u64, key: &str) {
    let Some(d) = note(a, uid).filter(|n| n.live).map(|n| n.data.clone()) else { return };
    signal(a, "ActionInvoked", &(d.id, key));
    if !d.resident {
        finish(a, uid, DISMISSED, true);
    }
}
fn anchor(a: &App) -> Anchor {
    Anchor::TOP | match a.store.str("notifications", "position", "right") {
        "left" => Anchor::LEFT,
        "center" => Anchor::empty(),
        _ => Anchor::RIGHT,
    }
}
pub fn settings_changed(a: &mut App) {
    let (at, win) = (anchor(a), a.s.notify.win);
    a.place(win, |s| s.anchor = at);
}
/// Opens or updates the banners, and saves the history soon.
fn changed(a: &mut App) {
    let layer = match a.s.notify.notes.iter().filter(|n| n.popup).map(|n| n.data.critical()).max() {
        Some(true) => Some(Layer::Overlay),
        Some(false) => Some(Layer::Top),
        None => None,
    };
    let win = a.s.notify.win;
    if let Some(layer) = layer {
        if !a.is_open(win) {
            a.s.notify.cards.clear();
            a.s.notify.hover = None;
            a.s.notify.win = a.open(Spec { layer, anchor: anchor(a), zone: 0, size: (W as u32, 1), ..Spec::layer("notifications", "", view) });
        } else if a.wins.iter().any(|w| w.id == win && w.spec.layer != layer) {
            a.place(win, |s| s.layer = layer);
        }
    }
    a.redraw("notifications");
    if a.s.notify.saving.is_none() {
        a.s.notify.saving = Some(a.after(800, |a| {
            a.s.notify.saving = None;
            save_history(a);
        }));
    }
}

/// Same format as the QML version
fn save_history(a: &App) {
    let l: Vec<Value> = a.s.notify.notes.iter().filter(|n| n.kept).map(|n| {
        let d = &n.data;
        json!({ "id": format!("{}_{}", d.id, d.time), "sourceNotificationId": d.id.to_string(), "timestamp": d.time, "summary": d.title, "htmlBody": d.body, "appName": d.app_name, "desktopEntry": d.entry, "appIcon": d.icon_name, "urgency": d.urgency })
    }).collect();
    let (new, path) = (a.store.dir.join(".notifications.json.new"), a.store.dir.join("notifications.json"));
    let text = Value::from(l).to_string();
    a.bg(move || {
        use std::{io::Write, os::unix::fs::OpenOptionsExt};
        // Messages are nobody else's business.
        let f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new);
        f.and_then(|mut f| f.write_all(text.as_bytes())).and_then(|_| std::fs::rename(&new, &path))
    }, |_, r| if let Err(e) = r { eprintln!("notifications.json: {e}") });
}
fn load_history(a: &mut App) {
    let text = std::fs::read_to_string(a.store.dir.join("notifications.json")).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    let week = now() - 7 * 86_400_000;
    for i in v.as_array().into_iter().flatten().take(a.store.num("notifications", "history", HISTORY as f64) as usize) {
        let s = |k: &str| i[k].as_str().unwrap_or("").to_string();
        let mut d = Data { time: i["timestamp"].as_f64().unwrap_or(0.) as i64, app_name: s("appName"), entry: s("desktopEntry"), icon_name: s("appIcon"), title: s("summary"), body: s("htmlBody"), urgency: i["urgency"].as_u64().unwrap_or(1) as u8, ..Data::default() };
        if d.time > week {
            resolve(a, &mut d);
            a.s.notify.next += 1;
            d.uid = a.s.notify.next;
            a.s.notify.notes.push(Note { data: Rc::new(d), kept: true, popup: false, live: false, timer: None });
        }
    }
}

// ---- text with a little markup: bold and links
pub struct Words {
    buf: Buffer,
    links: Vec<String>,
    pub h: f32,
}
type Span = (String, bool, usize); // text, bold, number of the link or 0
fn parse(s: &str) -> (Vec<Span>, Vec<String>) {
    let (mut out, mut links): (Vec<Span>, _) = (vec![(String::new(), false, 0)], vec![]);
    let mut rest = s;
    while let Some(i) = rest.find(['<', '&']) {
        out.last_mut().unwrap().0.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(if rest.starts_with('<') { '>' } else { ';' });
        let word = end.map_or("", |e| &rest[1..e]);
        let (mut bold, mut link) = (out.last().unwrap().1, out.last().unwrap().2);
        let (mut plain, mut literal) = (None, false);
        if rest.starts_with('<') {
            let name = word.trim_start_matches('/').split([' ', '/', '\n']).next().unwrap_or("").to_lowercase();
            let on = !word.starts_with('/');
            match name.as_str() {
                "b" | "strong" => bold = on,
                "a" => {
                    link = 0;
                    let href = word.split_once("href=").map(|h| h.1.trim_start_matches(['"', '\'']).split(['"', '\'']).next().unwrap_or("").replace("&amp;", "&"));
                    if let Some(h) = href.filter(|h| on && (h.starts_with("https://") || h.starts_with("http://"))) {
                        links.push(h);
                        link = links.len();
                    }
                }
                "br" => plain = Some('\n'),
                "i" | "u" | "em" | "img" | "p" | "span" | "font" | "div" | "tt" => {}
                _ => literal = true, // not markup after all
            }
        } else {
            plain = match word {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                w => {
                    let n = w.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or(n.parse().ok(), |h| u32::from_str_radix(h, 16).ok()));
                    n.and_then(char::from_u32)
                }
            };
            literal = plain.is_none();
        }
        if literal {
            plain = rest.chars().next();
        }
        rest = &rest[if literal { 1 } else { end.unwrap_or(0) + 1 }..];
        out.last_mut().unwrap().0.extend(plain);
        if (bold, link) != (out.last().unwrap().1, out.last().unwrap().2) {
            out.push((String::new(), bold, link));
        }
    }
    out.last_mut().unwrap().0.push_str(rest);
    (out, links)
}
/// Lays out the text of a notification, 13 px, at most `lines` lines
pub fn words(ui: &mut Ui, text: &str, w: f32, lines: usize) -> Words {
    let (mut spans, links) = parse(text);
    let s = ui.c.s;
    let mut buf = Buffer::new_empty(Metrics::new(13. * s, LINE * s));
    if spans.iter().all(|s| s.0.trim().is_empty()) {
        return Words { buf, links: vec![], h: 0. };
    }
    buf.set_wrap(Wrap::WordOrGlyph);
    buf.set_size(Some(w * s), None);
    let mut set = |spans: &[Span], buf: &mut Buffer| {
        let base = Attrs::new().family(Family::SansSerif);
        buf.set_rich_text(spans.iter().map(|(t, bold, link)| (t.as_str(), base.clone().weight(Weight(if *bold { 700 } else { 400 })).metadata(*link))), &base, Shaping::Advanced, None);
        buf.shape_until_scroll(&mut ui.g.text.fonts, false);
    };
    set(&spans, &mut buf);
    // cosmic-text can cut too, but only within a paragraph, and leaves a space at the line start.
    if let (true, Some(run)) = (buf.layout_runs().count() > lines, buf.layout_runs().nth(lines - 1)) {
        let before: usize = buf.lines[..run.line_i].iter().map(|l| l.text().len() + 1).sum();
        let mut glyphs: Vec<_> = run.glyphs.iter().map(|g| (g.end, g.w)).collect();
        glyphs.sort_by_key(|g| g.0);
        let (mut used, mut keep) = (0., before);
        for (end, gw) in glyphs {
            used += gw;
            if used > (w - 13.) * s {
                break;
            }
            keep = before + end;
        }
        spans.retain_mut(|(t, ..)| {
            let n = t.floor_char_boundary(keep.min(t.len()));
            keep -= n;
            t.truncate(n);
            n > 0
        });
        if let Some((t, ..)) = spans.last_mut() {
            t.truncate(t.trim_end().len());
            t.push('…');
        }
        set(&spans, &mut buf);
    }
    Words { h: buf.layout_runs().count().min(lines) as f32 * LINE, buf, links }
}
const LINE: f32 = 16.;
impl Words {
    pub fn draw(&self, ui: &mut Ui, x: f32, y: f32, alpha: f32) {
        let c = ui.th.ink.a(0.85 * alpha);
        ui.c.buffer(&mut ui.g.text, &self.buf, x, y, c);
        let s = ui.c.s;
        for run in self.buf.layout_runs() {
            for (i, url) in self.links.iter().enumerate() {
                let link = run.glyphs.iter().filter(|g| g.metadata == i + 1);
                let (x1, x2) = link.fold((f32::MAX, 0f32), |b, g| (b.0.min(g.x), b.1.max(g.x + g.w)));
                if x2 <= x1 {
                    continue;
                }
                let b = r(x + x1 / s, y + run.line_top / s, (x2 - x1) / s, LINE);
                let p = ui.th.primary;
                ui.c.rect(r(b.x, b.y + 14., b.w, 1.), 0., p.a(alpha));
                let url = url.clone();
                if ui.click(b, move |a| crate::sys::open_path(a, &url)) {
                    ui.c.rect(b, 3., p.a(0.2 * alpha));
                }
            }
        }
    }
}

// ---- banners
const W: f32 = 392.;
const AWAY: f32 = 90.; // a swipe this far dismisses
struct Card {
    data: Rc<Data>,
    x: Tween,
    y: Tween,
    h: Tween,
    size: Tween, // smaller further back in a pile
    text: Tween, // opacity
    leaving: bool,
    placed: bool,
}

/// The picture of an app. True when the notification's own picture had to stand in.
pub fn badge(ui: &mut Ui, d: &Data, b: R, alpha: f32) -> bool {
    let th = ui.th;
    let glyph = d.icon.strip_prefix("material:");
    if glyph.is_none() && ui.icon(b, &d.icon, alpha) {
        return false;
    }
    if let (Some(p), None) = (&d.picture, glyph) {
        ui.c.image(p, b, b.w / 4.5, alpha);
        return true;
    }
    ui.c.rect(b, b.w / 4., if d.critical() { th.red } else { th.primary }.a(alpha));
    let name = glyph.unwrap_or(if d.critical() { "priority_high" } else { "notifications" });
    ui.glyph(b, name, b.w * 0.6, if d.critical() { Col::WHITE } else { th.on }.a(alpha));
    false
}
/// The close button on the corner, as on macOS
pub fn cross(ui: &mut Ui, card: R, f: impl Fn(&mut App) + 'static) {
    let th = ui.th;
    let b = r(card.x - 6., card.y - 5., 20., 20.);
    ui.c.rect(b, 10., if th.light { Col::WHITE } else { th.raised.mix(th.ink, 0.15) });
    ui.c.border(b, 10., 1., if th.light { Col::BLACK.a(0.18) } else { Col::WHITE.a(0.22) });
    ui.glyph(b, "close", 13., th.ink);
    ui.click(b.inset(-3.), f);
}
pub fn tile(ui: &mut Ui, b: R, behind: bool) {
    let th = ui.th;
    ui.c.rect(b, 18., if behind { th.raised.mix(Col::BLACK, if th.light { 0.06 } else { 0.24 }) } else { th.raised });
    ui.c.border(b, 18., th.line, th.edge);
}

pub const STYLES: [(&str, &str); 6] = [("card", "Card"), ("glass", "Glass"), ("compact", "Compact"), ("tinted", "Tinted"), ("stripe", "Stripe"), ("outline", "Outline")];
/// Corner in px and opacity in percent, as long as none is chosen
pub fn usual(style: &str) -> (f32, f32) {
    match style { "glass" => (18., 55.), "compact" => (14., 100.), "stripe" => (10., 100.), "outline" => (4., 100.), _ => (18., 100.) }
}
#[derive(Clone, Copy)]
struct Skin {
    style: &'static str,
    corner: f32,
    solid: f32,
}
fn skin(a: &App) -> Skin {
    let own = a.store.str("notifications", "style", "card");
    let style = STYLES.iter().find(|s| s.0 == own).map_or("card", |s| s.0);
    let (corner, solid) = usual(style);
    Skin { style, corner: a.store.num("notifications", "corner", corner as f64) as f32, solid: a.store.num("notifications", "opacity", solid as f64) as f32 / 100. }
}
fn plate(ui: &mut Ui, b: R, behind: bool, critical: bool, s: Skin) {
    let th = ui.th;
    let key = if critical { th.red } else { th.primary };
    let c = match s.style { "tinted" => th.raised.mix(key, 0.3), "outline" => th.base, _ => th.raised };
    let c = if behind { c.mix(Col::BLACK, if th.light { 0.06 } else { 0.24 }) } else { c };
    if s.solid < 1. {
        ui.blur(b, s.corner);
    }
    ui.c.rect(b, s.corner, c.a(s.solid));
    match s.style {
        "outline" => ui.c.border(b, s.corner, 1.5, key),
        _ if critical => ui.c.border(b, s.corner, 1., th.red.a(0.8)),
        _ => ui.c.border(b, s.corner, th.line, th.edge),
    }
    if s.style == "stripe" {
        ui.c.rect(r(b.x + 4., b.y + 8., 3.5, (b.h - 16.).max(0.)), 1.75, key);
    }
}
/// A sample banner as it looks now, or in another style, in the middle of `b` at the scale `k`
pub fn preview(a: &App, ui: &mut Ui, b: R, style: Option<&'static str>, k: f32) {
    let d = Rc::new(Data { id: 1, app: "Chibi".into(), icon: "material:chat".into(), title: "Aiko".into(), body: "The tea is ready. Shall we take a short break together?".into(), ..Data::default() });
    let s = style.map_or_else(|| skin(a), |style| Skin { style, corner: usual(style).0, solid: usual(style).1 / 100. });
    let k = k.min(b.w / W);
    let scale = ui.c.s * k;
    let l = look(a, ui, &d, false, s);
    let h = l.height;
    let Some(mut p) = Pixmap::new((W * scale).ceil() as u32, (h * scale).ceil() as u32) else { return };
    let mut sub = ui.part(p.as_mut(), scale, W, h);
    // Laid out again: the text belongs to one scale.
    let l = look(a, &mut sub, &d, false, s);
    let still = Tween::still;
    // One that is leaving takes no pointer.
    banner(&mut sub, &Card { data: d, x: still(0.), y: still(0.), h: still(h), size: still(1.), text: still(1.), leaving: true, placed: true }, &l, false, false, 0);
    drop(sub);
    let q = b.mid(W * k, h * k);
    ui.c.image(&p, r(q.x, q.y, p.width() as f32 / ui.c.s, p.height() as f32 / ui.c.s), 0., 1.);
}
/// Shows a real one, also in Focus; it does not stay in the history.
pub fn sample(a: &mut App) {
    banner_of(a, "Aiko", "The tea is ready. Shall we take a short break together?", false);
}
/// One of the shell's own; it was asked for, so Focus does not hold it back.
pub fn own(a: &mut App, title: &str, text: &str) {
    banner_of(a, title, text, true);
}
fn banner_of(a: &mut App, title: &str, text: &str, kept: bool) {
    let wait = (a.store.num("notifications", "seconds", 5.) * 1000.) as u64;
    show(a, Data { app_name: "macshell".into(), icon_name: "material:chat".into(), title: cut(title, 300), body: cut(&text.replace('&', "&amp;").replace('<', "&lt;"), 3000), urgency: 1, wait, ..Data::default() }, true, kept);
}

struct Look {
    skin: Skin,
    icon: f32, // its size
    pad: f32,
    words: Words,
    width: f32,
    height: f32, // of the card
    picture: bool,
    secret: bool,
}
fn look(a: &App, ui: &mut Ui, d: &Data, open: bool, skin: Skin) -> Look {
    let compact = skin.style == "compact";
    let (icon, pad) = if compact { (26., 9.) } else { (40., 12.) };
    let secret = !open && d.id > 0 && a.store.bool("notifications", "hidePreviews", false);
    let own = d.icon.starts_with("material:") || ui.g.icons.get(&d.icon, (40. * ui.c.s).round() as u32, ui.th.light).is_some();
    let picture = !secret && own && d.picture.is_some();
    let width = W - 24. - 26. - (icon + 12.) - if picture { icon + 10. } else { 0. };
    let words = words(ui, if secret && !d.body.is_empty() { "Notification" } else { &d.body }, width, if open { 8 } else if compact { 1 } else { 2 });
    let buttons = if open && buttons(d).next().is_some() { 38. } else { 0. };
    Look { skin, icon, pad, height: icon.max(18. + words.h) + buttons + 2. * pad, words, width, picture, secret }
}
fn buttons(d: &Data) -> impl Iterator<Item = &(String, String)> {
    d.actions.iter().filter(|x| x.0 != "default" && !x.1.is_empty()).take(3)
}

fn view(a: &mut App, ui: &mut Ui) {
    let calm = ui.th.calm;
    let s = &mut a.s.notify;
    let mut cards = std::mem::take(&mut s.cards);
    for n in s.notes.iter().rev().filter(|n| n.popup) {
        let data = n.data.clone();
        match cards.iter_mut().find(|c| c.data.uid == data.uid) {
            Some(c) => {
                c.data = data;
                if std::mem::take(&mut c.leaving) {
                    c.x.go(0., 200, Ease::Out);
                }
            }
            None => cards.push(Card { data, x: Tween::new(W, 0., 380, Ease::Move), y: Tween::still(0.), h: Tween::still(0.), size: Tween::still(1.), text: Tween::still(1.), leaving: false, placed: false }),
        }
    }
    for c in cards.iter_mut().filter(|c| !c.leaving) {
        if !s.notes.iter().any(|n| n.popup && n.data.uid == c.data.uid) {
            c.leaving = true;
            c.x.go(W + 1., 260, Ease::In);
        }
    }
    cards.retain(|c| !c.leaving || !calm && !c.x.done(ui.now));
    if cards.is_empty() {
        s.hover = None;
        return a.close(ui.win);
    }

    let mut groups: Vec<(String, Vec<usize>)> = vec![];
    for (i, c) in cards.iter().enumerate().filter(|c| !c.1.leaving) {
        let key = c.data.group();
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.insert(0, i), // newest in front
            None => groups.push((key, vec![i])),
        }
    }
    let skin = skin(a);
    let (mut top, mut boxes, mut bottom) = (8., vec![], 0f32);
    for (key, ix) in groups {
        let open = a.s.notify.hover.as_ref() == Some(&key);
        let fan = open && ix.len() > 1;
        let looks: Vec<Look> = ix.iter().enumerate().map(|(k, i)| look(a, ui, &cards[*i].data, open && (fan || k == 0), skin)).collect();
        let (mut y, front) = (0., looks[0].height);
        let mut offsets = vec![];
        for (k, l) in looks.iter().enumerate() {
            offsets.push(if fan { y } else { k.min(2) as f32 * 8. });
            y += l.height + 8.;
        }
        let height = if fan { y - 8. } else { front + (ix.len() - 1).min(2) as f32 * 8. };
        let area = r(6., top - 6., W - 6., height + 6.);
        boxes.push(area);
        if ui.hover(area) != open {
            hover(a, (!open).then_some(key));
            ui.again();
        }
        for (k, i) in ix.iter().enumerate().rev() {
            let c = &mut cards[*i];
            let behind = !fan && k > 0;
            let h = if behind { front } else { looks[k].height };
            let to = [top + offsets[k], h, if behind { 1. - k.min(2) as f32 * 0.05 } else { 1. }, if behind { 0. } else { 1. }];
            for (t, v) in [&mut c.y, &mut c.h, &mut c.size, &mut c.text].into_iter().zip(to) {
                if c.placed { t.go(v, 220, Ease::Out) } else { *t = Tween::still(v) }
            }
            c.placed = true;
            bottom = bottom.max(to[0] + h);
            let others = if k == 0 && !fan { ix.len() - 1 } else { 0 };
            if !behind || k < 3 {
                bottom = bottom.max(banner(ui, c, &looks[k], behind, open && !behind, others));
            }
        }
        top += height + 10.;
    }
    for c in cards.iter_mut().filter(|c| c.leaving) {
        let l = look(a, ui, &c.data, false, skin);
        bottom = bottom.max(banner(ui, c, &l, false, false, 0));
    }
    a.s.notify.cards = cards;
    ui.input_only(boxes);
    let max = a.out(&ui.out).h as f32 - crate::bar::height();
    let h = (bottom + 8.).min(max);
    // Shrinks only when all is still, or every frame would need a new buffer.
    ui.resize(W, if ui.again { h.max(ui.h) } else { h });
}
/// The countdown of a group waits while someone is reading.
fn hover(a: &mut App, group: Option<String>) {
    let old = std::mem::replace(&mut a.s.notify.hover, group.clone());
    let shown: Vec<(u64, String)> = a.s.notify.notes.iter().filter(|n| n.popup).map(|n| (n.data.uid, n.data.group())).collect();
    for (uid, g) in shown {
        if group.as_ref() == Some(&g) {
            pause(a, uid);
        } else if old.as_ref() == Some(&g) {
            arm(a, uid);
        }
    }
}
/// Draws one card; returns where it ends
fn banner(ui: &mut Ui, c: &Card, l: &Look, behind: bool, open: bool, others: usize) -> f32 {
    let (d, th, uid) = (&c.data, ui.th, c.data.uid);
    let (x, y, h, k, alpha) = (ui.tween(&c.x), ui.tween(&c.y), ui.tween(&c.h), ui.tween(&c.size), ui.tween(&c.text));
    let w = W - 24.;
    let b = r(12. + x + w * (1. - k) / 2., y + h * (1. - k), w * k, h * k);
    plate(ui, b, behind, d.critical(), l.skin);
    if alpha <= 0. {
        return y + h;
    }
    if !behind && !c.leaving {
        ui.on(b, move |a, e| pointer(a, uid, e));
    }
    if h < l.height {
        ui.set_clip(Some((b, 0.)));
    }
    let (left, top) = (b.x + 12., b.y + l.pad);
    let ink = th.ink.a(alpha);
    let text_h = 18. + l.words.h;
    let by = top + ((text_h.min(l.icon + 20.) - l.icon) / 2.).max(0.);
    badge(ui, d, r(left, by, l.icon, l.icon), alpha);
    if let (true, Some(p)) = (l.picture, &d.picture) {
        ui.c.image(p, r(b.right() - 14. - l.icon, by, l.icon, l.icon), 8., alpha);
    }
    let title = if d.title.is_empty() { &d.app } else { &d.title };
    let when = if others > 0 { format!("+{others} more") } else if d.id == 0 || d.app == *title { "now".into() } else { d.app.clone() };
    let small = font(11.).color(ink.a(0.5 * alpha));
    let ww = (ui.width(&when, small) + 1.).min(110.);
    let tx = left + l.icon + 12.;
    // One line without a text stands in the middle.
    let ty = if l.words.h == 0. { top + l.icon / 2. - 9. } else { top + ((l.icon - text_h) / 2.).max(0.) };
    ui.text(r(tx, ty, l.width - ww - 8., 17.), title, font(13.).bold().color(ink), Al::Left);
    ui.text(r(tx + l.width - ww, ty, ww, 17.), &when, small, Al::Right);
    l.words.draw(ui, tx, ty + 18., if l.secret { alpha * 0.7 } else { alpha });
    if open {
        let n = buttons(d).count() as f32;
        let bw = (b.right() - 14. - tx - 6. * (n - 1.)) / n.max(1.);
        for (i, (key, label)) in buttons(d).enumerate() {
            let q = r(tx + i as f32 * (bw + 6.), b.y + l.height - l.pad - 28., bw, 28.);
            let key = key.clone();
            let over = ui.click(q, move |a| invoke(a, uid, &key));
            ui.c.rect(q, 8., th.ink.a(if over { 0.22 } else { 0.12 }));
            ui.text(q.inset(0.).and(r(q.x + 5., q.y, q.w - 10., q.h)), label, font(12.).medium(), Al::Center);
        }
    }
    ui.set_clip(None);
    if open {
        cross(ui, b, move |a| finish(a, uid, DISMISSED, true));
    }
    y + h
}
/// Swipe right with the mouse or the touchpad to dismiss, or click
fn pointer(a: &mut App, uid: u64, e: Ev) {
    let s = &mut a.s.notify;
    let Some(c) = s.cards.iter_mut().find(|c| c.data.uid == uid) else { return };
    let now = Instant::now();
    match e.what {
        What::Press(1) => s.drag = Some((uid, e.x, false)),
        What::Drag => if let Some(d) = s.drag.as_mut().filter(|d| d.0 == uid) {
            d.2 |= (e.x - d.1).abs() > 4.;
            if d.2 {
                c.x = Tween::still((e.x - d.1).max(0.));
            }
        },
        What::Release(1, inside) => match s.drag.take() {
            Some((_, _, true)) if c.x.to > AWAY => return finish(a, uid, DISMISSED, true),
            Some((_, _, true)) => c.x.go(0., 180, Ease::Out),
            Some(_) if inside => return activate(a, uid, false),
            _ => {}
        },
        What::Scroll(dx, _) if dx != 0. => {
            // The rest of a swipe must not take the next banner along.
            let old = s.wheel.filter(|w| now - w.1 < Duration::from_millis(250));
            s.wheel = Some((old.map_or(uid, |w| w.0), now));
            if old.is_some_and(|w| w.0 != uid) {
                return;
            }
            // Natural scrolling: fingers to the right give a negative distance.
            c.x = Tween::still((c.x.at(now) - dx).max(0.));
            if c.x.to > AWAY {
                return finish(a, uid, DISMISSED, true);
            }
            let mut t = s.settle.take();
            a.cancel(&mut t);
            a.s.notify.settle = Some(a.after(200, move |a| {
                a.s.notify.settle = None;
                if let Some(c) = a.s.notify.cards.iter_mut().find(|c| c.data.uid == uid && !c.leaving) {
                    c.x.go(0., 180, Ease::Out);
                }
                a.redraw("notifications");
            }));
        }
        _ => return,
    }
    a.redraw_win(e.win);
}
