//! Menus per kind of app. Apps on niri don't publish their real menus, so entries press the
//! app's own shortcut.
use crate::{app::{App, run}, ipc::shell, menu::{self, At, Item, item, line}, niri, sys};
use serde_json::json;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Firefox,
    Chromium,
    Alacritty,
    Kitty,
    Files,
    Editor,
    Other,
    Desktop,
}
fn kind(id: &str) -> Kind {
    let i = id.to_lowercase();
    let starts = |l: &[&str]| l.iter().any(|s| i.starts_with(s));
    let has = |l: &[&str]| l.iter().any(|s| i.contains(s));
    match i.as_str() {
        "" => Kind::Desktop,
        "alacritty" => Kind::Alacritty,
        "kitty" => Kind::Kitty,
        "org.gnome.nautilus" | "nautilus" => Kind::Files,
        _ if starts(&["firefox", "org.mozilla.", "zen", "librewolf", "waterfox"]) => Kind::Firefox,
        _ if has(&["brave", "chromium", "google-chrome", "vivaldi", "microsoft-edge", "helium"]) => Kind::Chromium,
        _ if starts(&["code"]) || has(&["vscod", "cursor", "dev.zed", "cosmicedit", "gnome.texteditor", "gedit", "sublime", "kate", "jetbrains"]) => Kind::Editor,
        _ => Kind::Other,
    }
}

/// The active window of this output's visible workspace. Unlike the keyboard focus it stays
/// put while a menu has the keyboard.
pub fn target(a: &App, out: &str) -> Option<niri::Window> {
    let id = a.s.niri.spaces.iter().find(|w| w.output == out && w.active)?.window?;
    a.s.niri.windows.iter().find(|w| w.id == id).cloned()
}
pub fn app_name(a: &mut App, w: &niri::Window) -> String {
    match w.app_id.as_str() {
        "macshell" => w.title.clone(),
        id => a.s.apps.lookup(id).map_or(id.to_string(), |e| e.name.clone()),
    }
}
pub fn titles(a: &mut App, out: &str) -> Vec<String> {
    let t = target(a, out);
    let first = t.as_ref().map_or("Desktop".into(), |w| app_name(a, w));
    let own: &[&str] = match kind(t.as_ref().map_or("", |w| &w.app_id)) {
        Kind::Firefox | Kind::Chromium => &["File", "Edit", "View", "History", "Bookmarks"],
        Kind::Files => &["File", "Edit", "View", "Go"],
        Kind::Desktop => &["File", "Go"],
        _ => &["File", "Edit", "View"],
    };
    let mut v = vec![first];
    v.extend(own.iter().chain(&["Window", "Help"]).map(|s| s.to_string()));
    v
}
pub fn open_app(a: &mut App, out: &str, i: usize) {
    let names = titles(a, out);
    let (Some(title), Some(x)) = (names.get(i), a.s.bar.titles.get(out).and_then(|t| t.get(i)).copied()) else { return };
    let items = build(a, out, if i == 0 { "" } else { title });
    menu::open(a, &format!("app:{i}:{out}"), out, At::Below(x), items);
    a.s.menu.step = Some(|a, d| {
        let o = a.s.menu.owner.clone();
        let mut p = o.splitn(3, ':').skip(1);
        if let (Some(i), Some(out)) = (p.next().and_then(|i| i.parse::<i32>().ok()), p.next()) {
            let n = titles(a, out).len() as i32;
            open_app(a, out, ((i + d + n) % n) as usize);
        }
    });
}

/// Presses a shortcut in the window the menu belongs to, e.g. "ctrl+shift+t"
fn key(label: &str, k: &'static str, win: u64) -> Item {
    let mut it = item(label, move |a| to_window(a, win, 4, move |_| press(k)));
    it.hint = k.split('+').map(|p| match p {
        "equal" => "+".into(),
        "minus" => "−".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "delete" => "Del".into(),
        "return" => "Enter".into(),
        p => p[..1].to_uppercase() + &p[1..],
    }).collect::<Vec<String>>().join("+");
    it
}
fn press(k: &str) {
    let mut p: Vec<&str> = k.split('+').collect();
    let name = p.pop().unwrap();
    let sym = match name {
        "left" => "Left".into(),
        "right" => "Right".into(),
        "up" => "Up".into(),
        "home" => "Home".into(),
        "delete" => "Delete".into(),
        "return" => "Return".into(),
        "backspace" => "BackSpace".into(),
        n if n.len() > 1 && n.starts_with('f') => n.to_uppercase(),
        n => n.to_string(),
    };
    let mut c = vec!["wtype"];
    p.iter().for_each(|m| c.extend(["-M", m]));
    c.extend(["-k", &sym]);
    p.iter().rev().for_each(|m| c.extend(["-m", m]));
    run(&c);
}
/// Acts once the window really has the keyboard again; gives up otherwise.
fn to_window(a: &mut App, win: u64, tries: u32, f: impl Fn(&mut App) + 'static) {
    if tries == 4 {
        a.focus_window(win);
    }
    a.after(130, move |a| {
        if a.s.niri.windows.iter().any(|w| w.id == win && w.focused) {
            f(a);
        } else if tries > 0 {
            to_window(a, win, tries - 1, f);
        }
    });
}
fn act(label: &str, action: &'static str, hint: &str, win: u64) -> Item {
    item(label, move |a| to_window(a, win, 4, move |a| a.niri(action, json!(null)))).hint(hint)
}
fn cmd(label: &str, args: &'static [&'static str], hint: &str) -> Item {
    item(label, move |a| shell(a, args)).hint(hint)
}

fn build(a: &mut App, out: &str, title: &str) -> Vec<Item> {
    let t = target(a, out);
    let win = t.as_ref().map_or(0, |w| w.id);
    let id = t.as_ref().map_or(String::new(), |w| w.app_id.clone());
    let kd = kind(&id);
    let k = |l: &str, s: &'static str| key(l, s, win);
    let close = || item("Close Window", move |a| a.close_window(win)).hint("Mod+Q");
    let edit = || vec![k("Undo", "ctrl+z"), k("Redo", "ctrl+shift+z"), line(), k("Cut", "ctrl+x"), k("Copy", "ctrl+c"), k("Paste", "ctrl+v"), k("Select All", "ctrl+a")];
    let zoom = || vec![k("Zoom In", "ctrl+equal"), k("Zoom Out", "ctrl+minus"), k("Actual Size", "ctrl+0")];
    let full = || vec![line(), act("Toggle Full Screen", "FullscreenWindow", "Mod+Shift+F", win)];
    let overview = || item("Show All Windows", |a| a.niri("ToggleOverview", json!(null))).hint("Mod+Tab");
    let join = |parts: Vec<Vec<Item>>| parts.concat();
    let ff = kd == Kind::Firefox;
    match (title, kd) {
        ("", Kind::Desktop) => vec![cmd("Settings…", &["settings", "toggle"], ""), cmd("Change Wallpaper…", &["settings", "open", "wallpaper"], ""), line(), overview()],
        ("", _) => {
            let mut v = vec![];
            if let Some(e) = a.s.apps.lookup(&id) {
                for (i, x) in e.actions.iter().enumerate() {
                    let e = e.clone();
                    v.push(item(&x.name, move |a| a.launch(&e, Some(i))));
                }
                if !v.is_empty() {
                    v.push(line());
                }
            }
            let name = app_name(a, t.as_ref().unwrap());
            let all: Vec<u64> = a.s.niri.windows.iter().filter(|w| w.app_id == id).map(|w| w.id).collect();
            let hint = if all.len() > 1 { format!("{} windows", all.len()) } else { String::new() };
            v.push(item(format!("Quit {name}"), move |a| all.iter().for_each(|w| a.close_window(*w))).hint(hint));
            v
        }
        ("Window", _) => {
            let mut v = vec![];
            if kd != Kind::Desktop {
                v = vec![
                    item("Minimize", move |a| crate::scratch::minimize(a, win)), act("Maximize", "MaximizeColumn", "Mod+F", win), act("Center", "CenterColumn", "Mod+C", win), act("Toggle Floating", "ToggleWindowFloating", "Mod+Shift+T", win), line(),
                    act("Move to Workspace Above", "MoveColumnToWorkspaceUp", "", win), act("Move to Workspace Below", "MoveColumnToWorkspaceDown", "", win), line(),
                ];
            }
            v.push(overview());
            if !a.s.niri.windows.is_empty() {
                v.push(line());
            }
            for w in a.s.niri.windows.iter().take(12) {
                let n = w.id;
                v.push(item([&w.title, &w.app_id, "Window"].into_iter().find(|s| !s.is_empty()).unwrap(), move |a| a.focus_window(n)).check(n == win));
            }
            v
        }
        ("Help", _) => vec![cmd("Search…", &["spotlight", "toggle"], "Mod+Space"), cmd("Keyboard Shortcuts", &["apps", "shortcuts"], "Mod+Shift+/")],
        ("File", Kind::Firefox | Kind::Chromium) => vec![
            k("New Tab", "ctrl+t"), k("New Window", "ctrl+n"),
            if ff { k("New Private Window", "ctrl+shift+p") } else { k("New Incognito Window", "ctrl+shift+n") },
            k("Reopen Closed Tab", "ctrl+shift+t"), line(), k("Open File…", "ctrl+o"), k("Save Page As…", "ctrl+s"), k("Print…", "ctrl+p"), line(), k("Close Tab", "ctrl+w"), close(),
        ],
        ("Edit", Kind::Firefox | Kind::Chromium) => join(vec![edit(), vec![line(), k("Find…", "ctrl+f")]]),
        ("View", Kind::Firefox | Kind::Chromium) => join(vec![vec![k("Reload Page", "ctrl+r"), k("Reload Without Cache", "ctrl+shift+r"), line()], zoom(), vec![line(), k("Developer Tools", "f12")], full()]),
        ("History", _) => vec![k("Back", "alt+left"), k("Forward", "alt+right"), line(), k("Show History", "ctrl+h"), k("Show Downloads", if ff { "ctrl+shift+y" } else { "ctrl+j" })],
        ("Bookmarks", _) => vec![k("Bookmark This Page…", "ctrl+d"), k("Bookmarks Bar", "ctrl+shift+b"), k("Manage Bookmarks", "ctrl+shift+o")],
        ("File", Kind::Alacritty) => vec![k("New Window", "ctrl+shift+n"), line(), close()],
        ("File", Kind::Kitty) => vec![k("New Window", "ctrl+shift+n"), k("New Tab", "ctrl+shift+t"), line(), close()],
        ("Edit", Kind::Alacritty) => vec![k("Copy", "ctrl+shift+c"), k("Paste", "ctrl+shift+v"), line(), k("Find…", "ctrl+shift+f")],
        ("Edit", Kind::Kitty) => vec![k("Copy", "ctrl+shift+c"), k("Paste", "ctrl+shift+v")],
        ("View", Kind::Alacritty) => join(vec![vec![k("Bigger Text", "ctrl+shift+equal"), k("Smaller Text", "ctrl+minus"), k("Default Text Size", "ctrl+0"), line(), k("Clear Screen", "ctrl+l")], full()]),
        ("View", Kind::Kitty) => join(vec![vec![k("Bigger Text", "ctrl+shift+equal"), k("Smaller Text", "ctrl+shift+minus"), k("Default Text Size", "ctrl+shift+backspace"), line(), k("Clear Screen", "ctrl+l")], full()]),
        ("File", Kind::Files) => vec![k("New Window", "ctrl+n"), k("New Tab", "ctrl+t"), k("New Folder…", "ctrl+shift+n"), line(), k("Properties", "alt+return"), k("Rename…", "f2"), k("Move to Trash", "delete"), line(), k("Close Tab", "ctrl+w"), close()],
        ("Edit", Kind::Files) => join(vec![edit(), vec![line(), k("Search…", "ctrl+f")]]),
        ("View", Kind::Files) => join(vec![vec![k("as List", "ctrl+1"), k("as Icons", "ctrl+2"), line(), k("Show Hidden Files", "ctrl+h"), k("Show Sidebar", "f9"), k("Reload", "f5"), line()], zoom(), full()]),
        ("Go", Kind::Files) => vec![k("Back", "alt+left"), k("Forward", "alt+right"), k("Enclosing Folder", "alt+up"), k("Home", "alt+home"), line(), k("Go to Folder…", "ctrl+l")],
        ("File", Kind::Editor) => vec![k("New", "ctrl+n"), k("Open…", "ctrl+o"), line(), k("Save", "ctrl+s"), k("Save As…", "ctrl+shift+s"), line(), k("Close Tab", "ctrl+w"), close()],
        ("Edit", Kind::Editor) => join(vec![edit(), vec![line(), k("Find…", "ctrl+f"), k("Replace…", "ctrl+h")]]),
        ("File", Kind::Desktop) => vec![item("New Files Window", |a| a.niri_spawn(&["nautilus", "--new-window"])), item("New Terminal", |a| a.niri_spawn(&["alacritty"])).hint("Mod+T")],
        ("Go", _) => {
            let mut v: Vec<Item> = ["Home", "Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"].into_iter().map(|n| item(n, move |a| sys::open_path(a, &if n == "Home" { sys::home() } else { format!("{}/{n}", sys::home()) }))).collect();
            v.extend([line(), item("Trash", |a| a.niri_spawn(&["nautilus", "trash:///"]))]);
            v
        }
        // Unknown app: only what nearly every toolkit agrees on
        ("File", _) => vec![close()],
        ("Edit", _) => edit(),
        _ => join(vec![zoom(), full()]),
    }
}

/// The menu of Omarchy: pages of large rows in the middle of the screen
fn omarchy(a: &mut App, page: &str) -> Vec<Item> {
    let go = |l: &str, icon, to: &'static str| Item { stay: true, ..item(l, move |a| {
        let items = omarchy(a, to);
        menu::replace(a, items);
        a.s.menu.back = Some(std::rc::Rc::new(|a| {
            let items = omarchy(a, "");
            menu::replace(a, items);
        }));
    }) }.icon(icon);
    let run = |l: &str, icon, args: &'static [&'static str]| cmd(l, args, "").icon(icon);
    match page {
        "learn" => vec![
            run("Keybindings", "keyboard", &["apps", "shortcuts"]),
            item("niri", |a| sys::open_path(a, "https://niri-wm.github.io/niri/")).icon("web_asset"),
            item("Arch Wiki", |a| sys::open_path(a, "https://wiki.archlinux.org/")).icon("language"),
        ],
        "trigger" => vec![
            run("Screenshot", "screenshot_region", &["screenshot", "toolbar"]), run("Colour Picker", "palette", &["apps", "color"]), run("Clipboard", "content_paste", &["spotlight", "open", "clipboard"]),
            run("Dark Mode", "contrast", &["look", "toggle"]), run("Night Shift", "nightlight", &["night", "toggle"]), run("Stay Awake", "coffee", &["awake", "toggle"]), run("Silence Notifications", "do_not_disturb_on", &["notifications", "focus"]),
        ],
        "style" => vec![
            go("Theme", "palette", "theme"), go("System Style", "web_asset", "os"), run("Background", "wallpaper", &["settings", "open", "wallpaper"]), run("Font", "text_fields", &["settings", "open", "appearance"]), run("App Themes", "apps", &["settings", "open", "apptheme"]),
        ],
        "theme" => {
            let now = crate::skins::find(a.store.str("look", "theme", "macos")).id;
            crate::skins::SKINS.iter().filter(|s| s.id != "custom").map(|s| item(s.name, |a| crate::settings::choose_colors(a, s.id)).icon("palette").check(s.id == now)).collect()
        }
        "os" => {
            let now = crate::styles::of(&a.store).id;
            crate::styles::STYLES.iter().map(|s| item(s.name, |a| crate::styles::choose(a, s.id)).icon("web_asset").check(s.id == now)).collect()
        }
        "setup" => vec![
            run("Wi-Fi", "wifi", &["settings", "open", "wifi"]), run("Bluetooth", "bluetooth", &["settings", "open", "bluetooth"]), run("Audio", "volume_up", &["settings", "open", "sound"]), run("Monitors", "light_mode", &["settings", "open", "display"]),
            run("Input", "mouse", &["settings", "open", "input"]), run("Keybindings", "keyboard", &["settings", "open", "keyboard"]), run("Bar", "toolbar", &["settings", "open", "bar"]), run("Windows", "web_asset", &["settings", "open", "windows"]), run("All Settings", "settings", &["settings", "open"]),
        ],
        "system" => vec![
            run("Lock", "lock", &["lock", "lock"]), item("Suspend", |a| sys::power(a, "suspend")).icon("bedtime"), run("Log Out", "logout", &["logoMenu", "ask", "logout"]), run("Restart", "restart_alt", &["logoMenu", "ask", "restart"]), run("Shut Down", "power_settings_new", &["logoMenu", "ask", "shutdown"]),
        ],
        _ => vec![
            run("Apps", "apps", &["spotlight", "toggleMode", "apps"]), go("Learn", "info", "learn"), go("Trigger", "bolt", "trigger"), go("Style", "palette", "style"), go("Setup", "tune", "setup"),
            item("Install", |a| a.niri_spawn(&["cachyos-pi"])).icon("extension"), run("Update", "update", &["apps", "update"]), item("About", |a| crate::dialogs::show(a, "about")).icon("computer"), go("System", "power_settings_new", "system"),
        ],
    }
}
pub fn open_logo(a: &mut App, out: &str) {
    if a.theme.kit == crate::ui::Kit::Omarchy {
        let items = omarchy(a, "");
        return menu::open(a, "logo", out, At::Middle, items);
    }
    let ask = |l: &str, w: &'static str| item(l, move |a| crate::dialogs::show(a, w));
    let user = std::env::var("USER").unwrap_or_default();
    let items = vec![
        ask("About This PC", "about"), line(),
        cmd("Settings…", &["settings", "toggle"], ""), cmd("Software Update…", &["apps", "update"], ""), item("Install Apps…", |a| a.niri_spawn(&["cachyos-pi"])), line(),
        cmd("Activity Monitor", &["apps", "monitor"], ""), ask("Force Quit…", "forcequit"), line(),
        item("Sleep", |a| sys::power(a, "suspend")), ask("Restart…", "restart"), ask("Shut Down…", "shutdown"), line(),
        cmd("Lock Screen", &["lock", "lock"], "Mod+Alt+L"), ask(&format!("Log Out {user}…"), "logout"),
    ];
    let x = a.s.bar.logo.get(out).copied().unwrap_or(8.);
    menu::open(a, "logo", out, At::Below(x), items);
}
