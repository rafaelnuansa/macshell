//! Session actions and small tools: sleep, restart, night shift, keep awake, colours
use crate::{app::{App, output, run}, ipc::Answer};
use serde_json::json;

#[derive(Default)]
pub struct State {
    pub awake: bool,
    pub night: Option<std::process::Child>,
}
pub fn start(a: &mut App) {
    if a.store.bool("display", "nightShift", false) {
        set_night(a, true);
    }
}
pub fn home() -> String {
    std::env::var("HOME").unwrap_or("/".into())
}
pub fn open_path(a: &mut App, path: &str) {
    a.niri_spawn(&["xdg-open", path]);
}
/// "suspend" locks first. Asking is up to the caller.
pub fn power(a: &mut App, what: &str) {
    match what {
        "logout" => a.niri("Quit", json!({ "skip_confirmation": true })),
        "suspend" => {
            crate::ipc::shell(a, &["lock", "lock"]);
            // The lock screen must be up before the screen goes dark.
            a.after(700, |_| run(&["systemctl", "suspend"]));
        }
        "restart" => run(&["systemctl", "reboot"]),
        "shutdown" => run(&["systemctl", "poweroff"]),
        _ => {}
    }
}
pub fn set_awake(a: &mut App, on: bool) {
    a.s.sys.awake = on;
    a.inhibit_idle(on);
    crate::osd::switch(a, "Keep Awake", on, "coffee", "coffee");
    a.redraw_all();
}
/// Warmer colours, by wlsunset; `display.nightTemperature` in the settings
pub fn set_night(a: &mut App, on: bool) {
    if let Some(mut c) = a.s.sys.night.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
    if on {
        let k = a.store.num("display", "nightTemperature", 4000.) as i64;
        // Sunrise and sunset a minute apart: always at the low temperature
        a.s.sys.night = std::process::Command::new("wlsunset").args(["-T", &(k + 1).to_string(), "-t", &k.to_string(), "-S", "00:00", "-s", "00:01"]).spawn().ok();
    }
    if a.store.bool("display", "nightShift", false) != on {
        a.set("display", "nightShift", on.into());
    }
}
pub fn set_light(a: &mut App, light: bool) {
    a.set("look", "light", light.into());
    let icons = a.store.str("look", "icons", if light { crate::icons::LIGHT } else { crate::icons::DARK }).to_string();
    // GTK, Electron and browsers follow these through the settings portal.
    run(&["gsettings", "set", "org.gnome.desktop.interface", "color-scheme", if light { "prefer-light" } else { "prefer-dark" }]);
    run(&["gsettings", "set", "org.gnome.desktop.interface", "icon-theme", &icons]);
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["awake", "toggle"] => {
            let on = !a.s.sys.awake;
            set_awake(a, on);
        }
        ["night", "toggle"] => {
            let on = a.s.sys.night.is_none();
            set_night(a, on);
        }
        ["look", "toggle"] => {
            let l = !a.theme.light;
            set_light(a, l);
        }
        ["apps", "monitor"] => {
            let best = ["missioncenter", "resources", "gnome-system-monitor", "plasma-systemmonitor"].into_iter().find(|c| crate::apps::on_path(c));
            match best {
                Some(c) => a.niri_spawn(&[c]),
                None => a.niri_spawn(&["alacritty", "-e", "btop"]),
            }
        }
        ["apps", "update"] => a.niri_spawn(&["alacritty", "-e", "arch-update"]),
        ["apps", "shortcuts"] => a.niri("ShowHotkeyOverlay", json!(null)),
        // Click anywhere to copy that colour.
        ["apps", "color"] => a.bg(|| output(&["niri", "msg", "-j", "pick-color"]).0, |a, t| {
            let v: serde_json::Value = serde_json::from_str(&t).unwrap_or_default();
            if let Some(c) = v["rgb"].as_array() {
                let n = |i: usize| (c[i].as_f64().unwrap_or(0.) * 255.).round() as u8;
                let hex = format!("#{:02x}{:02x}{:02x}", n(0), n(1), n(2));
                run(&["wl-copy", &hex]);
                crate::osd::toast(a, "Color copied", &hex, false);
            }
        }),
        _ => return None,
    }
    Some(String::new())
}

/// Which shell runs the desktop, now and at login
pub fn switch_desktop(which: &str) -> i32 {
    let sh = |s: &str| std::process::Command::new("sh").args(["-c", s]).status().is_ok_and(|s| s.success());
    let r = match which {
        "mac" => {
            if !sh("ln -sf \"$HOME/.config/macshell/niri.kdl\" \"$HOME/.config/niri/macshell.kdl\"; niri validate >/dev/null 2>&1") {
                sh("rm -f \"$HOME/.config/niri/macshell.kdl\"");
                eprintln!("niri does not accept niri.kdl; nothing changed");
                return 1;
            }
            sh("systemctl --user disable --now dms.service; systemctl --user enable --now macshell.service; sleep 4");
            if !sh("systemctl --user is-active -q macshell.service") {
                eprintln!("macshell did not start; going back to DMS");
                switch_desktop("dms");
                return 1;
            }
            true
        }
        "dms" => sh("rm -f \"$HOME/.config/niri/macshell.kdl\"; systemctl --user disable --now macshell.service; systemctl --user enable --now dms.service"),
        _ => {
            eprintln!("usage: macshell use mac|dms");
            return 2;
        }
    };
    // niri watches its files, but not always a link that just appeared.
    sh("niri msg action load-config-file");
    !r as i32
}
