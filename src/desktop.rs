//! The desktop: widgets that lie on the wallpaper, the files of ~/Desktop, and the menu of a
//! right click there.
//! "desktop.widgets" holds [{ id, kind, arg, x, y, size, out }]; places are from the corner of
//! the screen. Each widget is a window of its own, so the wallpaper is never drawn again.
use crate::{app::{App, Spec}, bar, battery, cat, center, chibi, clip::toast, dock, doll, gfx::*, ipc::{Answer, shell}, media, menu::{self, At, Item, item, line}, playing, settings, spotlight, stats, sys, ui::*, weather, winrules};
use serde_json::{Value, json};
use smithay_client_toolkit::shell::wlr_layer::{Anchor, Layer};
use std::{cmp::Reverse, collections::{HashMap, HashSet}, io::{ErrorKind, Read, Seek, Write}, os::unix::{ffi::OsStrExt, fs::{MetadataExt, OpenOptionsExt}}, path::{Path, PathBuf}, sync::{Arc, mpsc::{Receiver, sync_channel}}};

/// Id, name, glyph
pub const KINDS: [(&str, &str, &str); 15] = [
    ("clock", "Clock", "schedule"), ("analog", "Round Clock", "timer"), ("hello", "Greeting", "badge"), ("calendar", "Calendar", "calendar_month"), ("weather", "Weather", "partly_cloudy_day"),
    ("monitor", "System Monitor", "monitoring"), ("battery", "Battery", "battery_full"), ("music", "Now Playing", "music_note"), ("photo", "Picture or GIF", "image"), ("note", "Latest Note", "sticky_note_2"),
    ("folder", "Folder", "folder"), ("app", "App", "apps"), ("chibi", "Chibi", "mood"), ("anime", "Anime Friend", "star"), ("cat", "Bongo Cat", "pets"),
];
/// When a character shows
pub const WHEN: [(&str, &str); 3] = [("", "On the desktop"), ("top", "Always, above windows"), ("free", "Hide when an app is open")];
/// How things arrange themselves
pub const ARRANGE: [(&str, &str); 5] = [("none", "None"), ("grid", "Snap to Grid"), ("name", "Name"), ("kind", "Kind"), ("date", "Date Modified")];
/// A file or folder of ~/Desktop. Not in `KINDS`: they come and go with the files.
const FILE: &str = "file";
const SIZES: [&str; 3] = ["Small", "Medium", "Large"];
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Widget {
    pub id: u64,
    pub kind: String,
    /// Path, app or character
    pub arg: String,
    x: f32,
    y: f32,
    pub size: usize,
    out: String,
    /// One of `WHEN`
    pub when: String,
}
#[derive(Default)]
pub struct State {
    list: Vec<Widget>,
    pics: HashMap<u64, Pic>,
    /// First entries of the folders that show theirs: name and whether it is a folder
    folders: HashMap<String, Vec<(String, bool)>>,
    /// Which of the files are folders
    dirs: HashSet<String>,
    note: String,
    drag: Option<Drag>,
    /// The icon of the last click, for the second one
    clicked: Option<(u64, std::time::Instant)>,
    /// Where those that walk are now, and the place in the settings they left
    strolled: HashMap<u64, ((f32, f32), f32)>,
}
struct Drag {
    id: u64,
    /// Where it was taken, in its window
    from: (f32, f32),
    at: (f32, f32),
    /// The window that follows the pointer
    win: Option<u32>,
}
/// Frames of a picture and how long each stays
struct Pic {
    of: (String, u32, u32),
    frames: Vec<(Img, u64)>,
    at: usize,
    runs: bool,
    more: Option<Receiver<Frame>>,
}
impl Pic {
    fn moves(&self) -> bool {
        self.frames.len() > 1 || self.more.is_some()
    }
}
const PAD: f32 = 24.; // room for the shadow
const NAME: &str = "widget";

// ---- the list
fn read(v: &Value) -> Option<Widget> {
    let kind = v["kind"].as_str().filter(|k| *k == FILE || KINDS.iter().any(|x| x.0 == *k))?;
    let n = |k: &str| v[k].as_f64().filter(|n| n.is_finite()).unwrap_or(0.);
    let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
    Some(Widget { id: v["id"].as_u64()?, kind: kind.into(), arg: t("arg"), x: n("x") as f32, y: n("y") as f32, size: (n("size") as usize).min(2), out: t("out"), when: t("when") })
}
pub fn all(a: &App) -> Vec<Widget> {
    a.store.get("desktop", "widgets").as_array().into_iter().flatten().filter_map(read).collect()
}
fn save(a: &mut App, l: &[Widget]) {
    let v: Vec<Value> = l.iter().map(|w| json!({ "id": w.id, "kind": w.kind, "arg": w.arg, "x": w.x.round(), "y": w.y.round(), "size": w.size, "out": w.out, "when": w.when })).collect();
    a.set("desktop", "widgets", v.into());
}
pub fn change(a: &mut App, id: u64, f: impl FnOnce(&mut Widget)) {
    let mut l = all(a);
    if let Some(w) = l.iter_mut().find(|w| w.id == id) {
        f(w);
        save(a, &l);
    }
}
pub fn remove(a: &mut App, id: u64) {
    let mut l = all(a);
    l.retain(|w| w.id != id);
    save(a, &l);
}
fn dims(w: &Widget) -> (f32, f32) {
    let s = |l: [(f32, f32); 3]| l[w.size];
    match w.kind.as_str() {
        "clock" => s([(170., 96.), (250., 132.), (370., 190.)]),
        "hello" => s([(260., 74.), (380., 96.), (520., 128.)]),
        "calendar" => s([(200., 200.), (240., 236.), (300., 290.)]),
        "weather" => s([(158., 158.), (360., 150.), (360., 150.)]),
        "monitor" => s([(158., 158.), (330., 110.), (330., 210.)]),
        "music" => s([(158., 158.), (330., 120.), (250., 330.)]),
        "photo" => s([(158., 158.), (330., 186.), (500., 282.)]),
        "folder" => s([(96., 104.), (240., 200.), (330., 290.)]),
        "app" | FILE => s([(84., 92.), (104., 112.), (132., 140.)]),
        "chibi" => s([(150., 204.), (190., 284.), (270., 396.)]),
        "anime" => s([(130., 180.), (190., 247.), (280., 348.)]),
        "cat" => s([(132., 96.), (220., 156.), (352., 246.)]),
        "note" => s([(200., 158.), (260., 220.), (330., 330.)]),
        _ => s([(120., 120.), (158., 158.), (230., 230.)]),
    }
}
pub fn name(a: &mut App, w: &Widget) -> String {
    match w.kind.as_str() {
        "app" => a.s.apps.lookup(&w.arg).map_or(w.arg.clone(), |e| e.name.clone()),
        "folder" | "photo" | FILE if !w.arg.is_empty() => spotlight::split(&w.arg).1.into(),
        "anime" | "chibi" => chibi::name_of(&w.arg),
        k => KINDS.iter().find(|x| x.0 == k).map_or("", |x| x.1).into(),
    }
}
fn overlap(a: &Widget, b: &Widget) -> bool {
    let ((aw, ah), (bw, bh)) = (dims(a), dims(b));
    a.x < b.x + bw && b.x < a.x + aw && a.y < b.y + bh && b.y < a.y + ah
}
/// The first free place, by columns from the top right as on a Mac
fn free_place(l: &[Widget], w: &mut Widget, room: R) {
    let (ww, wh) = dims(w);
    let mut x = room.right() - ww;
    while x >= room.x {
        let mut y = room.y;
        while y + wh <= room.bottom() {
            (w.x, w.y) = (x, y);
            if !l.iter().any(|o| o.out == w.out && overlap(o, w)) {
                return;
            }
            y += 20.;
        }
        x -= 20.;
    }
    (w.x, w.y) = (room.x, room.y);
}
fn room(a: &App, out: &str) -> R {
    let (o, (l, t, rt, b)) = (a.out(out), bar::room());
    let b = b + dock::room(a);
    r(l + 14., t + 14., o.w as f32 - l - rt - 28., o.h as f32 - t - b - 28.)
}
fn icon_size(a: &App) -> usize {
    a.store.num("desktop", "iconSize", 0.).clamp(0., 2.) as usize
}
/// All icons take the size of the settings
pub fn resize_icons(a: &mut App) {
    let (mut l, size) = (all(a), icon_size(a));
    l.iter_mut().filter(|w| matches!(w.kind.as_str(), "app" | FILE)).for_each(|w| w.size = size);
    save(a, &l);
}
/// Small pictures with a name, which lie in a grid
fn is_icon(w: &Widget) -> bool {
    matches!(w.kind.as_str(), "app" | FILE) || w.kind == "folder" && w.size == 0
}
/// Clears up one screen. Icons go to the cells of a grid from the top right: in the order they
/// have here when `flow`, else each to the nearest. Large widgets move only when in the way.
fn tidy(l: &mut [&mut Widget], room: R, flow: bool, gap: f32) {
    let mut taken: Vec<Widget> = vec![];
    let (mut cw, mut ch) = (0f32, 0f32);
    for w in l.iter_mut() {
        let (ww, wh) = dims(w);
        if is_icon(w) {
            (cw, ch) = (cw.max(ww + gap), ch.max(wh + gap));
        } else if !chibi::KINDS.contains(&w.kind.as_str()) {
            (w.x, w.y) = (w.x.min(room.right() - ww).max(room.x), w.y.min(room.bottom() - wh).max(room.y));
            if taken.iter().any(|o| overlap(o, w)) {
                free_place(&taken, w, room);
            }
            taken.push((**w).clone());
        }
    }
    if cw == 0. {
        return;
    }
    let (cols, rows) = ((room.w / cw).floor().max(1.), (room.h / ch).floor().max(1.));
    let (cw, ch) = (room.w / cols, room.h / rows);
    let mut cells: Vec<(f32, f32)> = (0..cols as i32).flat_map(|c| (0..rows as i32).map(move |i| (room.right() - (c + 1) as f32 * cw, room.y + i as f32 * ch))).collect();
    cells.retain(|c| !taken.iter().any(|o| { let (w, h) = dims(o); c.0 < o.x + w && o.x < c.0 + cw && c.1 < o.y + h && o.y < c.1 + ch }));
    for w in l.iter_mut().filter(|w| is_icon(w)) {
        let left = |c: &(f32, f32)| c.0 + (cw - dims(w).0) / 2.;
        let far = |c: &(f32, f32)| (left(c) - w.x).hypot(c.1 - w.y);
        let at = if flow { 0 } else { (0..cells.len()).min_by(|i, j| far(&cells[*i]).total_cmp(&far(&cells[*j]))).unwrap_or(0) };
        // A full screen: the rest stays where it is.
        let Some(c) = cells.get(at).copied() else { return };
        (w.x, w.y) = (left(&c).round(), c.1.round());
        cells.remove(at);
    }
}
/// Clears up every screen; `by` is one of `ARRANGE`
fn arrange(a: &mut App, l: &mut [Widget], by: &str) {
    let (dirs_first, gap) = (a.store.bool("desktop", "foldersFirst", false), a.store.num("desktop", "spacing", 8.) as f32);
    let mut keys = HashMap::new();
    for w in l.iter().filter(|w| is_icon(w)) {
        let date = if by == "date" { std::fs::metadata(&w.arg).map_or(0, |m| m.mtime()) } else { 0 };
        let kind = match w.kind.as_str() {
            _ if by != "kind" => ((dirs_first && w.kind != "folder" && !a.s.desktop.dirs.contains(&w.arg)) as u8, String::new()),
            "app" => (0, String::new()),
            FILE if !a.s.desktop.dirs.contains(&w.arg) => (2, Path::new(&w.arg).extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase())),
            _ => (1, String::new()),
        };
        keys.insert(w.id, (Reverse(date), kind, name(a, w).to_lowercase()));
    }
    let flow = by != "grid";
    for o in a.outs.iter().map(|o| o.name.clone()).collect::<Vec<_>>() {
        let mut here: Vec<&mut Widget> = l.iter_mut().filter(|w| w.out == o).collect();
        if flow {
            here.sort_by(|v, w| keys.get(&v.id).cmp(&keys.get(&w.id)));
        }
        tidy(&mut here, room(a, &o), flow, gap);
    }
}
fn arranged(a: &App) -> String {
    a.store.str("desktop", "arrange", "none").to_string()
}
/// Once, for who arranges things by hand
fn clean_up(a: &mut App) {
    let mut l = all(a);
    let mut shown = a.s.desktop.list.clone();
    arrange(a, &mut shown, "grid");
    for w in &mut l {
        // Also those of a screen that is away: they stay here then, as when dragged.
        if let Some(s) = shown.iter().find(|s| s.id == w.id) {
            (w.x, w.y, w.out) = (s.x, s.y, s.out.clone());
        }
    }
    save(a, &l);
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["cleanUp"] => clean_up(a),
        ["arrange", by] if ARRANGE.iter().any(|x| x.0 == *by) => a.set("desktop", "arrange", (*by).into()),
        ["newFolder"] => {
            let o = a.focused_output();
            new_folder(a, &o, None);
        }
        _ => return None,
    }
    Some(String::new())
}

// ---- the files of ~/Desktop
fn folder_path() -> PathBuf {
    let (t, _) = crate::app::output(&["xdg-user-dir", "DESKTOP"]);
    // It says the home folder when there is none.
    if t.trim().is_empty() || Path::new(t.trim()) == Path::new(&sys::home()) { Path::new(&sys::home()).join("Desktop") } else { t.trim().into() }
}
/// shortcut: only the first of so many files show, as each is a window; draw them in one if someone needs more
const MOST: usize = 100;
/// Path and whether it is a folder
fn read_files(dir: &Path) -> std::io::Result<Vec<(String, bool)>> {
    let mut v: Vec<(String, bool)> = match std::fs::read_dir(dir) {
        Ok(d) => d.flatten().filter(|e| !e.file_name().as_bytes().starts_with(b".")).filter_map(|e| Some((e.path().to_str()?.to_string(), e.path().is_dir()))).collect(),
        Err(e) if e.kind() == ErrorKind::NotFound => vec![],
        Err(e) => return Err(e),
    };
    v.sort_by_cached_key(|f| f.0.to_lowercase());
    v.truncate(MOST);
    Ok(v)
}
/// An icon for each file that has none yet, and none for those that are gone
pub fn files(a: &mut App) {
    if !a.store.bool("desktop", "files", true) {
        return show_files(a, vec![]);
    }
    a.bg(|| read_files(&folder_path()), |a, l| match l {
        // Switched off meanwhile
        Ok(_) if !a.store.bool("desktop", "files", true) => {}
        Ok(l) => show_files(a, l),
        Err(e) => eprintln!("desktop folder: {e}"),
    });
}
fn show_files(a: &mut App, files: Vec<(String, bool)>) {
    if a.outs.is_empty() {
        return;
    }
    let old = all(a);
    let mut l = old.clone();
    l.retain(|w| w.kind != FILE || files.iter().any(|f| f.0 == w.arg));
    let out = a.focused_output();
    let room = room(a, &out);
    for (p, _) in &files {
        if !l.iter().any(|w| w.kind == FILE && w.arg == *p) {
            let mut w = Widget { id: l.iter().map(|w| w.id).max().unwrap_or(0) + 1, kind: FILE.into(), arg: p.clone(), size: icon_size(a), out: out.clone(), ..Widget::default() };
            free_place(&l, &mut w, room);
            l.push(w);
        }
    }
    a.s.desktop.dirs = files.into_iter().filter(|f| f.1).map(|f| f.0).collect();
    if l != old {
        save(a, &l);
    } else {
        redraw(a, &[FILE]);
    }
}
/// Tells of files that come and go
pub fn start(a: &mut App) {
    let tx = a.tx.clone();
    std::thread::spawn(move || loop {
        if let Ok(p) = std::ffi::CString::new(folder_path().as_os_str().as_bytes()) {
            let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
            let what = libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVED_FROM | libc::IN_MOVED_TO | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF;
            if fd >= 0 {
                let on = unsafe { libc::inotify_add_watch(fd, p.as_ptr(), what) } >= 0;
                let mut b = [0u8; 4096];
                while on && unsafe { libc::read(fd, b.as_mut_ptr().cast(), b.len()) } > 0 {
                    // Many at once are one change.
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    if !tx.send(files) {
                        return;
                    }
                    if !Path::new(std::ffi::OsStr::from_bytes(p.as_bytes())).exists() {
                        break;
                    }
                }
                unsafe { libc::close(fd) };
            }
        }
        // There is no such folder now; perhaps later.
        std::thread::sleep(std::time::Duration::from_secs(60));
        if !tx.send(files) {
            return;
        }
    });
}
fn new_folder(a: &mut App, out: &str, at: Option<(f32, f32)>) {
    let dir = folder_path();
    let made = std::fs::create_dir_all(&dir).and_then(|_| {
        for i in 1.. {
            let p = dir.join(if i == 1 { "untitled folder".into() } else { format!("untitled folder {i}") });
            match std::fs::create_dir(&p) {
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                r => return r.map(|_| p),
            }
        }
        unreachable!()
    });
    match made {
        Ok(p) => {
            let p = p.to_string_lossy().into_owned();
            if a.store.bool("desktop", "files", true) {
                a.s.desktop.dirs.insert(p.clone());
                add_at(a, FILE, &p, out, at);
            }
            winrules::ask_file(a, p);
        }
        Err(e) => toast(a, "New Folder", &e.to_string()),
    }
}
/// Another name in the same folder; never over a file that is there
fn renamed(path: &str, name: &str) -> Result<String, String> {
    if name.contains('/') || matches!(name, "" | "." | "..") {
        return Err("This name can't be used".into());
    }
    let to = Path::new(path).with_file_name(name);
    if to.symlink_metadata().is_ok() {
        return Err(format!("“{name}” is already there"));
    }
    std::fs::rename(path, &to).map_err(|e| e.to_string())?;
    Ok(to.to_string_lossy().into_owned())
}
pub fn rename(a: &mut App, path: &str, name: &str) {
    if name == spotlight::split(path).1 {
        return;
    }
    match renamed(path, name) {
        Ok(to) => {
            if a.s.desktop.dirs.remove(path) {
                a.s.desktop.dirs.insert(to.clone());
            }
            // It keeps its place.
            if let Some(id) = all(a).iter().find(|w| w.kind == FILE && w.arg == path).map(|w| w.id) {
                change(a, id, |w| w.arg = to);
            }
        }
        Err(e) => toast(a, "Rename", &e),
    }
}
fn trash(a: &mut App, path: String) {
    a.bg(move || crate::app::output(&["gio", "trash", &path]).1, |a, ok| if ok { files(a) } else { toast(a, "Move to Trash", "It could not be moved") });
}

pub fn add(a: &mut App, kind: &str, arg: &str) {
    let out = a.focused_output();
    add_at(a, kind, arg, &out, None);
}
fn add_at(a: &mut App, kind: &str, arg: &str, out: &str, at: Option<(f32, f32)>) {
    let mut l = all(a);
    let size = if matches!(kind, "app" | FILE) { icon_size(a) } else if matches!(kind, "folder" | "photo" | "hello" | "clock") { 0 } else { 1 };
    let mut w = Widget { id: l.iter().map(|w| w.id).max().unwrap_or(0) + 1, kind: kind.into(), arg: arg.into(), size, out: out.into(), ..Widget::default() };
    match at {
        Some((x, y)) => (w.x, w.y) = (x, y),
        None => free_place(&l, &mut w, room(a, out)),
    }
    l.push(w);
    if !a.store.bool("desktop", "show", true) {
        a.set("desktop", "show", true.into());
    }
    save(a, &l);
}
/// Asks for what a kind needs before it is added
pub fn wish(a: &mut App, kind: &'static str, out: &str, at: Option<(f32, f32)>) {
    let o = out.to_string();
    match kind {
        "folder" | "photo" => settings::ask(a, kind == "folder", move |a, p| add_at(a, kind, &p, &o, at)),
        "anime" | "chibi" => {
            let l = cast(kind);
            add_at(a, kind, l[all(a).iter().filter(|w| w.kind == kind).count() % l.len()].id, out, at)
        }
        k => add_at(a, k, "", out, at),
    }
}

/// Who a character can be
pub fn cast(kind: &str) -> Vec<&'static doll::Who> {
    if kind == "chibi" { doll::CHIBIS.iter().chain(&doll::FAMOUS).collect() } else { doll::BUSTS.iter().collect() }
}

// ---- what shows
fn find(a: &App, id: u64) -> Option<&Widget> {
    a.s.desktop.list.iter().find(|w| w.id == id)
}
fn has(a: &App, kind: &str) -> bool {
    a.s.desktop.list.iter().any(|w| w.kind == kind)
}
/// No window hides it: a tiled one covers the desktop.
fn free(a: &App, w: &Widget) -> bool {
    let n = &a.s.niri;
    let Some(s) = n.spaces.iter().find(|s| s.active && s.output == w.out) else { return true };
    w.when == "top" || !n.windows.iter().any(|x| x.workspace == Some(s.id) && (!x.floating || w.when == "free"))
}
/// One of that kind is there and not behind windows: worth moving
pub fn seen(a: &App, kind: &str) -> bool {
    a.wl.lock.is_none() && a.s.desktop.list.iter().any(|w| w.kind == kind && free(a, w))
}
pub fn in_sight(a: &App, kinds: &[&str]) -> Vec<u64> {
    if a.wl.lock.is_some() {
        return vec![];
    }
    a.s.desktop.list.iter().filter(|w| kinds.contains(&w.kind.as_str()) && free(a, w)).map(|w| w.id).collect()
}
pub fn place_of(a: &App, id: u64) -> Option<(String, R)> {
    find(a, id).map(|w| (w.out.clone(), r(w.x, w.y, dims(w).0, dims(w).1)))
}
/// A way to walk: from where it is to a place on its screen that no other widget has
pub fn way(a: &App, id: u64, seed: usize) -> Option<(f32, f32)> {
    let w = find(a, id)?;
    if a.store.bool("desktop", "fixed", false) || a.s.desktop.drag.is_some() {
        return None;
    }
    let (room, (ww, _)) = (room(a, &w.out), dims(w));
    let far = 120. + (seed * 97 % 320) as f32;
    let to = |x: f32| x.min(room.right() - ww).max(room.x);
    let sides = if seed % 2 == 0 { [w.x + far, w.x - far] } else { [w.x - far, w.x + far] };
    sides.into_iter().map(to).find(|x| {
        let there = Widget { x: *x, ..w.clone() };
        (x - w.x).abs() > 60. && !a.s.desktop.list.iter().any(|o| o.id != id && o.out == w.out && overlap(o, &there))
    }).map(|x| (w.x, x))
}
pub fn step_to(a: &mut App, id: u64, x: f32) {
    let Some(home) = all(a).iter().find(|w| w.id == id).map(|w| (w.x, w.y)) else { return };
    let Some(w) = a.s.desktop.list.iter_mut().find(|w| w.id == id) else { return };
    w.x = x;
    a.s.desktop.strolled.insert(id, (home, x));
    if let Some(win) = a.wins.iter().find(|w| w.spec.name == NAME && w.spec.arg == id).map(|w| w.id) {
        a.place(win, |s| s.margin.3 = (x - PAD) as i32);
    }
}
pub fn face(a: &App, id: u64) -> String {
    find(a, id).map_or(String::new(), |w| w.arg.clone())
}
pub fn who(a: &App, id: u64) -> String {
    find(a, id).map_or(String::new(), |w| chibi::name_of(&w.arg))
}
/// Draws the widgets of these kinds again
pub fn redraw(a: &mut App, kinds: &[&str]) {
    let ids: Vec<u64> = a.s.desktop.list.iter().filter(|w| kinds.contains(&w.kind.as_str())).map(|w| w.id).collect();
    let wins: Vec<u32> = a.wins.iter().filter(|w| w.spec.name == NAME && ids.contains(&w.spec.arg)).map(|w| w.id).collect();
    wins.into_iter().for_each(|w| a.redraw_win(w));
}
/// Opens, moves and closes windows until they are as in the settings.
pub fn update(a: &mut App) {
    if a.greeter {
        return;
    }
    let outs: Vec<String> = a.outs.iter().map(|o| o.name.clone()).collect();
    let Some(first) = outs.first().cloned() else { return };
    let click = a.store.bool("desktop", "menu", true);
    for (id, out) in a.wins.iter().filter(|w| w.spec.name == "desktop").map(|w| (w.id, w.spec.output.clone())).collect::<Vec<_>>() {
        if !click || !outs.contains(&out) {
            a.close(id);
        }
    }
    for o in &outs {
        if click && !a.wins.iter().any(|w| w.spec.name == "desktop" && w.spec.output == *o) {
            // Above the wallpaper, which must not get the pointer: it would be drawn again and again.
            a.open(Spec { solid: Some(Col::BLACK.a(0.)), size: (0, 0), anchor: Anchor::all(), layer: Layer::Background, ..Spec::layer("desktop", o, |_, _| {}) });
        }
    }
    let mut l = if a.store.bool("desktop", "show", true) { all(a) } else { vec![] };
    for w in &mut l {
        // A screen that is away lends its widgets to the first one.
        if !outs.contains(&w.out) {
            w.out = first.clone();
        }
        let (o, (ww, wh)) = (a.out(&w.out), dims(w));
        // Another place in the settings, and the walk is over.
        if let Some((_, x)) = a.s.desktop.strolled.get(&w.id).filter(|s| s.0 == (w.x, w.y)) {
            w.x = *x;
        }
        (w.x, w.y) = (w.x.min(o.w as f32 - ww).max(0.), w.y.min(o.h as f32 - wh).max(0.));
    }
    let by = arranged(a);
    if by != "none" {
        // Only what shows: the places in the settings are there again when it is switched off.
        arrange(a, &mut l, &by);
    }
    a.s.desktop.pics.retain(|id, p| l.iter().any(|w| w.id == *id && w.arg == p.of.0));
    a.s.desktop.list = l;
    windows(a);
    if has(a, "note") {
        note_changed(a);
    } else {
        a.s.desktop.note.clear();
    }
    if has(a, "music") {
        media::want_art(a);
    }
    stats::update(a);
    minute(a);
    wake(a);
}
/// A window for each widget that is to show now
fn windows(a: &mut App) {
    let l: Vec<Widget> = a.s.desktop.list.iter().filter(|w| w.when != "free" || free(a, w)).cloned().collect();
    let open: Vec<(u32, u64, String)> = a.wins.iter().filter(|w| w.spec.name == NAME && a.is_open(w.id)).map(|w| (w.id, w.spec.arg, w.spec.output.clone())).collect();
    for (win, id, out) in &open {
        if !l.iter().any(|w| w.id == *id && w.out == *out) {
            a.close(*win);
        }
    }
    for w in &l {
        let (ww, wh) = dims(w);
        let (size, margin) = (((ww + 2. * PAD) as u32, (wh + 2. * PAD) as u32), ((w.y - PAD) as i32, 0, 0, (w.x - PAD) as i32));
        let layer = if w.when == "top" { Layer::Top } else { Layer::Bottom };
        match open.iter().find(|o| o.1 == w.id && o.2 == w.out) {
            Some(o) => a.place(o.0, |s| (s.size, s.margin, s.layer) = (size, margin, layer)),
            None => _ = a.open(Spec { size, margin, layer, arg: w.id, fade: 160, ..Spec::layer(NAME, &w.out, view) }),
        }
    }
}
/// With each new minute
pub fn minute(a: &mut App) {
    if has(a, "weather") {
        weather::shown(a);
    }
    // shortcut: a folder is read once a minute and when it is opened from here; watch it with
    // inotify if that turns out too slow
    let l: Vec<String> = a.s.desktop.list.iter().filter(|w| w.kind == "folder" && w.size > 0).map(|w| w.arg.clone()).collect();
    if l.is_empty() {
        a.s.desktop.folders.clear();
    } else {
        a.bg(move || l.into_iter().map(|p| {
            let mut v: Vec<(String, bool)> = std::fs::read_dir(&p).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().is_dir())).filter(|e| !e.0.starts_with('.')).collect();
            v.sort_by_key(|e| (!e.1, e.0.to_lowercase()));
            v.truncate(12);
            (p, v)
        }).collect::<HashMap<_, _>>(), |a, m| if a.s.desktop.folders != m {
            a.s.desktop.folders = m;
            redraw(a, &["folder"]);
        });
    }
    redraw(a, &["clock", "analog", "hello", "calendar", "anime", "chibi"]);
    chibi::minute(a);
}
/// Notes were saved
pub fn note_changed(a: &mut App) {
    if !has(a, "note") {
        return;
    }
    let p = a.store.dir.join("notes.json");
    a.bg(move || {
        let v: Value = std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        v[0]["text"].as_str().unwrap_or("").chars().take(800).collect::<String>()
    }, |a, t| {
        a.s.desktop.note = t;
        redraw(a, &["note"]);
    });
}
/// Moving things go on when they can be seen again.
pub fn wake(a: &mut App) {
    if a.s.desktop.list.iter().any(|w| w.when == "free") {
        windows(a);
    }
    chibi::update(a);
    cat::update(a);
    let l: Vec<u64> = a.s.desktop.pics.iter().filter(|(_, p)| !p.runs && p.moves()).map(|p| *p.0).collect();
    for id in l {
        step(a, id);
    }
}
/// The next frame, for as long as it can be seen
fn step(a: &mut App, id: u64) {
    let on = find(a, id).is_some_and(|w| free(a, w)) && a.wl.lock.is_none() && !a.theme.calm && !crate::battery::saving(a);
    let Some(p) = a.s.desktop.pics.get_mut(&id).filter(|p| p.moves()) else { return };
    p.runs = on;
    if on {
        let wait = p.frames[p.at].1;
        a.after(wait, move |a| {
            let Some(p) = a.s.desktop.pics.get_mut(&id).filter(|p| p.runs) else { return };
            match p.more.as_ref().map(|m| m.try_recv()) {
                Some(Ok((i, ms))) => p.frames = vec![(Img::new(i), ms)],
                // Not ready yet: soon
                Some(Err(_)) => p.frames.iter_mut().for_each(|f| f.1 = 20),
                None => p.at = (p.at + 1) % p.frames.len(),
            }
            if let Some(w) = a.wins.iter().find(|w| w.spec.name == NAME && w.spec.arg == id).map(|w| w.id) {
                a.redraw_win(w);
            }
            step(a, id);
        });
    }
}
/// GIFs up to this many pictures stay in memory; longer ones are read again as they play.
const FRAMES: usize = 40;
/// Most bytes one of them may take on the disk
const ROOM: usize = 400 << 20;
type Frame = (tiny_skia::Pixmap, u64);
/// A file without a name: it is gone when closed, also after a crash.
fn scratch() -> std::io::Result<std::fs::File> {
    let d = std::path::PathBuf::from(sys::home()).join(".cache/macshell");
    std::fs::create_dir_all(&d)?;
    std::fs::OpenOptions::new().read(true).write(true).mode(0o600).custom_flags(libc::O_TMPFILE).open(&d)
}
fn gif(data: Arc<Vec<u8>>, w: u32, h: u32) -> impl Iterator<Item = Frame> {
    struct Bytes(Arc<Vec<u8>>);
    impl AsRef<[u8]> for Bytes {
        fn as_ref(&self) -> &[u8] {
            &self.0
        }
    }
    let d = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(Bytes(data))).ok();
    d.into_iter().flat_map(|d| image::AnimationDecoder::into_frames(d).map_while(Result::ok)).map(move |f| {
        let (n, m) = f.delay().numer_denom_ms();
        // Browsers take very short times as a tenth of a second too.
        let ms = match n / m.max(1) { 0..=10 => 100, n => n as u64 };
        let img = image::DynamicImage::from(f.into_buffer()).resize_to_fill(w, h, image::imageops::FilterType::Triangle);
        (from_rgba(img.into_rgba8()), ms)
    })
}
/// The pictures of a file; for a long GIF the first one, and where the others come from
fn frames(path: &str, w: u32, h: u32) -> (Vec<Frame>, Option<Receiver<Frame>>) {
    let Ok(data) = std::fs::read(path) else { return (vec![], None) };
    if !data.starts_with(b"GIF8") {
        return (decode(&data, w, h, true).map(|p| (p, 0)).into_iter().collect(), None);
    }
    let data = Arc::new(data);
    let mut l: Vec<Frame> = gif(data.clone(), w, h).take(FRAMES + 1).collect();
    if l.len() <= FRAMES {
        return (l, None);
    }
    l.truncate(1);
    let (tx, rx) = sync_channel(1);
    // Waits while nobody takes one, and ends when the widget is gone.
    std::thread::spawn(move || {
        // Unpacking a large GIF is work: the small pictures go to the disk, for all later rounds.
        let mut file = scratch().ok();
        let mut times = vec![];
        for (i, ms) in gif(data.clone(), w, h) {
            if file.as_mut().is_some_and(|f| times.len() * i.data().len() > ROOM || f.write_all(i.data()).is_err()) {
                file = None;
            }
            times.push(ms);
            if tx.send((i, ms)).is_err() {
                return;
            }
        }
        if let Some(mut f) = file {
            drop(data);
            while f.rewind().is_ok() {
                for ms in &times {
                    let mut b = vec![0; w as usize * h as usize * 4];
                    let Some(i) = f.read_exact(&mut b).ok().and_then(|_| tiny_skia::Pixmap::from_vec(b, tiny_skia::IntSize::from_wh(w, h)?)) else { return };
                    if tx.send((i, *ms)).is_err() {
                        return;
                    }
                }
            }
            return;
        }
        while gif(data.clone(), w, h).all(|f| tx.send(f).is_ok()) {}
    });
    (l, Some(rx))
}
fn want_pic(a: &mut App, id: u64, of: (String, u32, u32)) {
    if a.s.desktop.pics.get(&id).is_some_and(|p| p.of == of) {
        return;
    }
    // The old one stays until the new one is there.
    let old = a.s.desktop.pics.remove(&id).filter(|p| p.of.0 == of.0).map_or(vec![], |mut p| { let n = p.at.min(p.frames.len().saturating_sub(1)); if p.frames.is_empty() { vec![] } else { vec![p.frames.swap_remove(n)] } });
    a.s.desktop.pics.insert(id, Pic { of: of.clone(), frames: old, at: 0, runs: false, more: None });
    let j = of.clone();
    a.bg(move || frames(&j.0, j.1, j.2), move |a, (l, more)| {
        let Some(p) = a.s.desktop.pics.get_mut(&id).filter(|p| p.of == of) else { return };
        p.more = more;
        (p.frames, p.at) = (l.into_iter().map(|(p, ms)| (Img::new(p), ms)).collect(), 0);
        redraw(a, &["photo"]);
        step(a, id);
    });
}

// ---- menus
fn back(to: impl Fn(&mut App) -> Vec<Item> + 'static) -> Item {
    sub("‹ Back", to)
}
fn sub(label: &str, items: impl Fn(&mut App) -> Vec<Item> + 'static) -> Item {
    Item { stay: true, ..item(label, move |a| {
        let l = items(a);
        menu::replace(a, l);
    }) }
}
/// The right click on the empty desktop
pub fn open_menu(a: &mut App, out: &str, x: f32, y: f32) {
    let l = main_menu(a, out.into(), (x, y));
    menu::open(a, "desktop", out, At::Point(x, y), l);
}
fn main_menu(a: &mut App, out: String, at: (f32, f32)) -> Vec<Item> {
    let (o, p, q, s) = (out.clone(), out.clone(), out.clone(), out);
    let (by, shown) = (arranged(a), a.store.bool("desktop", "files", true));
    let (show, fixed) = (a.store.bool("desktop", "show", true), a.store.bool("desktop", "fixed", false));
    vec![
        item("New Folder", move |a| new_folder(a, &q, Some(at))),
        line(),
        item("Clean Up", clean_up).off(by != "none"),
        sub("Sort By  ›", move |a| {
            let (s, now) = (s.clone(), arranged(a));
            let mut l = vec![back(move |a| main_menu(a, s.clone(), at)), line()];
            l.extend(ARRANGE.iter().map(|(k, name)| item(*name, move |a| a.set("desktop", "arrange", (*k).into())).check(now == *k)));
            l
        }),
        line(),
        sub("Add Widget  ›", move |_| {
            let o2 = o.clone();
            let mut l = vec![back(move |a| main_menu(a, o2.clone(), at)), line()];
            l.extend(KINDS.iter().filter(|k| k.0 != "app").map(|k| {
                let o = o.clone();
                item(k.1, move |a| wish(a, k.0, &o, Some(at))).icon(k.2)
            }));
            l
        }),
        sub("Add App  ›", move |a| {
            let o2 = p.clone();
            let mut l = vec![back(move |a| main_menu(a, o2.clone(), at)), line()];
            let pins = crate::dock::pins(a);
            l.extend(pins.iter().filter_map(|p| a.s.apps.lookup(p)).map(|e| {
                let (o, id) = (p.clone(), e.id.clone());
                item(&e.name, move |a| add_at(a, "app", &id, &o, Some(at)))
            }));
            l.extend([line(), item("Another…", |a| shell(a, &["settings", "open", "desktop"]))]);
            l
        }),
        line(),
        item("Show Widgets", move |a| a.set("desktop", "show", (!show).into())).check(show),
        item("Show Files", move |a| {
            a.set("desktop", "files", (!shown).into());
            files(a);
        }).check(shown),
        item("Keep Them in Place", move |a| a.set("desktop", "fixed", (!fixed).into())).check(fixed),
        line(),
        item("Change Wallpaper…", |a| shell(a, &["settings", "open", "wallpaper"])),
        item("Appearance…", |a| shell(a, &["settings", "open", "appearance"])),
        item("Desktop Settings…", |a| shell(a, &["settings", "open", "desktop"])),
        line(),
        item("Open Files", |a| { let h = sys::home(); sys::open_path(a, &h) }),
        item("Open Terminal", |a| a.niri_spawn(&["alacritty"])),
        item("Take Screenshot…", |a| shell(a, &["screenshot", "open"])),
    ]
}
fn widget_menu(a: &mut App, id: u64, out: &str, at: (f32, f32)) {
    let Some(w) = find(a, id).cloned() else { return };
    let mut l = vec![menu::info(name(a, &w)), line()];
    for (i, s) in SIZES.into_iter().enumerate() {
        l.push(item(s, move |a| change(a, id, |w| w.size = i)).check(w.size == i));
    }
    match w.kind.as_str() {
        "anime" | "chibi" => {
            l.insert(2, item("Talk…", move |a| chibi::talk(a, id)));
            l.insert(3, line());
            l.push(line());
            l.extend(WHEN.map(|(k, name)| item(name, move |a| change(a, id, |w| w.when = k.into())).check(w.when == k)));
            l.push(line());
            let kind = w.kind.clone();
            l.push(sub("Who  ›", move |a| {
                let now = find(a, id).map_or(String::new(), |w| w.arg.clone());
                let mut l: Vec<Item> = cast(&kind).into_iter().map(|c| item(c.name, move |a| change(a, id, |w| w.arg = c.id.into())).check(now == c.id)).collect();
                l.push(item("Own Picture…", move |a| settings::ask(a, false, move |a, p| change(a, id, |w| w.arg = p))).check(now.starts_with('/')));
                l
            }));
        }
        FILE => {
            let (p, q, z) = (w.arg.clone(), w.arg.clone(), w.arg.clone());
            l.splice(2..2, [
                item("Open", move |a| click(a, id)),
                item("Show in Files", move |a| sys::open_path(a, spotlight::split(&p).0)),
                item("Rename…", move |a| winrules::ask_file(a, q.clone())),
                item("Move to Trash", move |a| trash(a, z.clone())),
                line(),
            ]);
        }
        "photo" => l.extend([line(), item("Another Picture…", move |a| settings::ask(a, false, move |a, p| change(a, id, |w| w.arg = p)))]),
        "folder" => l.extend([line(), item("Another Folder…", move |a| settings::ask(a, true, move |a, p| change(a, id, |w| w.arg = p)))]),
        _ => {}
    }
    l.extend([line(), item("Desktop Settings…", |a| shell(a, &["settings", "open", "desktop"]))]);
    if w.kind != FILE {
        l.push(item("Remove Widget", move |a| remove(a, id)));
    }
    menu::open(a, "widget", out, At::Point(at.0, at.1), l);
}
fn click(a: &mut App, id: u64) {
    let Some(w) = find(a, id).cloned() else { return };
    let open = |a: &mut App, page: &str| shell(a, &["settings", "open", page]);
    match w.kind.as_str() {
        "app" => if let Some(e) = a.s.apps.lookup(&w.arg) { a.launch(&e, None) },
        "folder" | FILE => sys::open_path(a, &w.arg),
        "anime" | "chibi" => chibi::pat(a, id),
        "cat" => cat::pat(a),
        "monitor" => shell(a, &["monitor", "open"]),
        "battery" => open(a, "battery"),
        "weather" => open(a, "weather"),
        "note" => shell(a, &["notes", "open"]),
        "music" => playing::toggle(a, &w.out, None),
        _ => {}
    }
}
/// Pressed, moved or let go somewhere on the widget
fn hand(a: &mut App, id: u64, ev: Ev) {
    let Some(w) = find(a, id).cloned() else { return };
    match ev.what {
        What::Press(1) => a.s.desktop.drag = Some(Drag { id, from: (ev.x, ev.y), at: (w.x, w.y), win: None }),
        What::Press(3) => widget_menu(a, id, &w.out, (w.x + ev.x - PAD, w.y + ev.y - PAD)),
        What::Drag => {
            let fixed = a.store.bool("desktop", "fixed", false);
            let (o, (ww, wh)) = (a.out(&w.out), dims(&w));
            let Some(d) = a.s.desktop.drag.as_mut().filter(|d| d.id == id) else { return };
            let (dx, dy) = (ev.x - d.from.0, ev.y - d.from.1);
            if fixed || d.win.is_none() && dx.hypot(dy) < 6. {
                return;
            }
            // To lines 10 apart, so that they are easily in a row
            let snap = |v: f32, most: f32| ((v / 10.).round() * 10.).min(most).max(0.);
            d.at = (snap(w.x + dx, o.w as f32 - ww), snap(w.y + dy, o.h as f32 - wh));
            let margin = ((d.at.1 - PAD) as i32, 0, 0, (d.at.0 - PAD) as i32);
            match d.win {
                Some(win) => a.place(win, |s| s.margin = margin),
                None => {
                    // The widget itself stays: the pointer is counted from its corner.
                    let win = a.open(Spec { size: ((ww + 2. * PAD) as u32, (wh + 2. * PAD) as u32), margin, arg: id, layer: Layer::Top, ..Spec::layer("widgetDrag", &w.out, view) });
                    if let Some(d) = &mut a.s.desktop.drag {
                        d.win = Some(win);
                    }
                    if chibi::KINDS.contains(&w.kind.as_str()) {
                        chibi::hold(a, id, true);
                    }
                }
            }
        }
        What::Release(1, inside) => {
            let Some(d) = a.s.desktop.drag.take() else { return };
            match d.win {
                Some(win) => {
                    change(a, id, |x| (x.x, x.y, x.out) = (d.at.0, d.at.1, w.out));
                    a.close(win);
                    if chibi::KINDS.contains(&w.kind.as_str()) {
                        chibi::hold(a, id, false);
                    }
                }
                None if inside && is_icon(&w) && a.store.str("desktop", "open", "single") == "double" => {
                    let twice = a.s.desktop.clicked.take().is_some_and(|(i, t)| i == id && t.elapsed().as_millis() < 400);
                    if twice { click(a, id) } else { a.s.desktop.clicked = Some((id, std::time::Instant::now())) }
                }
                None if inside => click(a, id),
                None => {}
            }
        }
        _ => {}
    }
}

// ---- drawing
fn view(a: &mut App, ui: &mut Ui) {
    let id = a.arg(ui.win);
    let Some(w) = find(a, id).cloned() else { return };
    let ghost = a.s.desktop.drag.as_ref().and_then(|d| d.win) == Some(ui.win);
    let b = r(PAD, PAD, ui.w - 2. * PAD, ui.h - 2. * PAD);
    if ghost {
        ui.input_only(vec![]);
    } else {
        // Above windows only the figure itself takes the pointer.
        let b = if w.kind == "chibi" { r(b.cx() - b.h * 0.2, b.y + 60., b.h * 0.4, b.h - 60.) } else { b };
        ui.input_only(vec![b]);
        if w.kind == "chibi" {
            ui.enter(b, move |a, on| if on { chibi::greet(a, id) });
        }
        ui.on(b, move |a, ev| hand(a, id, ev));
    }
    let bare = matches!(w.kind.as_str(), "clock" | "hello" | "app" | FILE | "anime" | "chibi" | "cat" | "photo") || w.kind == "folder" && w.size == 0;
    let round = match ui.th.kit { Kit::Mac => 22., Kit::Material => 28., Kit::Fluent => 8., Kit::Gnome => 14., Kit::Omarchy => 0. };
    let look = a.store.str("desktop", "look", "glass");
    if bare || look == "clear" {
        // On the wallpaper itself: white, with a shadow behind
        ui.th.ink = Col::WHITE;
    } else if w.kind != "weather" || w.size == 0 {
        if look == "solid" {
            ui.c.shadow(b, round, 16., 5., 0.25);
            let c = ui.th.base;
            ui.c.rect(b, round, c.a(1.));
        } else {
            ui.panel(b, round);
        }
    }
    let i = b.inset(14.);
    match w.kind.as_str() {
        "clock" => clock(a, ui, b),
        "analog" => analog(ui, b.inset(10.)),
        "hello" => hello(ui, b),
        "calendar" => calendar(a, ui, i),
        "weather" => forecast(a, ui, b),
        "monitor" => monitor(a, ui, i, w.size),
        "battery" => charge(a, ui, i),
        "music" => music(a, ui, i, w.size),
        "photo" => photo(a, ui, b, &w, round),
        "note" => note(a, ui, i),
        "folder" if w.size > 0 => folder(a, ui, i, &w),
        "folder" | "app" | FILE => icon(a, ui, b, &w),
        "anime" => {
            chibi::draw(a, ui, r(b.x, b.y + 34., b.w, b.h - 34.), &w.arg, id, false);
            chibi::bubble(a, ui, b, b.y + 28., id);
        }
        "chibi" => {
            chibi::draw(a, ui, r(b.x, b.y + 40., b.w, b.h - 40.), &w.arg, id, true);
            chibi::bubble(a, ui, b, b.y + 44., id);
        }
        _ => cat::draw(a, ui, b.x, b.y + b.h - 30. * b.w / 44., b.w / 44.),
    }
    if !ghost && a.s.desktop.drag.as_ref().is_some_and(|d| d.id == id && d.win.is_some()) {
        ui.c.fade(0.35);
    }
}
/// White text that can be read on any picture
fn on_picture(ui: &mut Ui, b: R, t: &str, f: Font, al: Al) {
    for (dx, dy) in [(0., 1.), (1., 1.5), (-1., 1.5), (0., 3.)] {
        ui.text(r(b.x + dx, b.y + dy, b.w, b.h), t, f.color(Col::BLACK.a(0.22)), al);
    }
    ui.text(b, t, f.color(Col::WHITE), al);
}
fn clock(a: &App, ui: &mut Ui, b: R) {
    let t = bar::time(if a.store.bool("clock", "hours24", true) { "%H:%M" } else { "%-I:%M" }, None);
    on_picture(ui, r(b.x, b.y, b.w, b.h * 0.74), &t, font(b.h * 0.62).bold(), Al::Center);
    on_picture(ui, r(b.x, b.y + b.h * 0.72, b.w, b.h * 0.25), &bar::time("%A, %-d %B", None), font((b.h * 0.14).max(13.)).semi(), Al::Center);
}
fn analog(ui: &mut Ui, b: R) {
    let th = ui.th;
    let (cx, cy, z) = (b.cx(), b.cy(), b.w.min(b.h) / 2.);
    let n: Vec<f32> = bar::time("%I %M", None).split(' ').filter_map(|n| n.parse().ok()).collect();
    let (h, m) = (n[0] % 12. + n[1] / 60., n[1]);
    let at = |turn: f32, d: f32| { let t = turn * std::f32::consts::TAU; (cx + d * t.sin(), cy - d * t.cos()) };
    let hand = |ui: &mut Ui, turn: f32, from: f32, to: f32, w: f32, c: Col| {
        let (p, q) = (at(turn, from), at(turn, to));
        let mut l = tiny_skia::PathBuilder::new();
        l.move_to(p.0, p.1);
        l.line_to(q.0, q.1);
        if let Some(l) = l.finish() {
            ui.c.stroke(&l, w, c);
        }
    };
    for i in 0..12 {
        hand(ui, i as f32 / 12., z * if i % 3 == 0 { 0.82 } else { 0.88 }, z * 0.96, if i % 3 == 0 { 3. } else { 1.5 }, th.ink.a(if i % 3 == 0 { 0.9 } else { 0.45 }));
    }
    hand(ui, h / 12., 0., z * 0.5, z * 0.075, th.ink);
    hand(ui, m / 60., 0., z * 0.78, z * 0.05, th.ink);
    ui.c.rect(r(cx - z * 0.07, cy - z * 0.07, z * 0.14, z * 0.14), z * 0.07, th.primary);
}
fn hello(ui: &mut Ui, b: R) {
    let hour: u32 = bar::time("%H", None).parse().unwrap_or(12);
    let t = match hour { 5..=10 => "Good morning", 11..=17 => "Good afternoon", 18..=22 => "Good evening", _ => "Good night" };
    let name = settings::user_name();
    let first = name.split(' ').next().unwrap_or("");
    on_picture(ui, r(b.x, b.y, b.w, b.h * 0.6), &format!("{t}, {first}"), font(b.h * 0.32).bold(), Al::Left);
    on_picture(ui, r(b.x, b.y + b.h * 0.58, b.w, b.h * 0.34), &bar::time("It is %A, %-d %B", None), font(b.h * 0.19).medium(), Al::Left);
}
fn calendar(a: &App, ui: &mut Ui, b: R) {
    let th = ui.th;
    let n: Vec<i64> = bar::time("%Y %m %d", None).split(' ').filter_map(|n| n.parse().ok()).collect();
    let (first, today) = (center::day_number(n[0], n[1], 1), center::day_number(n[0], n[1], n[2]));
    let next = if n[1] == 12 { center::day_number(n[0] + 1, 1, 1) } else { center::day_number(n[0], n[1] + 1, 1) };
    let start = center::week_start(a);
    let grid = first - (center::weekday(first) - start).rem_euclid(7);
    let (cw, top) = (b.w / 7., b.y + 24.);
    let ch = (b.bottom() - top) / 7.;
    ui.text(r(b.x + 4., b.y - 2., b.w, 22.), &bar::time("%B", None), font(14.).bold().color(th.primary), Al::Left);
    for d in 0..7 {
        ui.text(r(b.x + d as f32 * cw, top, cw, ch), ["S", "M", "T", "W", "T", "F", "S"][((start + d) % 7) as usize], font(10.5).semi().color(th.dim()), Al::Center);
    }
    for day in first..next {
        let i = day - grid;
        let c = r(b.x + (i % 7) as f32 * cw, top + (i / 7 + 1) as f32 * ch, cw, ch);
        if day == today {
            let z = cw.min(ch).min(28.);
            ui.c.rect(c.mid(z, z), z / 2., th.primary);
        }
        ui.text(c, &(day - first + 1).to_string(), font((ch * 0.48).clamp(11., 14.)).color(if day == today { th.on } else if matches!(center::weekday(day), 0 | 6) { th.dim() } else { th.ink }), Al::Center);
    }
}
fn forecast(a: &mut App, ui: &mut Ui, b: R) {
    let th = ui.th;
    let Some(n) = &a.s.weather.now else {
        if b.w > 200. {
            ui.panel(b, 18.);
        }
        ui.para(b.x + 14., b.cy() - 18., b.w - 28., if weather::city(a).is_empty() { "Click to choose your city" } else { "No weather yet" }, font(13.).color(th.dim()), 2, Al::Center);
        return;
    };
    if b.w > 200. {
        center::weather_card(a, ui, b.x, b.y);
        return;
    }
    let (city, temp, code, day) = (n.city.clone(), n.temp, n.code, n.day);
    let b = b.inset(14.);
    ui.text(r(b.x, b.y, b.w, 20.), &city, font(14.).semi(), Al::Left);
    ui.text(r(b.x, b.y + 22., b.w, 48.), &weather::degrees(a, temp), font(40.).w(300), Al::Left);
    ui.glyph_filled(r(b.x, b.bottom() - 46., 26., 26.), weather::icon(code, day), 24., th.primary);
    ui.text(r(b.x, b.bottom() - 19., b.w, 18.), weather::condition(code), font(12.5).color(th.dim()), Al::Left);
}
fn ring(ui: &mut Ui, b: R, v: f32, c: Col, glyph: &str, text: &str) {
    let (z, th) = (b.w.min(b.h), ui.th);
    let w = z * 0.11;
    for (t, c) in [(1., th.ink.a(0.13)), (v.clamp(0.01, 1.), c)] {
        if let Some(p) = battery::arc(b.cx(), b.cy(), (z - w) / 2., t) {
            ui.c.stroke(&p, w, c);
        }
    }
    if text.is_empty() {
        return ui.glyph(b, glyph, z * 0.42, th.ink);
    }
    ui.glyph(r(b.x, b.cy() - z * 0.29, b.w, z * 0.28), glyph, z * 0.25, th.dim());
    ui.text(r(b.x, b.cy() - z * 0.02, b.w, z * 0.26), text, font(z * 0.2).semi(), Al::Center);
}
fn monitor(a: &App, ui: &mut Ui, b: R, size: usize) {
    let th = ui.th;
    let l = [("cpu", "memory", th.primary), ("ram", "memory_alt", th.green), ("disk", "hard_drive", Col::hex(0xff9f43)), ("temp", "thermostat", th.red)];
    let l: Vec<_> = l.into_iter().filter_map(|(id, g, c)| Some((id, g, c, stats::share(&a.s.stats, id)?))).collect();
    let n = if size == 0 { 2 } else { 4 };
    let rows = if size == 0 { 2 } else { 1 };
    let (cw, ch) = (b.w / n as f32, if size == 2 { 82. } else { b.h / rows as f32 });
    for (i, (id, g, c, v)) in l.into_iter().enumerate() {
        let c1 = r(b.x + (i % n) as f32 * cw, b.y + (i / n) as f32 * ch, cw, ch);
        let z = cw.min(ch) - 8.;
        ring(ui, c1.mid(z, z), v, c, g, &format!("{:.0}{}", v * 100., if id == "temp" { "°" } else { "%" }));
    }
    if size == 2 {
        for (i, id) in ["cpu", "ram"].into_iter().enumerate() {
            let g = r(b.x + i as f32 * (b.w / 2. + 4.), b.y + 100., b.w / 2. - 4., b.h - 100.);
            ui.text(r(g.x, g.y - 6., g.w, 16.), ["Processor", "Memory"][i], font(11.).color(th.dim()), Al::Left);
            crate::monitor::graph(ui, r(g.x, g.y + 14., g.w, g.h - 14.), stats::past(&a.s.stats, id), 1., [th.primary, th.green][i]);
        }
    }
}
fn charge(a: &App, ui: &mut Ui, b: R) {
    let (s, th) = (&a.s.battery, ui.th);
    if !s.present {
        return ui.text(b, "No battery", font(13.).color(th.dim()), Al::Center);
    }
    let c = if s.level <= 20 && !s.plugged { th.red } else { th.green };
    ring(ui, b, s.level as f32 / 100., c, if s.plugged { "bolt" } else { "battery_full" }, &format!("{}%", s.level));
}
fn music(a: &mut App, ui: &mut Ui, b: R, size: usize) {
    let th = ui.th;
    let p = media::active(a).cloned();
    let (title, artist) = p.as_ref().map_or(("Nothing is playing".into(), String::new()), |p| (p.title.clone(), p.artist.clone()));
    let playing = p.as_ref().is_some_and(|p| p.playing);
    let (cover, text, keys) = match size {
        0 => (r(b.x, b.y, 62., 62.), r(b.x, b.y + 68., b.w, 36.), r(b.right() - 40., b.y + 10., 40., 40.)),
        1 => (r(b.x, b.y, b.h, b.h), r(b.x + b.h + 14., b.y + 2., b.w - b.h - 14., 36.), r(b.x + b.h + 14., b.bottom() - 40., b.w - b.h - 14., 38.)),
        _ => (r(b.x, b.y, b.w, b.w), r(b.x, b.y + b.w + 8., b.w, 36.), r(b.x, b.bottom() - 36., b.w, 36.)),
    };
    playing::cover(a, ui, cover, 10.);
    ui.text(r(text.x, text.y, text.w, 19.), &title, font(13.5).semi(), Al::Left);
    ui.text(r(text.x, text.y + 18., text.w, 18.), &artist, font(12.).color(th.dim()), Al::Left);
    let main = keys.mid(36., 36.);
    let on = p.is_some();
    ui.icon_button(main, if playing { "pause" } else { "play_arrow" }, 26., on, media::play_pause);
    if size > 0 {
        ui.icon_button(r(main.x - 48., main.y, 36., 36.), "skip_previous", 22., on, media::previous);
        ui.icon_button(r(main.x + 48., main.y, 36., 36.), "skip_next", 22., on, media::next);
    }
}
fn photo(a: &mut App, ui: &mut Ui, b: R, w: &Widget, round: f32) {
    let px = |v: f32| (v * ui.c.s).round() as u32;
    want_pic(a, w.id, (w.arg.clone(), px(b.w), px(b.h)));
    let p = &a.s.desktop.pics[&w.id];
    if let Some((i, _)) = p.frames.get(p.at) {
        ui.c.image(i, b, round, 1.);
    } else {
        ui.c.rect(b, round, Col::BLACK.a(0.25));
        ui.glyph(b, "image", 34., Col::WHITE.a(0.7));
    }
}
fn note(a: &App, ui: &mut Ui, b: R) {
    let (th, t) = (ui.th, &a.s.desktop.note);
    let (head, rest) = t.trim().split_once('\n').unwrap_or((t.trim(), ""));
    ui.text(r(b.x, b.y, b.w - 22., 20.), if head.is_empty() { "No notes yet" } else { head }, font(14.).bold(), Al::Left);
    ui.glyph(r(b.right() - 18., b.y + 1., 18., 18.), "sticky_note_2", 17., th.primary);
    ui.para(b.x, b.y + 28., b.w, if head.is_empty() { "Click to write one" } else { rest.trim() }, font(13.).color(th.ink.a(0.8)), ((b.h - 28.) / 18.) as u32, Al::Left);
}
fn icon(a: &mut App, ui: &mut Ui, b: R, w: &Widget) {
    let t = name(a, w);
    let z = b.h - 38.;
    let i = r(b.cx() - z / 2., b.y + 4., z, z);
    let img = match w.kind.as_str() {
        "folder" => "folder".into(),
        FILE => spotlight::file_icon(&t, a.s.desktop.dirs.contains(&w.arg)).into(),
        _ => a.s.apps.icon(&w.arg),
    };
    let over = ui.hover(b);
    let k = ui.anim(b, over, 120);
    ui.c.rect(b, 12., Col::WHITE.a(0.16 * k));
    ui.app_icon(i, &img, (z * ui.c.s).round() as u32, "app", None, 1.);
    on_picture(ui, r(b.x + 3., b.bottom() - 26., b.w - 6., 20.), &t, font(12.5).medium(), Al::Center);
}
fn folder(a: &mut App, ui: &mut Ui, b: R, w: &Widget) {
    let th = ui.th;
    ui.icon(r(b.x, b.y - 2., 22., 22.), "folder", 1.);
    let t = name(a, w);
    ui.text(r(b.x + 28., b.y - 2., b.w - 28., 22.), &t, font(13.5).semi(), Al::Left);
    let l = a.s.desktop.folders.get(&w.arg).cloned().unwrap_or_default();
    if l.is_empty() {
        return ui.text(r(b.x, b.y + 22., b.w, b.h - 22.), "Empty", font(12.5).color(th.dim()), Al::Center);
    }
    let (n, rows) = if w.size == 1 { (3, 2) } else { (4, 3) };
    let (cw, ch) = (b.w / n as f32, (b.h - 26.) / rows as f32);
    for (i, (name, dir)) in l.iter().enumerate().take(n * rows) {
        let c = r(b.x + (i % n) as f32 * cw, b.y + 28. + (i / n) as f32 * ch, cw, ch);
        let p = format!("{}/{name}", w.arg);
        if ui.click(c.inset(1.), move |a| sys::open_path(a, &p)) {
            ui.c.rect(c.inset(1.), 8., th.ink.a(0.1));
        }
        ui.icon(r(c.cx() - 18., c.y + 4., 36., 36.), spotlight::file_icon(name, *dir), 1.);
        ui.text(r(c.x + 3., c.y + 41., c.w - 6., 16.), name, font(10.5), Al::Center);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn places() {
        let room = r(14., 44., 1000., 600.);
        let mut l: Vec<Widget> = vec![];
        for i in 0..12 {
            let mut w = Widget { id: i, kind: "battery".into(), size: 1, ..Widget::default() };
            free_place(&l, &mut w, room);
            assert!(w.x >= room.x && w.y >= room.y && w.x + 158. <= room.right() && w.y + 158. <= room.bottom());
            assert!(!l.iter().any(|o| overlap(o, &w)), "{w:?}");
            l.push(w);
        }
        assert_eq!((l[0].x, l[0].y), (1014. - 158., 44.));
        // Not ours, too large a size
        assert!(read(&json!({ "id": 1, "kind": "bomb" })).is_none() && read(&json!({ "id": 1, "kind": "cat", "size": 9 })).unwrap().size == 2);
    }
    #[test]
    fn clears_up() {
        let room = r(14., 42., 1892., 1000.);
        let at = |l: &[Widget]| l.iter().map(|w| (w.x, w.y)).collect::<Vec<_>>();
        let icon = |id, x, y| Widget { id, kind: "app".into(), x, y, ..Widget::default() };
        let clock = Widget { id: 9, kind: "clock".into(), size: 2, x: 1550., y: 50., ..Widget::default() };
        let icons = [icon(1, 10., 40.), icon(2, 20., 220.), icon(3, 0., 130.), icon(4, 0., 131.)];
        for flow in [false, true] {
            let mut l = [vec![clock.clone()], icons.to_vec()].concat();
            tidy(&mut l.iter_mut().collect::<Vec<_>>(), room, flow, 8.);
            for (i, w) in l.iter().enumerate() {
                assert!(w.x >= room.x && w.y >= room.y && w.x + dims(w).0 <= room.right() && w.y + dims(w).1 <= room.bottom(), "{w:?}");
                assert!(!l[..i].iter().any(|o| overlap(o, w)), "{w:?}");
            }
            // The nearest are on the left, where they were; in order they start under the clock.
            assert!(if flow { l[1].x > 1800. && l[1].y > 240. && l[2].y > l[1].y } else { l[1].x < 60. && l[1].x == l[2].x && l[1].y < l[3].y });
            let once = at(&l);
            tidy(&mut l.iter_mut().collect::<Vec<_>>(), room, flow, 8.);
            assert_eq!(once, at(&l));
        }
        // More than fit
        let mut l: Vec<Widget> = (0..500).map(|i| icon(i, 0., 0.)).collect();
        tidy(&mut l.iter_mut().collect::<Vec<_>>(), room, true, 8.);
    }
    #[test]
    fn names_never_overwrite() {
        let d = std::env::temp_dir().join(format!("macshell-names-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["a", "b", ".c"] {
            std::fs::write(d.join(n), n).unwrap();
        }
        let a = d.join("a").to_str().unwrap().to_string();
        assert!(["b", "", "..", "x/y"].iter().all(|n| renamed(&a, n).is_err()));
        assert_eq!(std::fs::read(d.join("b")).unwrap(), b"b");
        assert!(renamed(&a, "z").unwrap().ends_with("/z"));
        assert_eq!(read_files(&d).unwrap().iter().map(|f| spotlight::split(&f.0).1).collect::<Vec<_>>(), ["b", "z"]);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn long_gifs_are_streamed() {
        for (n, all) in [(5u8, 5), (60, 1)] {
            let p = std::env::temp_dir().join(format!("macshell-{n}-{}.gif", std::process::id()));
            let mut e = image::codecs::gif::GifEncoder::new(std::fs::File::create(&p).unwrap());
            e.encode_frames((0..n).map(|i| image::Frame::from_parts(image::RgbaImage::from_pixel(8, 8, image::Rgba([i * 4, 0, 0, 255])), 0, 0, image::Delay::from_numer_denom_ms(50, 1)))).unwrap();
            drop(e);
            let (l, more) = frames(p.to_str().unwrap(), 4, 4);
            std::fs::remove_file(p).unwrap();
            assert!(l.len() == all && l[0].1 == 50 && more.is_some() == (n == 60));
            // After the last one it starts over.
            if let Some(m) = more {
                assert_eq!(m.iter().take(130).count(), 130);
            }
        }
    }
}
