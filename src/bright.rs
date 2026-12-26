//! The built-in screen. logind does the writing, so no extra rights are needed.
use crate::{app::App, audio::{Latest, write}, dbus, ipc::Answer, osd};
use std::{fs, os::{fd::AsRawFd, unix::fs::FileExt}, path::PathBuf};

#[derive(Default)]
pub struct State {
    pub present: bool,
    pub level: f32, // 0..1
    device: String,
    max: f32,
    out: Latest,
}
fn read(dir: &PathBuf, f: &str) -> Option<f32> {
    fs::read_to_string(dir.join(f)).ok()?.trim().parse().ok()
}
pub fn start(a: &mut App) {
    let Some(dir) = fs::read_dir("/sys/class/backlight").ok().and_then(|mut d| d.next()?.ok()) else { return };
    let (path, device) = (dir.path(), dir.file_name().to_string_lossy().to_string());
    let (Some(max), Some(now)) = (read(&path, "max_brightness"), read(&path, "brightness")) else { return };
    a.s.bright = State { present: max > 0., level: now / max, device, max, out: Latest::default() };
    // The kernel wakes readers of this file on every change, whoever made it.
    let Ok(f) = fs::File::open(path.join("actual_brightness")) else { return };
    let tx = a.tx.clone();
    std::thread::spawn(move || loop {
        let _ = f.read_at(&mut [0; 16], 0);
        let mut p = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLPRI | libc::POLLERR, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, -1) } < 1 {
            continue;
        }
        let Some(now) = read(&path, "brightness") else { return };
        let sent = tx.send(move |a| {
            let s = &mut a.s.bright;
            if !s.out.settling() && s.level != now / s.max {
                s.level = now / s.max;
                redraw(a);
            }
        });
        if !sent {
            return;
        }
    });
}
fn redraw(a: &mut App) {
    a.redraw("bar");
    a.redraw("controlCenter");
    a.redraw("settings");
}
pub fn set(a: &mut App, v: f32, osd: bool) {
    let (Some(c), true) = (a.s.dbus.system.clone(), a.s.bright.present) else { return };
    let s = &mut a.s.bright;
    s.level = v.clamp(0.01, 1.);
    let (n, dev) = ((s.level * s.max).round().max(1.) as u32, s.device.clone());
    write(a, |a| &mut a.s.bright.out, move || {
        if let Err(e) = dbus::call(&c, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session", "SetBrightness", &("backlight", dev, n)) {
            eprintln!("brightness: {e}");
        }
    });
    if osd {
        osd::brightness(a);
    }
    redraw(a);
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    let (by, n) = match args {
        ["up", n] => (1., n),
        ["down", n] => (-1., n),
        _ => return None,
    };
    let v = (a.s.bright.level * 100.).round() + by * a.store.get("display", "step").as_f64().filter(|n| *n > 0.).map_or(n.parse::<f32>().ok()?, |n| n as f32);
    set(a, v / 100., true);
    Some(String::new())
}
