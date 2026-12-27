//! macshell: a light macOS-like shell for niri.
#![recursion_limit = "256"]
mod app;
mod apps;
mod apptheme;
mod bar;
mod desktop;
mod dock;
mod doll;
mod gfx;
mod icons;
mod ipc;
mod menu;
mod menus;
mod monitor;
mod niri;
mod spaces;
mod store;
mod sys;
mod ui;
mod wallpaper;
// Parts
mod ai;
mod audio;
mod battery;
mod brain;
mod bright;
mod center;
mod chibi;
mod clip;
mod control;
mod dbus;
mod dialogs;
mod display;
mod greeter;
mod kdl;
mod keys;
mod lock;
mod login;
mod media;
mod memory;
mod playbar;
mod playing;
mod net;
mod nerd;
mod cat;
mod notes;
mod notify;
mod osd;
mod plugins;
mod polkit;
mod panel;
mod wave;
mod scratch;
mod settings;
mod shot;
mod spotlight;
mod skins;
mod extras;
mod start;
mod stats;
mod styles;
mod switcher;
mod terminals;
mod titles;
mod tray;
mod weather;
mod winrules;

use app::App;

/// Everything the parts remember
#[derive(Default)]
pub struct State {
    pub niri: niri::State,
    pub apps: apps::Apps,
    pub bar: bar::State,
    pub menu: menu::State,
    pub monitor: monitor::State,
    pub dock: dock::State,
    pub spaces: spaces::State,
    pub sys: sys::State,
    pub ai: ai::State,
    pub audio: audio::State,
    pub battery: battery::State,
    pub bright: bright::State,
    pub center: center::State,
    pub chibi: chibi::State,
    pub memory: memory::State,
    pub desktop: desktop::State,
    pub clip: clip::State,
    pub control: control::State,
    pub dbus: dbus::State,
    pub dialogs: dialogs::State,
    pub display: display::State,
    pub greeter: greeter::State,
    pub keys: keys::State,
    pub lock: lock::State,
    pub login: login::State,
    pub media: media::State,
    pub playbar: playbar::State,
    pub playing: playing::State,
    pub wave: wave::State,
    pub net: net::State,
    pub notes: notes::State,
    pub notify: notify::State,
    pub osd: osd::State,
    pub plugins: plugins::State,
    pub polkit: polkit::State,
    pub scratch: scratch::State,
    pub settings: settings::State,
    pub shot: shot::State,
    pub spotlight: spotlight::State,
    pub start: start::State,
    pub stats: stats::State,
    pub extras: extras::State,
    pub cat: cat::State,
    pub switcher: switcher::State,
    pub terminals: terminals::State,
    pub tray: tray::State,
    pub wallpaper: wallpaper::State,
    pub weather: weather::State,
    pub winrules: winrules::State,
}

fn start(a: &mut App) {
    skins::apply_font(a);
    if a.greeter {
        return greeter::start(a);
    }
    a.s.apps.refresh();
    niri::start(a);
    ipc::start(a);
    dbus::start(a);
    wallpaper::start(a);
    bar::start(a);
    sys::start(a);
    audio::start(a);
    bright::start(a);
    battery::start(a);
    net::start(a);
    media::start(a);
    control::start(a);
    osd::start(a);
    notify::start(a);
    tray::start(a);
    plugins::start(a);
    stats::start(a);
    clip::start(a);
    weather::start(a);
    ai::start(a);
    extras::update(a);
    lock::start(a);
    polkit::start(a);
    greeter::publish(a);
    shot::start(a);
    desktop::start(a);
    settings::start(a);
}

/// Something in this section of the settings changed.
pub fn setting_changed(a: &mut App, section: &str) {
    match section {
        "look" => {
            wallpaper::changed(a);
            apptheme::sync(a);
            greeter::publish(a);
        }
        "bar" | "clock" => {
            bar::changed(a);
            stats::update(a);
            extras::update(a);
            greeter::publish(a);
            desktop::update(a);
        }
        "battery" | "login" => greeter::publish(a),
        "stats" => stats::update(a),
        "ai" => ai::changed(a),
        "media" => playing::changed(a),
        "term" => terminals::sync(a),
        "clipboard" => clip::changed(a),
        "lock" => {
            lock::settings_changed(a);
            greeter::publish(a);
        }
        "notifications" => notify::settings_changed(a),
        "dock" => {
            dock::update(a);
            desktop::update(a);
        }
        "osd" => osd::sample(a),
        "desktop" => desktop::update(a),
        "anime" => chibi::update(a),
        _ => {}
    }
}

/// Screens came or went; also runs once at the start.
pub fn outputs_changed(a: &mut App) {
    if a.greeter {
        return greeter::outputs_changed(a);
    }
    display::sync(a);
    wallpaper::outputs_changed(a);
    bar::outputs_changed(a);
    dock::update(a);
    desktop::update(a);
    desktop::files(a);
    lock::outputs_changed(a);
    a.redraw_all();
}

/// Windows, workspaces or the overview changed. `before`: the windows until now
pub fn niri_changed(a: &mut App, before: &[niri::Window]) {
    a.redraw("bar");
    a.redraw("spaces");
    a.redraw("LogoDialog");
    dock::niri_changed(a, before);
    desktop::wake(a);
    switcher::niri_changed(a);
    scratch::niri_changed(a);
}

/// The compositor closed one of our normal windows.
pub fn window_closing(a: &mut App, name: &str) {
    match name {
        "monitor" => monitor::closing(a),
        "notes" => notes::closing(a),
        "settings" => settings::closing(a),
        _ => {}
    }
}

fn main() {
    // Hands big buffers (pictures) back when freed; glibc would come to keep some per thread.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 << 10);
        // Every short-lived thread would leave a heap of its own behind.
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    match a.as_slice() {
        ["run"] => app::main_loop(false, start),
        ["greeter"] => app::main_loop(true, start),
        [] | ["help"] => {
            println!("macshell run               starts the shell here\nmacshell greeter           the login screen, for greetd\nmacshell TARGET FN ...     talks to the running one, e.g. macshell spotlight toggle");
        }
        cmd => std::process::exit(ipc::call(cmd)),
    }
}
