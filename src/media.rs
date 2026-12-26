//! Media players, over MPRIS
use crate::{app::App, dbus::{self, Props, get}, gfx::*, ipc::Answer};
use std::time::Instant;
use zbus::{blocking::Connection, zvariant::{OwnedObjectPath, OwnedValue}};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Default, Clone, PartialEq)]
pub struct Player {
    bus: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Name of the player, e.g. "Spotify"
    pub app: String,
    /// Microseconds; 0 when unknown
    pub length: i64,
    pub url: String,
    /// Lyrics, from the few players that give them
    pub words: String,
    pub playing: bool,
    pub can_next: bool,
    pub can_previous: bool,
    pub can_seek: bool,
    track: Option<OwnedObjectPath>,
    art: String, // URL
}
#[derive(Default)]
pub struct State {
    pub players: Vec<Player>,
    /// Cover of the active player; only loaded while something shows it
    pub art: Option<Img>,
    /// The same for places of icon size, where the large one would look torn
    pub small: Option<Img>,
    art_of: String,
    /// Where the active player was, in microseconds, and when
    at: Option<(i64, Instant)>,
    last: String,
}
/// Whatever plays; when everything is paused, the one that played last.
pub fn active(a: &App) -> Option<&Player> {
    let l = &a.s.media.players;
    l.iter().find(|p| p.playing).or_else(|| l.iter().find(|p| p.bus == a.s.media.last)).or(l.first())
}

pub fn start(a: &mut App) {
    let Some(c) = a.s.dbus.session.clone() else { return };
    let conn = c.clone();
    let wish = dbus::reader(&a.tx, 60, move |_| read(&conn).unwrap_or_default(), |a, l| {
        if a.s.media.players == l {
            return;
        }
        a.s.media.players = l;
        if let Some(p) = active(a).filter(|p| p.playing) {
            a.s.media.last = p.bus.clone();
        }
        if a.popup() == "controlCenter" || crate::desktop::seen(a, "music") || crate::center::wants_art(a) || crate::playbar::wants_art(a) {
            want_art(a);
        }
        crate::playing::changed(a);
        a.redraw("bar");
        crate::desktop::redraw(a, &["music", "anime", "chibi"]);
        a.redraw("controlCenter");
        a.redraw("notifications");
        a.redraw("lock");
    });
    for rule in [
        format!("type='signal',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',path='{PATH}'"),
        "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0namespace='org.mpris.MediaPlayer2'".into(),
    ] {
        let w = wish.clone();
        dbus::watch(&c, &a.tx, &rule, move |_, _| w.send(1).is_ok());
    }
    // Someone moved in the song with another program.
    dbus::watch(&c, &a.tx, &format!("type='signal',interface='{PLAYER}',member='Seeked',path='{PATH}'"), |tx, _| tx.send(|a| if crate::playing::live(a) { read_position(a) }));
    let _ = wish.send(1);
}
fn read(c: &Connection) -> Option<Vec<Player>> {
    let names: Vec<String> = dbus::call(c, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "ListNames", &()).ok()?.body().deserialize().ok()?;
    // playerctld only repeats another one.
    Some(names.into_iter().filter(|n| n.starts_with(PREFIX) && !n.ends_with(".playerctld")).filter_map(|bus| {
        let p = dbus::all(c, &bus, PATH, PLAYER)?;
        let m: Props = get(&p, "Metadata").unwrap_or_default();
        let yes = |k: &str| get(&p, k).unwrap_or(false);
        Some(Player {
            title: get(&m, "xesam:title").unwrap_or_default(),
            artist: get::<Vec<String>>(&m, "xesam:artist").unwrap_or_default().join(", "),
            album: get(&m, "xesam:album").unwrap_or_default(),
            app: dbus::all(c, &bus, PATH, "org.mpris.MediaPlayer2").and_then(|p| get(&p, "Identity")).unwrap_or_default(),
            // Some give it unsigned
            length: get::<i64>(&m, "mpris:length").or_else(|| get::<u64>(&m, "mpris:length").map(|n| n as i64)).unwrap_or(0),
            url: get(&m, "xesam:url").unwrap_or_default(),
            words: get(&m, "xesam:asText").unwrap_or_default(),
            playing: get::<String>(&p, "PlaybackStatus").is_some_and(|s| s == "Playing"),
            can_next: yes("CanGoNext"),
            can_previous: yes("CanGoPrevious"),
            can_seek: yes("CanSeek"),
            track: get(&m, "mpris:trackid"),
            art: get(&m, "mpris:artUrl").unwrap_or_default(),
            bus,
        })
    }).collect())
}

/// Loads the cover of the active player, if it isn't there yet
pub fn want_art(a: &mut App) {
    let url = active(a).map_or(String::new(), |p| p.art.clone());
    if a.s.media.art_of == url {
        return;
    }
    a.s.media.art_of = url.clone();
    (a.s.media.art, a.s.media.small) = (None, None);
    let u = url.clone();
    a.bg(move || fetch(&u), move |a, img| {
        if a.s.media.art_of == url {
            (a.s.media.art, a.s.media.small) = img.map(|(l, s)| (Img::new(l), Img::new(s))).unzip();
            a.redraw("controlCenter");
            crate::desktop::redraw(a, &["music"]);
            a.redraw("bar");
            a.redraw("notifications");
            a.redraw(crate::playing::NAME);
        }
    });
}
fn fetch(url: &str) -> Option<(tiny_skia::Pixmap, tiny_skia::Pixmap)> {
    let data = if let Some(p) = url.strip_prefix("file://") {
        std::fs::read(plain(p)).ok()?
    } else if url.starts_with("https://") || url.starts_with("http://") {
        std::process::Command::new("curl").args(["-sfL", "--proto", "=http,https", "--max-time", "10", "--max-filesize", "8000000", "--", url]).output().ok()?.stdout
    } else {
        return None;
    };
    Some((decode(&data, 320, 320, true)?, decode(&data, 64, 64, true)?)) // as large as Now Playing shows it
}
/// Without the %20 of URLs
pub fn plain(s: &str) -> std::ffi::OsString {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| u8::from_str_radix(s.get(i + 1..i + 3)?, 16).ok()).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    std::os::unix::ffi::OsStringExt::from_vec(out)
}

fn tell(a: &mut App, f: impl FnOnce(&Connection, &Player) -> zbus::Result<()> + Send + 'static) {
    if let (Some(c), Some(p)) = (a.s.dbus.session.clone(), active(a).cloned()) {
        a.bg(move || f(&c, &p), |_, r| if let Err(e) = r { eprintln!("media: {e}") });
    }
}
fn method(c: &Connection, p: &Player, m: &str) -> zbus::Result<()> {
    dbus::call(c, &p.bus, PATH, PLAYER, m, &()).map(|_| ())
}
pub fn play_pause(a: &mut App) {
    tell(a, |c, p| method(c, p, "PlayPause"));
}
pub fn next(a: &mut App) {
    tell(a, |c, p| if p.can_next { method(c, p, "Next") } else { Ok(()) });
}
/// Milliseconds, counted on from the last time the player said it
pub fn position(a: &App) -> i64 {
    let Some((us, t)) = a.s.media.at else { return 0 };
    let p = active(a);
    let on = if p.is_some_and(|p| p.playing) { t.elapsed().as_millis() as i64 } else { 0 };
    let ms = us / 1000 + on;
    p.map_or(ms, |p| if p.length > 0 { ms.min(p.length / 1000) } else { ms })
}
fn ask_position(c: &Connection, p: &Player) -> Option<i64> {
    let at: OwnedValue = dbus::call(c, &p.bus, PATH, "org.freedesktop.DBus.Properties", "Get", &(PLAYER, "Position")).ok()?.body().deserialize().ok()?;
    i64::try_from(at).ok()
}
pub fn read_position(a: &mut App) {
    if let (Some(c), Some(p)) = (a.s.dbus.session.clone(), active(a).cloned()) {
        a.bg(move || ask_position(&c, &p), |a, at| {
            a.s.media.at = at.map(|t| (t, Instant::now()));
            a.redraw(crate::playing::NAME);
        });
    }
}
pub fn seek(a: &mut App, ms: i64) {
    a.s.media.at = Some((ms * 1000, Instant::now()));
    tell(a, move |c, p| match &p.track {
        Some(t) if p.can_seek => dbus::call(c, &p.bus, PATH, PLAYER, "SetPosition", &(t, ms * 1000)).map(|_| ()),
        _ => Ok(()),
    });
}
/// Back to the start, or to the previous one within the first seconds
pub fn previous(a: &mut App) {
    tell(a, |c, p| {
        if let (true, Some(t)) = (p.can_seek, &p.track) {
            if ask_position(c, p).is_some_and(|t| t > 8_000_000) {
                return dbus::call(c, &p.bus, PATH, PLAYER, "SetPosition", &(t, 0i64)).map(|_| ());
            }
        }
        if p.can_previous { method(c, p, "Previous") } else { Ok(()) }
    });
}
pub fn stop(a: &mut App) {
    tell(a, |c, p| method(c, p, "Stop"));
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["playPause"] => play_pause(a),
        ["next"] => next(a),
        ["previous"] => previous(a),
        ["stop"] => stop(a),
        ["toggle"] => crate::playing::toggle(a, "", None),
        _ => return None,
    }
    Some(String::new())
}
