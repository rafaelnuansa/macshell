//! Storage: how full the disks are, and which folders in the home folder take the most
use super::Page;
use crate::{app::{App, output}, gfx::*};
use std::{path::{Path, PathBuf}, rc::Rc, time::Instant};

#[derive(Default)]
pub struct State {
    disks: Vec<Disk>,
    /// Path and bytes, largest first; the home folder itself comes first
    folders: Vec<(String, u64)>,
    counting: bool,
    counted: Option<Instant>,
    /// The folder looked into, what is in it, and whether each is a folder; None while counting
    at: Option<String>,
    inside: Option<Vec<(String, u64, bool)>>,
    /// What can be cleaned, and how much each takes
    junk: Vec<(Junk, u64)>,
    /// What waits for a second click, and what is being removed
    ask: String,
    busy: String,
}
#[derive(Clone, PartialEq, Debug)]
enum Junk {
    Trash,
    /// Of pacman, all but the installed versions
    Packages,
    Logs,
    /// Made again by its program when needed
    Cache(String),
}
impl Junk {
    fn name(&self) -> String {
        match self {
            Junk::Trash => "Trash".into(),
            Junk::Packages => "Old packages".into(),
            Junk::Logs => "System logs".into(),
            Junk::Cache(p) => p.strip_prefix(&crate::sys::home()).map_or(p.clone(), |s| format!("~{s}")),
        }
    }
    fn about(&self) -> &'static str {
        match self {
            Junk::Trash => "Gone for good after this",
            Junk::Packages => "Downloads of pacman; the installed versions stay. Asks for your password",
            Junk::Logs => "Keeps the newest 100 MB. Asks for your password",
            Junk::Cache(_) => "Its program makes this again; close it first",
        }
    }
    /// Removes it; false when that failed or the password was not given
    fn clean(&self) -> bool {
        match self {
            Junk::Trash => output(&["gio", "trash", "--empty"]).1,
            Junk::Packages => output(&["pkexec", "paccache", "-rk1"]).1,
            Junk::Logs => output(&["pkexec", "journalctl", "--vacuum-size=100M"]).1,
            // Looked at again: only ever a folder that `caches` allows
            Junk::Cache(p) => {
                let p = Path::new(p);
                caches(Path::new(&crate::sys::home())).iter().any(|c| c == p) && std::fs::read_dir(p).is_ok_and(|l| l.flatten().map(|e| {
                    // Links are removed, not followed.
                    if e.file_type().is_ok_and(|t| t.is_dir()) { std::fs::remove_dir_all(e.path()) } else { std::fs::remove_file(e.path()) }
                }).fold(true, |ok, r| ok && r.is_ok()))
            }
        }
    }
}
/// Folders below home that hold only copies: each in ~/.cache, and those of a few tools
fn caches(home: &Path) -> Vec<PathBuf> {
    let real = |p: &PathBuf| p.symlink_metadata().is_ok_and(|m| m.is_dir());
    let mut v: Vec<PathBuf> = std::fs::read_dir(home.join(".cache")).into_iter().flatten().flatten().map(|e| e.path()).filter(real).collect();
    v.extend([".npm/_cacache", ".cargo/registry/cache", ".cargo/registry/src", ".gradle/caches", ".bun/install/cache"].iter().map(|p| home.join(p)).filter(real));
    v
}
fn du(p: &str) -> u64 {
    sizes(&output(&["nice", "-n19", "timeout", "60", "du", "-xsB1", p]).0).first().map_or(0, |f| f.1)
}
fn junk() -> Vec<(Junk, u64)> {
    let home = crate::sys::home();
    let mut v = vec![(Junk::Trash, du(&format!("{home}/.local/share/Trash")))];
    if crate::apps::on_path("paccache") {
        // As much as it says it would free
        let t = output(&["paccache", "-dk1"]).0;
        v.push((Junk::Packages, freed(&t)));
    }
    v.push((Junk::Logs, du("/var/log/journal").saturating_sub(100 << 20)));
    let mut c: Vec<(Junk, u64)> = caches(Path::new(&home)).iter().map(|p| p.to_string_lossy().into_owned()).map(|p| (Junk::Cache(p.clone()), du(&p))).filter(|c| c.1 > 20 << 20).collect();
    c.sort_by_key(|c| std::cmp::Reverse(c.1));
    c.truncate(12);
    v.extend(c);
    v.retain(|j| j.1 > 1 << 20);
    v
}
/// "==> finished dry run: 12 candidates (disk space saved: 1.38 GiB)"
fn freed(t: &str) -> u64 {
    let Some((_, t)) = t.split_once("saved: ") else { return 0 };
    let mut p = t.trim_end().trim_end_matches(')').split(' ');
    let n: f64 = p.next().and_then(|n| n.parse().ok()).unwrap_or(0.);
    let k = match p.next().unwrap_or("").chars().next() { Some('K') => 10, Some('M') => 20, Some('G') => 30, Some('T') => 40, _ => 0 };
    (n * (1u64 << k) as f64) as u64
}
#[derive(Clone)]
struct Disk {
    at: String,
    device: String,
    kind: String,
    used: u64,
    free: u64,
}

fn disks() -> Vec<Disk> {
    let mut v: Vec<Disk> = vec![];
    for l in std::fs::read_to_string("/proc/mounts").unwrap_or_default().lines() {
        let p: Vec<&str> = l.split(' ').collect();
        let [device, at, kind, ..] = p[..] else { continue };
        // Spaces in names are written as octal numbers.
        let at = at.replace("\\040", " ");
        if !device.starts_with("/dev/") || device.starts_with("/dev/loop") {
            continue;
        }
        // Subvolumes and bind mounts repeat a disk: its shortest place stands for it.
        if let Some(d) = v.iter_mut().find(|d| d.device == device) {
            if at.len() < d.at.len() { d.at = at }
            continue;
        }
        let Ok(path) = std::ffi::CString::new(at.clone()) else { continue };
        let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(path.as_ptr(), &mut s) } == 0 && s.f_blocks > 0 {
            v.push(Disk { at, device: device.into(), kind: kind.into(), used: (s.f_blocks - s.f_bfree) * s.f_frsize, free: s.f_bavail * s.f_frsize });
        }
    }
    v.sort_by_key(|d| d.at.clone());
    v
}
/// What `du` prints: bytes, a tab and the path
fn sizes(text: &str) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = text.lines().filter_map(|l| l.split_once('\t')).filter_map(|(n, p)| Some((p.to_string(), n.parse().ok()?))).collect();
    v.sort_by_key(|f| std::cmp::Reverse(f.1));
    v
}
fn count(a: &mut App) {
    if std::mem::replace(&mut a.s.settings.data.storage.counting, true) {
        return;
    }
    // It reads the whole home folder, so everything else goes first.
    a.bg(|| sizes(&output(&["nice", "-n19", "ionice", "-c3", "timeout", "300", "du", "-xB1", "-d1", &crate::sys::home()]).0), |a, l| {
        let s = &mut a.s.settings.data.storage;
        (s.folders, s.counting, s.counted) = (l, false, Some(Instant::now()));
        a.redraw("settings");
    });
}
fn look_for_junk(a: &mut App) {
    a.bg(junk, |a, j| {
        a.s.settings.data.storage.junk = j;
        a.redraw("settings");
    });
}
/// Looks into a folder; None is the overview
fn go(a: &mut App, to: Option<String>) {
    let s = &mut a.s.settings.data.storage;
    (s.at, s.inside) = (to.clone(), None);
    s.ask.clear();
    super::to_top(a);
    a.redraw("settings");
    let Some(p) = to else { return };
    let q = p.clone();
    a.bg(move || {
        let l = sizes(&output(&["nice", "-n19", "timeout", "120", "du", "-xaB1", "-d1", &q]).0);
        l.into_iter().filter(|f| f.0 != q).take(60).map(|(p, n)| { let d = Path::new(&p).is_dir(); (p, n, d) }).collect::<Vec<_>>()
    }, move |a, l| {
        let s = &mut a.s.settings.data.storage;
        if s.at.as_ref() == Some(&p) {
            s.inside = Some(l);
            a.redraw("settings");
        }
    });
}
/// Only what a person put somewhere: nothing hidden, and not the folders right in the home folder
fn may_trash(p: &str, home: &str) -> bool {
    p.strip_prefix(home).and_then(|r| r.strip_prefix('/')).is_some_and(|r| r.contains('/') && !r.split('/').any(|n| n.starts_with('.') || n.is_empty()))
}
/// The first click asks, the second does it.
fn twice(a: &mut App, key: &str, f: impl FnOnce(&mut App)) {
    let s = &mut a.s.settings.data.storage;
    if s.ask == key {
        s.ask.clear();
        f(a);
    } else {
        s.ask = key.into();
    }
    a.redraw("settings");
}
fn clean(a: &mut App, l: Vec<Junk>, key: String) {
    a.s.settings.data.storage.busy = key;
    let free = || disks().iter().map(|d| d.free).sum::<u64>();
    a.bg(move || {
        let before = free();
        let failed: Vec<String> = l.iter().filter(|j| !j.clean()).map(Junk::name).collect();
        (free().saturating_sub(before), failed)
    }, |a, (n, failed)| {
        a.s.settings.data.storage.busy.clear();
        if failed.is_empty() { crate::osd::toast(a, "Cleaned", &format!("{} freed", size(n)), false) } else { crate::osd::toast(a, "Not everything could be removed", &failed.join(", "), true) }
        a.s.settings.data.storage.counted = None;
        load(a, true);
    });
}
pub fn load(a: &mut App, on: bool) {
    a.s.settings.data.storage.ask.clear();
    if !on {
        a.s.settings.data.storage.at = None;
        return;
    }
    look_for_junk(a);
    a.bg(disks, |a, l| {
        a.s.settings.data.storage.disks = l;
        a.redraw("settings");
    });
    if a.s.settings.data.storage.counted.is_none_or(|t| t.elapsed().as_secs() > 600) {
        count(a);
    }
}
fn size(n: u64) -> String {
    if n >= 1 << 30 { crate::stats::gb(n) } else { format!("{:.0} MB", n as f64 / 1048576.) }
}

/// What is in one folder
fn folder(p: &mut Page, at: String) {
    let home = crate::sys::home();
    let s = &p.a.s.settings.data.storage;
    let (inside, ask) = (s.inside.clone(), s.ask.clone());
    let short = |p: &str| p.strip_prefix(&home).map_or(p.to_string(), |s| format!("~{s}"));
    let all: u64 = inside.iter().flatten().map(|f| f.1).sum();
    p.group("");
    let up = Path::new(&at).parent().map(|d| d.to_string_lossy().into_owned()).filter(|d| at != home && d.len() > home.len());
    let here = at.clone();
    p.buttons(short(&at), vec![("‹ Back", false, Rc::new(move |a: &mut App, _| go(a, up.clone()))), ("Open", false, Rc::new(move |a: &mut App, _| a.niri_spawn(&["xdg-open", &here])))])
        .icon("folder_open").note(if inside.is_some() { size(all) } else { "Counting…".into() });
    let Some(l) = inside else { return };
    p.group("Largest first");
    if l.is_empty() {
        p.text("Nothing here", "");
    }
    for (path, n, dir) in l {
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        let mut b: Vec<(&str, bool, super::Do<()>)> = vec![];
        let (x, y) = (path.clone(), path.clone());
        if may_trash(&path, &home) {
            let sure = ask == path;
            b.push((if sure { "Really?" } else { "Move to Trash" }, sure, Rc::new(move |a, _| {
                let y = x.clone();
                twice(a, &x, move |a| {
                    let z = y.clone();
                    a.bg(move || output(&["gio", "trash", "--", &y]).1, move |a, ok| {
                        if !ok {
                            crate::osd::toast(a, "Could not move it to the Trash", &z, true);
                        }
                        let at = a.s.settings.data.storage.at.clone();
                        go(a, at);
                        look_for_junk(a);
                    });
                });
            })));
        }
        b.push(if dir { ("Look Inside", false, Rc::new(move |a, _| go(a, Some(y.clone())))) } else { ("Show", false, Rc::new(move |a, _| a.niri_spawn(&["xdg-open", Path::new(&y).parent().unwrap_or(Path::new("/")).to_str().unwrap_or("/")]))) });
        p.buttons(name, b).icon(if dir { "folder" } else { "description" }).note(format!("{}, {:.0}%", size(n), n as f64 * 100. / all.max(1) as f64));
    }
    p.foot("What goes to the Trash still takes room until you empty that. Hidden folders and those right in your home folder can't be moved from here.");
}
/// A bar with a colour for each part, and what they mean
fn parts(p: &mut Page, l: Vec<(String, u64)>) {
    const COLORS: [u32; 7] = [0xff5f6d, 0xff9f43, 0xffd166, 0x3ddc84, 0x32a5ff, 0xa78bfa, 0x8e8e93];
    p.custom("Parts", |_, _| 78., move |_, ui, b| {
        let all: u64 = l.iter().map(|x| x.1).sum();
        let bar = r(b.x + 14., b.y + 14., b.w - 28., 18.);
        ui.set_clip(Some((bar, 6.)));
        let mut x = bar.x;
        for (i, (_, n)) in l.iter().enumerate() {
            let w = bar.w * *n as f32 / all.max(1) as f32;
            ui.c.rect(r(x, bar.y, (w - 1.).max(0.), bar.h), 0., Col::hex(COLORS[i % 7]));
            x += w;
        }
        ui.set_clip(None);
        let (mut x, mut y) = (bar.x, bar.bottom() + 6.);
        for (i, (name, _)) in l.iter().enumerate() {
            let w = ui.width(name, font(11.5)) + 28.;
            if x + w > bar.right() {
                (x, y) = (bar.x, y + 17.);
            }
            ui.c.rect(r(x, y + 5., 8., 8.), 4., Col::hex(COLORS[i % 7]));
            let c = ui.th.dim();
            ui.text(r(x + 13., y, w, 18.), name, font(11.5).color(c), Al::Left);
            x += w;
        }
    });
}
pub fn page(p: &mut Page) {
    let s = &p.a.s.settings.data.storage;
    if let Some(at) = s.at.clone() {
        return folder(p, at);
    }
    let (junk, ask, busy) = (s.junk.clone(), s.ask.clone(), s.busy.clone());
    let (disks, folders, counting) = (s.disks.clone(), s.folders.clone(), s.counting);
    p.group("Disks");
    for d in disks {
        let label = match d.at.as_str() { "/" => "System".into(), "/boot" | "/efi" | "/boot/efi" => "Start-up".into(), p => p.rsplit('/').next().unwrap_or(p).to_string() };
        p.custom(&label.clone(), |_, _| 74., move |_, ui, b| {
            let th = ui.th;
            let all = d.used + d.free;
            let k = d.used as f32 / all.max(1) as f32;
            ui.glyph(r(b.x + 14., b.y + 12., 24., 24.), "hard_drive", 22., th.ink.a(0.8));
            ui.text(r(b.x + 50., b.y + 9., b.w * 0.5, 18.), &label, font(13.).semi(), Al::Left);
            ui.text(r(b.x + 50., b.y + 27., b.w * 0.5, 16.), &format!("{}  {}  {}", d.at, d.device.trim_start_matches("/dev/"), d.kind), font(11.5).color(th.dim()), Al::Left);
            ui.text(r(b.right() - 254., b.y + 9., 240., 18.), &format!("{} free", size(d.free)), font(13.), Al::Right);
            ui.text(r(b.right() - 254., b.y + 27., 240., 16.), &format!("{} of {} used", size(d.used), size(all)), font(11.5).color(th.dim()), Al::Right);
            ui.progress(r(b.x + 14., b.y + 54., b.w - 28., 8.), k, if k > 0.9 { th.red } else { th.primary });
            let at = d.at.clone();
            // The system's own folders are for looking only: `may_trash` knows no others.
            if ui.click(b, move |a| go(a, Some(if at == "/" { crate::sys::home() } else { at.clone() }))) {
                ui.c.rect(b, 8., th.ink.a(0.05));
            }
        });
    }
    p.foot("Click a disk or a folder to see what is in it.");
    if !junk.is_empty() {
        p.group("Clean up");
        let safe: Vec<Junk> = junk.iter().map(|j| j.0.clone()).filter(|j| *j != Junk::Trash).collect();
        let sum: u64 = junk.iter().filter(|j| j.0 != Junk::Trash).map(|j| j.1).sum();
        let mut one = |label: String, note: String, icon: &str, key: String, l: Vec<Junk>| {
            let (sure, now) = (ask == key, busy == key);
            p.buttons(label, vec![(if now { "Cleaning…" } else if sure { "Really Remove" } else { "Clean" }, sure, Rc::new(move |a: &mut App, _| {
                let (l, k) = (l.clone(), key.clone());
                twice(a, &key, move |a| clean(a, l, k));
            }))]).icon(icon).note(note).off(!busy.is_empty()).words("clean delete remove free space cache trash");
        };
        if safe.len() > 1 {
            one(format!("Everything but the Trash, {}", size(sum)), "What is listed below".into(), "auto_awesome", "all".into(), safe);
        }
        for (j, n) in junk {
            one(j.name(), format!("{}. {}", size(n), j.about()), if j == Junk::Trash { "delete" } else { "database" }, j.name(), vec![j.clone()]);
        }
    }
    let home = crate::sys::home();
    p.group("Home folder");
    let all = folders.first().map_or(0, |f| f.1);
    if all > 0 {
        p.text("All together", size(all)).icon("home");
        let mut l: Vec<(String, u64)> = folders.iter().skip(1).take(6).map(|f| (f.0.rsplit('/').next().unwrap_or("").to_string(), f.1)).collect();
        l.push(("Others".into(), all.saturating_sub(l.iter().map(|x| x.1).sum())));
        parts(p, l);
    }
    for (path, n) in folders.into_iter().skip(1).filter(|f| f.1 > 50 << 20).take(12) {
        let name = path.strip_prefix(&home).map_or(path.clone(), |s| format!("~{s}"));
        let about = match name.as_str() {
            "~/.cache" => "Copies apps can make again",
            "~/.local" => "Data of apps, and the trash",
            "~/.config" => "Settings of apps",
            "~/.var" => "Data of Flatpak apps",
            _ => "",
        };
        let part = format!("{:.0}%{}{about}", n as f64 * 100. / all as f64, if about.is_empty() { "" } else { ", " });
        p.link(name, &size(n), move |a| go(a, Some(path.clone()))).icon(if about.is_empty() { "folder" } else { "database" }).note(part);
    }
    p.button(if counting { "Counting…" } else { "Count again" }, "Refresh", count).off(counting);
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_may_go() {
        let ok = |p| super::may_trash(p, "/home/a");
        assert!(ok("/home/a/Videos/x.mkv") && !ok("/home/a/Videos") && !ok("/home/a/.ssh/id") && !ok("/home/a/Code/.git") && !ok("/home/ab/c/d") && !ok("/etc/a/b") && !ok("/home/a"));
        assert_eq!((super::freed("==> finished dry run: 3 candidates (disk space saved: 1.5 GiB)\n"), super::freed("==> no candidate packages found for pruning")), (3 << 29, 0));
        let d = std::env::temp_dir().join(format!("macshell-caches-{}", std::process::id()));
        std::fs::create_dir_all(d.join(".cache/app")).unwrap();
        std::fs::create_dir_all(d.join("Music")).unwrap();
        std::os::unix::fs::symlink(d.join("Music"), d.join(".cache/link")).unwrap();
        assert_eq!(super::caches(&d), [d.join(".cache/app")]);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn du() {
        assert_eq!(super::sizes("10\t/h/a b\n30\t/h\nx\n"), [("/h".to_string(), 30), ("/h/a b".to_string(), 10)]);
    }
}
