//! `macshell TARGET FN ARG...` over a socket
use crate::app::App;
use std::{io::{Read, Write}, os::unix::net::{UnixListener, UnixStream}, path::PathBuf, sync::mpsc, time::Duration};

fn path() -> PathBuf {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or("/tmp".into());
    // Two desktops of one user (a test inside the real one) don't mix up.
    format!("{dir}/macshell-{}.sock", std::env::var("WAYLAND_DISPLAY").unwrap_or("wayland-1".into()).replace('/', "_")).into()
}
pub fn start(a: &mut App) {
    let p = path();
    let _ = std::fs::remove_file(&p);
    let l = match UnixListener::bind(&p) {
        Ok(l) => l,
        Err(e) => return eprintln!("{}: {e}", p.display()),
    };
    let tx = a.tx.clone();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(1)));
            let mut t = String::new();
            if s.read_to_string(&mut t).is_err() {
                continue;
            }
            let (back, answer) = mpsc::channel();
            tx.send(move |a| {
                let args: Vec<&str> = t.split('\x1f').collect();
                let _ = back.send(dispatch(a, &args));
            });
            let r = answer.recv_timeout(Duration::from_secs(5)).unwrap_or(Err("no answer".into()));
            let _ = match r {
                Ok(t) => write!(s, "+{t}"),
                Err(e) => write!(s, "-{e}"),
            };
        }
    });
}
pub fn call(args: &[&str]) -> i32 {
    let go = || -> std::io::Result<String> {
        let mut s = UnixStream::connect(path())?;
        s.write_all(args.join("\x1f").as_bytes())?;
        s.shutdown(std::net::Shutdown::Write)?;
        let mut t = String::new();
        s.read_to_string(&mut t)?;
        Ok(t)
    };
    match go() {
        Ok(t) if t.starts_with('+') => {
            if t.len() > 1 {
                println!("{}", &t[1..]);
            }
            0
        }
        Ok(t) => {
            eprintln!("macshell: {}", t.trim_start_matches('-'));
            1
        }
        Err(e) => {
            eprintln!("macshell is not running: {e}");
            1
        }
    }
}

/// None: this part has no such function
pub type Answer = Option<String>;
pub fn dispatch(a: &mut App, args: &[&str]) -> Result<String, String> {
    let rest = &args[1..];
    let r = match args[0] {
        "spotlight" => crate::spotlight::ipc(a, rest),
        "controlCenter" => crate::control::ipc(a, rest),
        "keyboard" => crate::keys::ipc(a, rest),
        "logoMenu" => crate::dialogs::ipc(a, rest),
        "start" if rest == ["toggle"] => {
            crate::start::toggle(a, "");
            Some(String::new())
        }
        "dock" => crate::dock::ipc(a, rest),
        "desktop" => crate::desktop::ipc(a, rest),
        "notifications" => crate::center::ipc(a, rest),
        "touchpad" => crate::osd::ipc(a, rest),
        "apps" | "night" | "awake" | "look" => crate::sys::ipc(a, args),
        "settings" => crate::settings::ipc(a, rest),
        "lock" => crate::lock::ipc(a, rest),
        "audio" => crate::audio::ipc(a, rest),
        "media" => crate::media::ipc(a, rest),
        "brightness" => crate::bright::ipc(a, rest),
        "screenshot" => crate::shot::ipc(a, rest),
        "switcher" => crate::switcher::ipc(a, rest),
        "display" => crate::display::ipc(a, rest),
        "ai" => crate::ai::ipc(a, rest),
        "notes" => crate::notes::ipc(a, rest),
        "scratchpad" => crate::scratch::ipc(a, rest),
        "windowRule" | "workspace" => crate::winrules::ipc(a, args),
        _ => None,
    };
    r.ok_or_else(|| format!("no such command: {}", args.join(" ")))
}
/// Same as running "macshell TARGET FN ..." in a terminal, from inside
pub fn shell(a: &mut App, args: &[&str]) {
    if let Err(e) = dispatch(a, args) {
        eprintln!("{e}");
    }
}
