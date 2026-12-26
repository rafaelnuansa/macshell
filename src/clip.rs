//! Clipboard history. cliphist keeps it on disk; it is read when Spotlight asks for it.
use crate::{app::{App, output, run}, gfx::{Img, decode}};
use std::{collections::HashMap, io::Write, os::unix::process::CommandExt, process::{Child, Command, Stdio}, rc::Rc, time::{Duration, Instant}};

#[derive(Default)]
pub struct State {
    watcher: Option<Child>,
    /// None until it was read once
    pub entries: Option<Vec<Entry>>,
    pub thumbs: HashMap<String, Img>,
    read: Option<Instant>,
}
#[derive(Clone)]
pub struct Entry {
    pub id: String,
    pub text: String,
    pub image: bool,
}
/// How many entries are shown at once
pub const SHOWN: usize = 30;

/// The program that listens has its limit from the start, so it starts again.
pub fn changed(a: &mut App) {
    if let Some(mut c) = a.s.clip.watcher.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    start(a);
}
/// Forgets everything that was copied
pub fn wipe(a: &mut App) {
    a.bg(|| output(&["cliphist", "wipe"]).1, |a, ok| {
        (a.s.clip.entries, a.s.clip.read) = (None, None);
        a.s.clip.thumbs.clear();
        crate::osd::toast(a, if ok { "Clipboard history cleared" } else { "Could not clear it" }, "", !ok);
    });
}
/// Follows the setting clipboard.history.
pub fn start(a: &mut App) {
    let on = a.store.bool("clipboard", "history", true);
    let most = a.store.num("clipboard", "max", 200.).to_string();
    let s = &mut a.s.clip;
    if !on {
        if let Some(mut c) = s.watcher.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    if on && s.watcher.is_none() {
        let mut c = Command::new("wl-paste");
        c.args(["--watch", "cliphist", "-max-items", &most, "store"]).stdin(Stdio::null()).stdout(Stdio::null());
        // Ends together with the shell, however that ends
        unsafe {
            c.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        s.watcher = c.spawn().map_err(|e| eprintln!("wl-paste: {e}")).ok();
    }
}

/// Reads the history again, unless that just happened. Spotlight is told when it is there.
pub fn refresh(a: &mut App) {
    if a.s.clip.read.is_some_and(|t| t.elapsed() < Duration::from_millis(1500)) {
        return;
    }
    a.s.clip.read = Some(Instant::now());
    a.bg(|| output(&["cliphist", "list"]).0, |a, t| {
        let l: Vec<Entry> = t.lines().filter_map(|l| l.split_once('\t')).map(|(id, p)| {
            let image = p.starts_with("[[ binary data");
            let size = || p.split(' ').find(|w| w.split_once('x').is_some_and(|(w, h)| w.parse::<u32>().is_ok() && h.parse::<u32>().is_ok()));
            Entry { id: id.into(), text: if image { format!("Image, {}", size().unwrap_or("")) } else { p.split_whitespace().collect::<Vec<_>>().join(" ") }, image }
        }).collect();
        let s = &mut a.s.clip;
        s.thumbs.retain(|k, _| l.iter().any(|e| e.id == *k));
        let todo: Vec<String> = l.iter().take(SHOWN).filter(|e| e.image && !s.thumbs.contains_key(&e.id)).map(|e| e.id.clone()).collect();
        s.entries = Some(l);
        crate::spotlight::clip_ready(a);
        if !todo.is_empty() {
            thumbs(a, todo);
        }
    });
}
fn thumbs(a: &mut App, ids: Vec<String>) {
    let tx = a.tx.clone();
    std::thread::spawn(move || {
        for id in ids {
            let Ok(o) = Command::new("cliphist").args(["decode", &id]).stdin(Stdio::null()).output() else { return };
            if let Some(p) = decode(&o.stdout, 108, 108, true) {
                tx.send(move |a| {
                    a.s.clip.thumbs.insert(id, Rc::new(p));
                    a.redraw("Spotlight");
                });
            }
        }
    });
}
/// Puts an entry of the history back on the clipboard
pub fn restore(a: &mut App, id: &str) {
    run(&["sh", "-c", "cliphist decode \"$1\" | wl-copy", "sh", id]);
    toast(a, "Copied to clipboard", "");
}
pub fn copy(text: String) {
    std::thread::spawn(move || {
        // Not as an argument: those are limited to 128 kB
        if let Ok(mut c) = Command::new("wl-copy").stdin(Stdio::piped()).stdout(Stdio::null()).spawn() {
            let _ = c.stdin.take().unwrap().write_all(text.as_bytes());
            let _ = c.wait();
        }
    });
}
/// A short message that doesn't stay in the notification center
pub fn toast(a: &mut App, title: &str, details: &str) {
    crate::osd::toast(a, title, details, false);
}
