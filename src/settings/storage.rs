//! Storage: how full the disks are, and which folders in the home folder take the most
use super::Page;
use crate::{app::{App, output}, gfx::*};
use std::time::Instant;

#[derive(Default)]
pub struct State {
    disks: Vec<Disk>,
    /// Path and bytes, largest first; the home folder itself comes first
    folders: Vec<(String, u64)>,
    counting: bool,
    counted: Option<Instant>,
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
pub fn load(a: &mut App, on: bool) {
    if !on {
        return;
    }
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

pub fn page(p: &mut Page) {
    let s = &p.a.s.settings.data.storage;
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
        });
    }
    let home = crate::sys::home();
    p.group("Home folder");
    let all = folders.first().map_or(0, |f| f.1);
    if all > 0 {
        p.text("All together", size(all)).icon("home");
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
        p.link(name, &size(n), move |a| a.niri_spawn(&["xdg-open", &path])).icon(if about.is_empty() { "folder" } else { "database" }).note(part);
    }
    p.button(if counting { "Counting…" } else { "Count again" }, "Refresh", count).off(counting);
    p.foot("Click a folder to open it. Nothing is deleted from here.");
}

#[cfg(test)]
mod tests {
    #[test]
    fn du() {
        assert_eq!(super::sizes("10\t/h/a b\n30\t/h\nx\n"), [("/h".to_string(), 30), ("/h/a b".to_string(), 10)]);
    }
}
