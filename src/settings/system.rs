//! Lock screen, windows, shortcuts, mouse and touchpad, default apps, about
use super::{Page, number};
use std::{path::PathBuf, rc::Rc};
use crate::{app::{App, output}, gfx::*, ipc::shell, kdl::{self, Node}, niri, sys};
use serde_json::{Value, json};
use std::collections::HashMap;

/// What pages load while they are open
#[derive(Default)]
pub struct Data {
    /// Copies of the settings, newest first
    pub backups: Vec<String>,
    /// Reset was clicked once
    pub sure: bool,
    /// The dot that shows the animation speed
    pub demo: Option<crate::ui::Tween>,
    /// Connections: name, up, details
    pub net: Vec<(String, bool, Vec<(String, String)>)>,
    pub themes: Vec<String>,
    /// What GTK apps read, by key
    pub gtk: HashMap<String, String>,
    pub gtk_own: Vec<String>,
    pub gtk_themes: Vec<String>,
    pub cursors: Vec<String>,
    /// The network whose password is asked for
    pub join: String,
    pub share: Option<super::devices::Share>,
    pub storage: super::storage::State,
    pub fonts: Vec<(String, String, bool)>,
    /// niri's config
    config: Vec<Node>,
    /// Kind of file -> apps that open it, and the default
    apps: HashMap<&'static str, (Vec<(String, String)>, String)>,
    about: Vec<(String, String)>,
    /// Keyboard layouts: id, name
    layouts: Vec<(String, String)>,
    zones: Vec<String>,
    /// Time from the network
    ntp: bool,
    /// What niri says about its config
    check: String,
    /// Autostart files: path, name, on
    startup: Vec<(PathBuf, String, bool)>,
    /// The display whose settings are shown
    pub screen: String,
    /// Screen being dragged: name, distance, where from
    pub moving: Option<(String, f32, f32, f32, f32)>,
}

pub fn lock(p: &mut Page) {
    look_at(p);
    p.group("When not in use");
    p.pick("Lock after", "lock.after", 0., &[(1., "1 minute"), (2., "2 minutes"), (5., "5 minutes"), (10., "10 minutes"), (15., "15 minutes"), (30., "30 minutes"), (60., "1 hour"), (0., "Never")]).words("idle");
    p.pick("Turn the display off after", "lock.blank", 0., &[(1., "1 minute"), (2., "2 minutes"), (5., "5 minutes"), (10., "10 minutes"), (15., "15 minutes"), (30., "30 minutes"), (0., "Never")]).words("idle screen blank");
    p.pick("Sleep after", "lock.sleep", 0., &[(5., "5 minutes"), (15., "15 minutes"), (30., "30 minutes"), (60., "1 hour"), (120., "2 hours"), (0., "Never")]).words("idle suspend");
    p.foot("Keep Awake in Control Center holds both back.");
    p.group("");
    let text = p.a.store.str("lock", "message", "").to_string();
    p.field("Message", &text, "None", |a, t| a.set("lock", "message", t.trim().into())).reset("lock.message").words("text owner lost").note("On the lock screen and the login screen");
    p.link("Style, picture and clock", "Login Screen", |a| super::go(a, "greeter")).words("style clock picture");
    p.button("Lock the screen now", "Lock", |a| shell(a, &["lock", "lock"]));
}
/// How the login and the lock screen look now
fn look_at(p: &mut Page) {
    p.group("Preview");
    let o = p.a.out("");
    let k = o.h as f32 / o.w.max(1) as f32;
    p.custom("Preview", move |_, w| (w - 28.).min(460.) * k + 28., move |a, ui, b| {
        let w = (b.w - 28.).min(460.);
        let c = r(b.x + (b.w - w) / 2., b.y + 14., w, w * k);
        crate::login::miniature(a, ui, c);
        let over = ui.click(c, crate::login::preview);
        if over {
            ui.c.rect(c, 10., Col::BLACK.a(0.35));
            ui.glyph(c, "open_in_full", 34., Col::WHITE);
        }
    }).words("look try live");
    p.button("On the whole screen", "Preview", crate::login::preview).note("Nothing is locked; a click or Escape ends it").words("look try fullscreen");
}
pub fn greeter(p: &mut Page) {
    use crate::{login, styles::STYLES};
    look_at(p);
    p.group("Style");
    let now = p.a.store.str("login", "style", "theme").to_string();
    p.switch_by("Like the desktop", now == "theme", |a, on| {
        let id = if on { "theme" } else { a.theme.style };
        a.set("login", "style", id.into());
    }).words("follow style os").note("Changes along with the style in Appearance");
    let shown = if now == "theme" { p.a.theme.style.to_string() } else { now };
    p.tiles("Style of the login screen", STYLES.iter().map(|s| s.name.to_string()).collect(), STYLES.iter().position(|s| s.id == shown), (104., 66.), |_, ui, b, i| login::sketch(ui, b, STYLES[i].id), |a, i| a.set("login", "style", STYLES[i].id.into())).words("greeter macos android windows gnome omarchy");
    p.foot("For the login screen and the lock screen alike.");
    p.group("Background");
    p.choice("Picture", "login.back", "wallpaper", &[("wallpaper", "Wallpaper"), ("file", "Another one"), ("color", "Plain colour")]).words("background wallpaper color");
    let back = p.a.store.str("login", "back", "wallpaper").to_string();
    if back == "file" {
        let file = p.a.store.str("login", "file", "").to_string();
        p.field("File", &file, "/home/…/picture.jpg", |a, t| {
            let t = t.trim().replacen('~', &crate::sys::home(), 1);
            if t.is_empty() || std::path::Path::new(&t).is_file() {
                a.set("login", "file", t.into());
            } else {
                crate::osd::toast(a, "There is no such file", &t, true);
            }
        }).reset("login.file");
    }
    p.slide("Blur", "login.blur", 3., (0., 12., 1.), "").off(back == "color").words("soft");
    p.slide("Darker", "login.dim", 20., (0., 70., 5.), "%").off(back == "color").words("dim dark brightness");
    p.group("Content");
    p.choice("Clock", "login.clock", "theme", &[("theme", "Style"), ("large", "Large"), ("stacked", "Two lines"), ("small", "Small"), ("none", "None")]).words("time date");
    p.choice("Your picture", "login.picture", "theme", &[("theme", "Style"), ("large", "Large"), ("small", "Small"), ("none", "None")]).words("avatar face");
    p.choice("Power buttons", "login.power", "theme", &[("theme", "Style"), ("below", "Below"), ("corner", "In the corner")]).words("shut down restart sleep");
    if !std::path::Path::new("/var/cache/macshell-greeter").is_dir() {
        p.foot("macshell is not the login screen of this computer. sudo greeter/install.sh in its source folder makes it that.");
    }
}

// ---- niri's config
pub fn load_config(a: &mut App, on: bool) {
    if on && a.s.settings.data.config.is_empty() {
        reload_config(a);
    }
}
/// The config, and whether niri takes it
pub fn load_compositor(a: &mut App, on: bool) {
    if !on {
        return;
    }
    reload_config(a);
    a.bg(|| std::process::Command::new("niri").arg("validate").env("NO_COLOR", "1").output(), |a, r| {
        a.s.settings.data.check = match r {
            Ok(o) if o.status.success() => "niri accepts it".into(),
            Ok(o) => format!("Problem: {}", String::from_utf8_lossy(&o.stderr).trim().chars().take(400).collect::<String>()),
            Err(e) => e.to_string(),
        };
        a.redraw("settings");
    });
}
fn reload_config(a: &mut App) {
    a.bg(kdl::config, |a, c| {
        a.s.settings.data.config = c;
        super::loaded(a);
    });
}
/// A number from our own settings, or else from the config
pub(super) fn setting(p: &Page, s: &str, k: &str, path: &[&str], or: f64) -> f32 {
    let c = || kdl::last(&p.a.s.settings.data.config, path).and_then(|n| n.arg().parse().ok()).unwrap_or(or);
    p.a.store.get(s, k).as_f64().unwrap_or_else(c) as f32
}

pub fn windows(p: &mut Page) {
    p.group("");
    let gaps = setting(p, "windows", "gaps", &["layout", "gaps"], 16.);
    p.slide_by("Gaps between windows", gaps, (0., 40., 1.), " px", |a, v| set_window(a, "gaps", number(v))).reset("windows.gaps").late().words("spacing margin");
    // The rule for all windows, not one of the exceptions
    let rule = p.a.s.settings.data.config.iter().rev().filter(|n| n.name == "window-rule" && n.kid("match").is_none()).find_map(|n| n.kid("geometry-corner-radius")?.arg().parse::<f32>().ok());
    let radius = p.a.store.get("windows", "radius").as_f64().map(|v| v as f32).or(rule).unwrap_or(0.);
    p.slide_by("Corner radius", radius, (0., 30., 1.), " px", |a, v| set_window(a, "radius", number(v))).reset("windows.radius").late().words("rounded");
    let center = p.a.store.get("windows", "center").as_str().map(String::from).or(kdl::last(&p.a.s.settings.data.config, &["layout", "center-focused-column"]).map(|n| n.arg().to_string())).unwrap_or("never".into());
    let l = ["never", "on-overflow", "always"];
    p.choice_by("Centre the active window", ["Never", "When needed", "Always"].map(String::from).to_vec(), l.iter().position(|x| *x == center), move |a, i| set_window(a, "center", json!(l[i]))).reset("windows.center");
    let width = setting(p, "windows", "width", &["layout", "default-column-width", "proportion"], 0.5);
    let l = [0.333, 0.5, 0.667, 1.];
    p.choice_by("New windows open", ["A third", "Half", "Two thirds", "Full width"].map(String::from).to_vec(), l.iter().position(|x| (x - width).abs() < 0.01), move |a, i| set_window(a, "width", number(l[i]))).reset("windows.width").words("size default column");
    let alone = p.a.store.get("windows", "alone").as_bool().unwrap_or_else(|| kdl::last(&p.a.s.settings.data.config, &["layout", "always-center-single-column"]).is_some_and(|n| n.arg() != "false"));
    p.switch_by("Centre a window that is alone", alone, |a, on| set_window(a, "alone", on.into())).reset("windows.alone");
    let edge = setting(p, "windows", "struts", &["layout", "struts", "left"], 0.);
    p.slide_by("Extra room at the sides", edge, (0., 80., 4.), " px", |a, v| set_window(a, "struts", number(v))).reset("windows.struts").late().words("struts margin peek").note("To see the next window");
    let tabs = p.a.store.get("windows", "tabbed").as_bool().unwrap_or_else(|| kdl::last(&p.a.s.settings.data.config, &["layout", "default-column-display"]).is_some_and(|n| n.arg() == "tabbed"));
    p.switch_by("Stack columns as tabs", tabs, |a, on| set_window(a, "tabbed", on.into())).reset("windows.tabbed").words("tabbed").note("For new columns");
    let above = p.a.store.get("windows", "above").as_bool().unwrap_or_else(|| kdl::last(&p.a.s.settings.data.config, &["layout", "empty-workspace-above-first"]).is_some());
    p.switch_by("Empty workspace before the first", above, |a, on| set_window(a, "above", on.into())).reset("windows.above");
    p.group("Focus and effects");
    let ring = setting(p, "windows", "ring", &["layout", "focus-ring", "width"], 0.);
    p.slide_by("Ring around the active window", ring, (0., 8., 1.), " px", |a, v| set_window(a, "ring", number(v))).reset("windows.ring").late().words("border focus").note("0 is none");
    let kind = p.a.store.str("windows", "ringColor", "accent").to_string();
    let at = match kind.as_str() { "accent" => 0, "gradient" => 1, _ => 2 };
    p.choice_by("Ring colour", ["Accent", "Gradient", "Custom"].map(String::from).to_vec(), Some(at), |a, i| set_window(a, "ringColor", ["accent", "gradient", "#ff9f0a"][i].into())).reset("windows.ringColor").off(ring == 0.).words("color border");
    if at == 2 && ring > 0. {
        super::shell::color(p, "Custom ring colour", &kind, |a, c| set_window(a, "ringColor", c.into()));
    }
    let shadow = p.a.store.get("windows", "shadow").as_bool().unwrap_or_else(|| kdl::last(&p.a.s.settings.data.config, &["layout", "shadow", "on"]).is_some());
    p.switch_by("Shadows", shadow, |a, on| set_window(a, "shadow", on.into())).reset("windows.shadow");
    let soft = setting(p, "windows", "softness", &["layout", "shadow", "softness"], 30.);
    p.slide_by("Shadow size", soft, (5., 80., 5.), " px", |a, v| set_window(a, "softness", number(v))).reset("windows.softness").late().off(!shadow).words("softness");
    let blur = setting(p, "windows", "blur", &["blur", "passes"], 3.);
    p.slide_by("Blur strength", blur, (0., 6., 1.), "", |a, v| set_window(a, "blur", number(v))).reset("windows.blur").late().words("glass transparency background").note("Behind menus, the bar and the Dock; 0 is none");
    let sat = setting(p, "windows", "saturation", &["blur", "saturation"], 1.5);
    p.slide_by("Blur colour", sat * 100., (0., 300., 25.), "%", |a, v| set_window(a, "saturation", number(v / 100.))).reset("windows.saturation").late().off(blur == 0.).words("saturation vivid");
    let noise = setting(p, "windows", "noise", &["blur", "noise"], 0.02);
    p.slide_by("Blur grain", (noise * 100.).round(), (0., 20., 1.), "%", |a, v| set_window(a, "noise", number(v / 100.))).reset("windows.noise").late().off(blur == 0.).words("noise frosted");
    let dim = p.a.store.num("windows", "inactive", 100.) as f32;
    p.slide_by("Opacity of inactive windows", dim, (50., 100., 5.), "%", |a, v| set_window(a, "inactive", number(v))).reset("windows.inactive").late().words("transparency dim");
    p.group("Overview");
    let corner = p.a.store.get("windows", "corner").as_bool().unwrap_or_else(|| kdl::last(&p.a.s.settings.data.config, &["gestures", "hot-corners", "off"]).is_none());
    p.switch_by("Open at the top left corner", corner, |a, on| set_window(a, "corner", on.into())).reset("windows.corner").words("hot corner mission control");
    let zoom = setting(p, "windows", "zoom", &["overview", "zoom"], 0.5);
    p.slide_by("Size of the workspaces", zoom * 100., (20., 75., 5.), "%", |a, v| set_window(a, "zoom", number(v / 100.))).reset("windows.zoom").late().words("overview zoom");
    p.button("Overview", "Open", |a| a.niri("ToggleOverview", Value::Null));
    p.group("niri");
    let state = p.a.s.settings.data.check.clone();
    p.button("Configuration", "Check", |a| load_compositor(a, true)).words("niri config kdl validate error").note(if state.is_empty() { "Checking…".into() } else { state });
    p.button("Config folder", "Open", |a| crate::sys::open_path(a, &format!("{}/.config/niri", sys::home()))).words("niri kdl edit");
    p.group("Rules for apps");
    for (i, r) in crate::winrules::rules(p.a).iter().enumerate() {
        let what: Vec<&str> = [(r.floating, "Floating"), (r.maximized, "Fills the screen"), (r.hidden, "Hidden while sharing"), (r.opacity < 100, "See-through")].into_iter().filter(|w| w.0).map(|w| w.1).collect();
        p.button(r.name.clone(), "Remove", move |a| crate::winrules::remove(a, i)).note(what.join(", "));
    }
    p.foot("Press Mod+Shift+W in a window to choose how its app opens.");
}
pub(super) fn set_window(a: &mut App, key: &str, v: Value) {
    a.set("windows", key, v);
    write_windows(a);
}
/// The other end of the gradient: the accent with its channels turned
fn ring_end(c: Col) -> Col {
    Col(c.2, c.0, c.1, 1.)
}
/// Also when the accent changed, which colours the ring
pub fn write_windows(a: &mut App) {
    let accent = a.theme.primary.to_hex();
    let w = &a.store.data["windows"];
    let mut t = String::from("// Written by macshell, see Settings, Compositor\nlayout {\n");
    if let Some(g) = w["gaps"].as_f64() {
        t += &format!("    gaps {g}\n");
    }
    if let Some(c) = w["center"].as_str() {
        t += &format!("    center-focused-column {}\n", kdl::quote(c));
    }
    if let Some(n) = w["width"].as_f64() {
        t += &format!("    default-column-width {{ proportion {n}; }}\n");
    }
    match w["ring"].as_f64() {
        Some(0.) => t += "    focus-ring { off; }\n",
        Some(n) => {
            let color = match w["ringColor"].as_str() {
                Some("gradient") => format!("active-gradient from=\"#{accent:06x}\" to=\"#{:06x}\" angle=45", ring_end(a.theme.primary).to_hex()),
                own => format!("active-color \"#{:06x}\"", own.and_then(crate::skins::hex).map_or(accent, |c| c.to_hex())),
            };
            t += &format!("    focus-ring {{\n        on\n        width {n}\n        {color}\n    }}\n");
        }
        None => {}
    }
    if let Some(n) = w["struts"].as_f64() {
        t += &format!("    struts {{ left {n}; right {n}; }}\n");
    }
    if let Some(on) = w["tabbed"].as_bool() {
        t += &format!("    default-column-display \"{}\"\n", if on { "tabbed" } else { "normal" });
    }
    if let Some(on) = w["above"].as_bool() {
        t += &format!("    empty-workspace-above-first {on}\n");
    }
    if let Some(on) = w["alone"].as_bool() {
        t += &format!("    always-center-single-column {on}\n");
    }
    let soft = w["softness"].as_f64().map_or(String::new(), |n| format!("softness {n}; "));
    match w["shadow"].as_bool() {
        Some(false) => t += "    shadow { off; }\n",
        Some(true) => t += &format!("    shadow {{ on; {soft}}}\n"),
        None if !soft.is_empty() => t += &format!("    shadow {{ {soft}}}\n"),
        None => {}
    }
    t += "}\n";
    match w["blur"].as_f64() {
        Some(0.) => t += "blur { off; }\n",
        n => {
            let part = |k: &str, v: Option<f64>| v.map_or(String::new(), |v| format!("{k} {v}; "));
            let l = part("passes", n) + &part("saturation", w["saturation"].as_f64()) + &part("noise", w["noise"].as_f64());
            if !l.is_empty() {
                t += &format!("blur {{ {}{l}}}\n", if n.is_some() { "on; " } else { "" });
            }
        }
    }
    if let Some(on) = w["corner"].as_bool() {
        t += &format!("gestures {{ hot-corners {{ {}; }}; }}\n", if on { "top-left" } else { "off" });
    }
    if let Some(n) = w["zoom"].as_f64() {
        t += &format!("overview {{ zoom {n}; }}\n");
    }
    t += &super::motion::kdl(w);
    let mut cursor = w["pointer"].as_f64().map_or(String::new(), |n| format!("xcursor-size {n}; "));
    if let Some(n) = w["cursor"].as_str() {
        cursor += &format!("xcursor-theme {}; ", kdl::quote(n));
    }
    if let Some(on) = w["hideTyping"].as_bool() {
        cursor += &format!("hide-when-typing {on}; ");
    }
    if let Some(n) = w["hideIdle"].as_f64().filter(|n| *n > 0.) {
        cursor += &format!("hide-after-inactive-ms {}; ", n * 1000.);
    }
    if !cursor.is_empty() {
        t += &format!("cursor {{ {cursor}}}\n");
    }
    if let Some(n) = w["inactive"].as_f64().filter(|n| *n < 100.) {
        t += &format!("window-rule {{\n    match is-focused=false\n    opacity {}\n}}\n", n / 100.);
    }
    if let Some(r) = w["radius"].as_f64() {
        t += &format!("window-rule {{\n    geometry-corner-radius {r}\n    clip-to-geometry true\n}}\n");
    }
    kdl::write(a, "windows.kdl", t, |_, _| {});
}

/// "Mod+Shift+Slash" as people write it
fn keys(s: &str) -> String {
    s.split('+').map(|k| match k {
        "Slash" => "/", "Comma" => ",", "Period" => ".", "Minus" => "−", "Equal" => "=", "BracketLeft" => "[", "BracketRight" => "]", "Return" => "Enter", "Escape" => "Esc", "grave" => "`", "Semicolon" => ";", "Apostrophe" => "'",
        "Left" => "←", "Right" => "→", "Up" => "↑", "Down" => "↓", "Page_Up" => "Page Up", "Page_Down" => "Page Down",
        "XF86AudioRaiseVolume" => "Volume Up", "XF86AudioLowerVolume" => "Volume Down", "XF86AudioMute" => "Mute", "XF86AudioMicMute" => "Mic Mute", "XF86AudioPlay" => "Play", "XF86AudioPause" => "Pause", "XF86AudioNext" => "Next Track", "XF86AudioPrev" => "Previous Track", "XF86AudioStop" => "Stop",
        "XF86MonBrightnessUp" => "Brightness Up", "XF86MonBrightnessDown" => "Brightness Down", "Print" => "Print Screen",
        k => k.strip_prefix("XF86").unwrap_or(k),
    }).collect::<Vec<_>>().join(" + ")
}
fn action(n: &Node) -> String {
    match n.name.as_str() {
        "spawn" | "spawn-sh" => {
            let mut l = n.args.iter().map(|a| a.rsplit('/').next().unwrap_or(a));
            format!("Run {}", l.by_ref().take(4).collect::<Vec<_>>().join(" "))
        }
        name => {
            let words = name.replace('-', " ");
            let args = n.args.join(" ");
            let s = words[..1].to_uppercase() + &words[1..];
            if args.is_empty() { s } else { format!("{s} {args}") }
        }
    }
}
/// Layouts by name, from the list that comes with xkb
pub fn load_keyboard(a: &mut App, on: bool) {
    load_config(a, on);
    if on {
        crate::keys::read(a, true);
        let t = std::fs::read_to_string("/usr/share/X11/xkb/rules/evdev.lst").unwrap_or_default();
        let l = t.lines().skip_while(|l| *l != "! layout").skip(1).take_while(|l| !l.starts_with('!'));
        a.s.settings.data.layouts = l.filter_map(|l| l.trim().split_once(' ')).map(|(id, name)| (id.into(), name.trim().into())).collect();
        a.s.settings.data.layouts.sort_by(|a, b| a.1.cmp(&b.1));
    }
}
pub fn keyboard(p: &mut Page) {
    let s = section(p.a, "keyboard");
    let num = |k: &str, or: f32| s.kid(k).and_then(|n| n.arg().parse().ok()).unwrap_or(or);
    p.group("Typing");
    let xkb = s.kid("xkb").cloned().unwrap_or(Node { name: "xkb".into(), ..Node::default() });
    let (now, l) = (xkb.kid("layout").map_or("", |n| n.arg()).to_string(), p.a.s.settings.data.layouts.clone());
    let at = if now.is_empty() { Some(0) } else { l.iter().position(|x| x.0 == now).map(|i| i + 1) };
    let names = std::iter::once("System default".into()).chain(l.iter().map(|x| x.1.clone())).collect();
    let more: Vec<String> = now.split(',').filter(|x| !x.is_empty()).map(String::from).collect();
    // Several share one list of variants, so those are left out then.
    let write = { let xkb = xkb.clone(); move |a: &mut App, l: &[String]| {
        let mut x = xkb.clone();
        x.kids.retain(|k| k.name != "layout" && k.name != "variant");
        x.kids.push(Node { name: "layout".into(), args: vec![l.join(",")], ..Node::default() });
        set_node(a, "keyboard", "xkb", Some(x));
    } };
    let all = l.clone();
    p.choice_by("Layout", names, at, move |a, i| {
        let mut x = xkb.clone();
        // A variant belongs to its layout.
        x.kids.retain(|k| k.name != "layout" && k.name != "variant");
        // Empty, not left out: niri adds this section to the one in the user's config.
        x.kids.push(Node { name: "layout".into(), args: vec![if i > 0 { l[i - 1].0.clone() } else { String::new() }], ..Node::default() });
        set_node(a, "keyboard", "xkb", Some(x));
    }).words("language input source").note(if now.contains(',') { format!("Now several: {now}") } else { String::new() });
    let left: Vec<(String, String)> = all.iter().filter(|x| !more.contains(&x.0)).cloned().collect();
    let (w, have) = (write.clone(), if more.is_empty() { vec!["us".to_string()] } else { more.clone() });
    p.choice_by("Add another layout", left.iter().map(|x| x.1.clone()).collect(), None, move |a, i| {
        let mut l = have.clone();
        l.push(left[i].0.clone());
        w(a, &l);
    }).off(more.len() > 3).words("language second input source").note("The bar switches between them");
    if more.len() > 1 {
        for id in &more {
            let (w, rest) = (write.clone(), more.iter().filter(|m| *m != id).cloned().collect::<Vec<_>>());
            p.button(all.iter().find(|x| x.0 == *id).map_or(id.clone(), |x| x.1.clone()), "Remove", move |a| w(a, &rest)).under();
        }
    }
    p.slide_by("Key repeat rate", num("repeat-rate", 25.), (5., 80., 5.), " per second", |a, v| set_input(a, "keyboard", "repeat-rate", Some(format!("{v:.0}")))).undo(num("repeat-rate", 25.) != 25., |a| set_input(a, "keyboard", "repeat-rate", None)).late();
    p.slide_by("Delay until repeat", num("repeat-delay", 600.), (150., 1000., 50.), " ms", |a, v| set_input(a, "keyboard", "repeat-delay", Some(format!("{v:.0}")))).undo(num("repeat-delay", 600.) != 600., |a| set_input(a, "keyboard", "repeat-delay", None)).late();
    p.switch_by("Num Lock at the start", s.kid("numlock").is_some_and(|n| n.arg() != "false"), |a, on| set_input(a, "keyboard", "numlock", Some(on.to_string())));
    p.group("Input method");
    match p.a.s.keys.fcitx.clone() {
        Some(f) => {
            for (id, _) in &f.items {
                let (n, id) = (crate::keys::name(p.a, id), id.clone());
                p.button(n, "Remove", move |a| crate::keys::put(a, &id, false)).off(f.items.len() < 2);
            }
            let l: Vec<(String, String)> = p.a.s.keys.methods.iter().filter(|m| !f.items.iter().any(|i| i.0 == m.0)).map(|m| (m.0.clone(), m.1.clone())).collect();
            p.choice_by("Add an input method", l.iter().map(|m| m.1.clone()).collect(), None, move |a, i| crate::keys::put(a, &l[i].0, true)).words("fcitx fcitx5 ibus pinyin mozc japanese chinese korean language");
            p.button("More settings of fcitx5", "Open…", crate::keys::configure).words("input method configure shortcut");
            p.foot("Chinese, Japanese or Korean need a package of their own, such as fcitx5-chinese-addons, fcitx5-mozc or fcitx5-hangul.");
        }
        None => drop(p.text("fcitx5", "Not running").note("For languages with more signs than keys")),
    }
    p.group("On-screen keyboard");
    let on = crate::keys::shown(p.a);
    p.switch_by("Show it", on, |a, _| crate::keys::toggle_screen(a)).words("virtual keyboard touch osk");
    p.switch("Windows make room for it", "keyboard.push", true).words("virtual keyboard").note("From the next time it opens");
    p.pick("Size", "keyboard.size", 46., &[(36., "Small"), (46., "Medium"), (58., "Large")]).words("virtual keyboard");
    let on = crate::bar::items(p.a).iter().any(|i| i == "sys:keyboard");
    p.switch_by("Keyboard in the bar", on, |a, on| crate::bar::put(a, "sys:keyboard", on.then_some("items"))).note("Click for languages and input methods, right click for the on-screen keyboard");
    let mut l: Vec<(String, String, u8)> = vec![];
    for b in p.a.s.settings.data.config.iter().filter(|n| n.name == "binds").flat_map(|n| &n.kids) {
        let Some(act) = b.kids.first() else { continue };
        let title = b.prop("hotkey-overlay-title").filter(|t| *t != "null").map_or_else(|| action(act), String::from);
        let group = match act.name.as_str() {
            "spawn" | "spawn-sh" => 0,
            n if n.contains("workspace") => 2,
            n if ["column", "window", "focus", "floating", "tabbed", "consume", "expel"].iter().any(|w| n.contains(w)) => 1,
            _ => 3,
        };
        // Later ones replace earlier ones of the same keys.
        l.retain(|x| x.0 != b.name);
        l.push((b.name.clone(), title, group));
    }
    for (g, title) in ["Apps and Shell", "Windows", "Workspaces", "System"].iter().enumerate() {
        p.group(title);
        // One row for all keys that do the same
        let mut rows: Vec<(String, String)> = vec![];
        for (k, t, _) in l.iter().filter(|x| x.2 == g as u8) {
            match rows.iter_mut().find(|r| r.0 == *t) {
                Some(r) => r.1 += &format!("   {}", keys(k)),
                None => rows.push((t.clone(), keys(k))),
            }
        }
        for (t, k) in rows {
            p.text(t, &k).words(&k);
        }
    }
    if !l.is_empty() {
        p.foot("Shortcuts are set in ~/.config/niri. Mod is the Super key.");
    }
}

// ---- mouse and touchpad
/// One option of a device section: our key, niri's name, and what it is
enum Opt {
    Flag(&'static str, &'static str),
    /// Without a value there is no line, so niri's own default counts
    Pick(&'static str, &'static [(&'static str, &'static str)]),
    Speed,
    Scroll,
}
const PAD: &[Opt] = &[
    Opt::Speed, Opt::Scroll, Opt::Flag("natural-scroll", "Natural scrolling"), Opt::Flag("tap", "Tap to click"), Opt::Flag("dwt", "Ignore while typing"), Opt::Flag("drag-lock", "Drag lock"),
    Opt::Pick("click-method", &[("button-areas", "Bottom corners"), ("clickfinger", "Two fingers")]), Opt::Pick("scroll-method", &[("two-finger", "Two fingers"), ("edge", "Edge"), ("no-scroll", "Off")]),
    Opt::Flag("disabled-on-external-mouse", "Off while a mouse is connected"),
];
const MOUSE: &[Opt] = &[Opt::Speed, Opt::Scroll, Opt::Flag("natural-scroll", "Natural scrolling"), Opt::Flag("left-handed", "Left-handed"), Opt::Pick("accel-profile", &[("adaptive", "On"), ("flat", "Off")])];
const DEVICES: [(&str, &str, &[Opt]); 3] = [("keyboard", "Keyboard", &[]), ("touchpad", "Touchpad", PAD), ("mouse", "Mouse", MOUSE)];

/// The section as it counts now: the last one in the config, as niri does not merge them
fn section(a: &App, dev: &str) -> Node {
    kdl::last(&a.s.settings.data.config, &["input", dev]).cloned().unwrap_or(Node { name: dev.into(), ..Node::default() })
}
/// Changes one line of a device section; None removes it
fn set_input(a: &mut App, dev: &str, name: &str, v: Option<String>) {
    set_node(a, dev, name, v.map(|v| Node { name: name.into(), args: if v.is_empty() { vec![] } else { vec![v] }, ..Node::default() }));
}
fn set_node(a: &mut App, dev: &str, name: &str, v: Option<Node>) {
    let mut n = section(a, dev);
    n.kids.retain(|k| k.name != name);
    n.kids.extend(v);
    // Shown at once, and kept if niri takes it
    a.s.settings.data.config.push(Node { name: "input".into(), kids: vec![n], ..Node::default() });
    write_input(a, None);
}
/// Switches of the input section itself
const POINTER: [(&str, &str); 2] = [("focus-follows-mouse", "Focus follows the pointer"), ("warp-mouse-to-focus", "Pointer follows the focus")];
fn write_input(a: &mut App, change: Option<(&str, bool)>) {
    // Whole sections, or what the user's own config says there would be lost
    let mut kids: Vec<Node> = DEVICES.iter().map(|d| section(a, d.0)).filter(|s| !s.kids.is_empty()).collect();
    for (name, _) in POINTER {
        let now = kdl::last(&a.s.settings.data.config, &["input", name]).cloned();
        match change.filter(|c| c.0 == name) {
            Some((_, false)) => {}
            Some(_) => kids.push(now.unwrap_or(Node { name: name.into(), ..Node::default() })),
            None => kids.extend(now),
        }
    }
    let all = Node { name: "input".into(), kids, ..Node::default() };
    kdl::write(a, "input.kdl", format!("// Written by macshell, see Settings, Keyboard and Mouse & Touchpad\n{all}"), |a, _| if a.find("settings").is_some() { reload_config(a) });
    a.redraw("settings");
}
pub fn input(p: &mut Page) {
    p.group("Pointer");
    let size = setting(p, "windows", "pointer", &["cursor", "xcursor-size"], 24.);
    p.slide_by("Pointer size", size, (16., 64., 4.), " px", |a, v| set_window(a, "pointer", number(v))).reset("windows.pointer").late().words("cursor").note("Apps that are open follow when started again");
    let typing = p.a.store.get("windows", "hideTyping").as_bool().unwrap_or_else(|| kdl::last(&p.a.s.settings.data.config, &["cursor", "hide-when-typing"]).is_some_and(|n| n.arg() != "false"));
    p.switch_by("Hide while typing", typing, |a, on| set_window(a, "hideTyping", on.into())).reset("windows.hideTyping").words("cursor pointer");
    let idle = p.a.store.num("windows", "hideIdle", 0.);
    let l = [0., 1., 3., 5., 10.];
    p.choice_by("Hide when it rests", ["Never", "1 s", "3 s", "5 s", "10 s"].map(String::from).to_vec(), l.iter().position(|x| *x == idle), move |a, i| set_window(a, "hideIdle", number(l[i] as f32))).reset("windows.hideIdle").words("cursor pointer inactive");
    for (k, name) in POINTER {
        let on = kdl::last(&p.a.s.settings.data.config, &["input", k]).is_some();
        p.switch_by(name, on, move |a, on| write_input(a, Some((k, on)))).words("mouse cursor");
    }
    for (dev, title, opts) in DEVICES.into_iter().skip(1) {
        let s = section(p.a, dev);
        p.group(title);
        let num = |k: &str, or: f32| s.kid(k).and_then(|n| n.arg().parse().ok()).unwrap_or(or);
        for o in opts {
            match *o {
                Opt::Speed => p.slide_by(&format!("{title} tracking speed"), num("accel-speed", 0.), (-1., 1., 0.1), "", move |a, v| set_input(a, dev, "accel-speed", Some(format!("{v:.1}")))).undo(num("accel-speed", 0.) != 0., move |a| set_input(a, dev, "accel-speed", None)).late().words("pointer acceleration"),
                Opt::Scroll => p.slide_by(&format!("{title} scrolling speed"), num("scroll-factor", 1.), (0.2, 3., 0.1), "×", move |a, v| set_input(a, dev, "scroll-factor", Some(format!("{v:.1}")))).undo(num("scroll-factor", 1.) != 1., move |a| set_input(a, dev, "scroll-factor", None)).late(),
                Opt::Flag(k, name) => p.switch_by(name, s.kid(k).is_some_and(|n| n.arg() != "false"), move |a, on| set_input(a, dev, k, on.then(String::new))).words(title),
                Opt::Pick(k, l) => {
                    let name = match k { "click-method" => "Right click with", "scroll-method" => "Scroll with", _ => "Pointer acceleration" };
                    let at = s.kid(k).and_then(|n| l.iter().position(|x| x.0 == n.arg())).unwrap_or(0);
                    p.choice_by(name, l.iter().map(|x| x.1.to_string()).collect(), Some(at), move |a, i| set_input(a, dev, k, Some(l[i].0.into()))).words(title)
                }
            };
        }
    }
    p.foot("Written to a file of its own that niri includes; niri checks it first.");
}

// ---- time zone
pub fn load_zones(a: &mut App, on: bool) {
    if on {
        a.bg(|| (output(&["timedatectl", "list-timezones"]).0.lines().map(String::from).collect(), output(&["timedatectl", "show", "-p", "NTP", "--value"]).0.trim() == "yes"), |a, r| {
            (a.s.settings.data.zones, a.s.settings.data.ntp) = r;
            a.redraw("settings");
        });
    }
}
/// The system asks for the password itself.
fn timedate(a: &mut App, args: [String; 2]) {
    a.bg(move || output(&["timedatectl", &args[0], &args[1]]), |a, (e, ok)| {
        if !ok {
            eprintln!("timedatectl: {e}");
        }
        unsafe { tzset() };
        crate::bar::changed(a);
        load_zones(a, true);
    });
}
unsafe extern "C" {
    fn tzset();
}
pub fn zone(p: &mut Page) {
    let (zones, ntp) = (p.a.s.settings.data.zones.clone(), p.a.s.settings.data.ntp);
    if zones.is_empty() {
        return;
    }
    p.group("Date & Time");
    p.switch_by("Set the time automatically", ntp, |a, on| timedate(a, ["set-ntp".into(), on.to_string()])).words("ntp network clock");
    let link = std::fs::read_link("/etc/localtime").unwrap_or_default().to_string_lossy().to_string();
    let at = zones.iter().position(|z| link.ends_with(&format!("zoneinfo/{z}")));
    p.choice_by("Time zone", zones.iter().map(|z| z.replace('_', " ")).collect(), at, move |a, i| timedate(a, ["set-timezone".into(), zones[i].clone()])).words("region city");
}

// ---- login items
fn autostart() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME").map_or_else(|_| PathBuf::from(sys::home()).join(".config"), PathBuf::from).join("autostart")
}
/// A desktop file's text, started at login or not
fn with_hidden(t: &str, hidden: bool) -> String {
    let mut out = String::new();
    let mut main = false;
    for l in t.lines() {
        if l.starts_with('[') {
            main = l.trim() == "[Desktop Entry]";
        }
        if !(main && l.split('=').next().is_some_and(|k| k.trim() == "Hidden")) {
            out += l;
            out.push('\n');
        }
        if main && l.starts_with('[') {
            out += &format!("Hidden={hidden}\n");
        }
    }
    out
}
pub fn load_startup(a: &mut App, on: bool) {
    if !on {
        return;
    }
    let mut l: Vec<(PathBuf, String, bool)> = vec![];
    // The user's file replaces the system's of the same name.
    for f in [autostart(), "/etc/xdg/autostart".into()].iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().map(|f| f.path()) {
        if f.extension().is_none_or(|e| e != "desktop") || l.iter().any(|x| x.0.file_name() == f.file_name()) {
            continue;
        }
        let t = std::fs::read_to_string(&f).unwrap_or_default();
        let main = t.split("\n[").next().unwrap_or("");
        let get = |k: &str| main.lines().find_map(|l| l.strip_prefix(k)?.trim_start().strip_prefix('=')).unwrap_or("").trim();
        let here = |k: &str| get(k).split(';').any(|d| d.eq_ignore_ascii_case("niri"));
        let own = f.starts_with(autostart());
        if (get("OnlyShowIn").is_empty() || here("OnlyShowIn")) && !here("NotShowIn") && (own || get("NoDisplay") != "true") {
            l.push((f.clone(), get("Name").into(), get("Hidden") != "true"));
        }
    }
    l.sort_by_key(|x| x.1.to_lowercase());
    a.s.settings.data.startup = l;
    a.redraw("settings");
}
/// Always writes the user's own file, never the system's
fn set_startup(a: &mut App, from: &std::path::Path, on: bool) {
    let (dir, name) = (autostart(), from.file_name().unwrap_or_default().to_owned());
    let tmp = dir.join(".macshell.new");
    let done = std::fs::read_to_string(from).and_then(|t| {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(&tmp, with_hidden(&t, !on))?;
        std::fs::rename(&tmp, dir.join(name))
    });
    if let Err(e) = done {
        eprintln!("autostart: {e}");
    }
    load_startup(a, true);
}
pub fn startup(p: &mut Page) {
    p.group("Open at login");
    let l = p.a.s.settings.data.startup.clone();
    for (f, name, on) in &l {
        let f = f.clone();
        p.switch_by(name, *on, move |a, on| set_startup(a, &f, on));
    }
    let more: Vec<(String, PathBuf)> = p.a.s.apps.list.iter().filter(|e| !e.hidden && !l.iter().any(|x| x.0.file_name() == e.path.file_name())).map(|e| (e.name.clone(), e.path.clone())).collect();
    let more = Rc::new(more);
    p.choice_by("Add an app", more.iter().map(|m| m.0.clone()).collect(), None, move |a, i| set_startup(a, &more[i].1, true));
    p.foot("Counts from the next login.");
}

// ---- default apps
const FILES: [(&str, &str, &[&str]); 8] = [
    ("Web browser", "language", &["x-scheme-handler/https", "x-scheme-handler/http", "text/html", "application/xhtml+xml"]),
    ("Email", "mail", &["x-scheme-handler/mailto"]),
    ("Files", "folder", &["inode/directory"]),
    ("Text", "description", &["text/plain"]),
    ("Pictures", "image", &["image/jpeg", "image/png", "image/webp", "image/gif", "image/bmp", "image/tiff"]),
    ("Video", "movie", &["video/mp4", "video/x-matroska", "video/webm", "video/quicktime", "video/x-msvideo"]),
    ("Music", "music_note", &["audio/mpeg", "audio/flac", "audio/ogg", "audio/x-wav", "audio/mp4"]),
    ("PDF", "picture_as_pdf", &["application/pdf"]),
];
pub fn load_apps(a: &mut App, on: bool) {
    if !on {
        return;
    }
    let l: Vec<(String, String, std::path::PathBuf, bool)> = a.s.apps.list.iter().map(|e| (e.id.clone(), e.name.clone(), e.path.clone(), e.hidden)).collect();
    a.bg(move || {
        let l: Vec<(String, String, String, bool)> = l.into_iter().filter_map(|(id, name, path, hidden)| {
            let t = std::fs::read_to_string(path).ok()?;
            Some((id, name, format!(";{}", t.lines().find_map(|l| l.strip_prefix("MimeType="))?), hidden))
        }).collect();
        // xdg-mime is a slow script, so all at the same time
        let asked: Vec<_> = FILES.iter().map(|f| std::thread::spawn(|| output(&["xdg-mime", "query", "default", f.2[0]]).0.trim().trim_end_matches(".desktop").to_string())).collect();
        FILES.iter().zip(asked).map(|((_, _, mimes), now)| {
            let now = now.join().unwrap_or_default();
            let apps = l.iter().filter(|x| (!x.3 || x.0 == now) && x.2.contains(&format!(";{};", mimes[0]))).map(|x| (x.0.clone(), x.1.clone())).collect();
            (mimes[0], (apps, now))
        }).collect::<HashMap<_, _>>()
    }, |a, m| {
        a.s.settings.data.apps = m;
        a.redraw("settings");
    });
}
pub fn apps(p: &mut Page) {
    p.group("");
    let empty = if p.a.s.settings.data.apps.is_empty() { "…" } else { "No app found" };
    for (name, icon, mimes) in FILES {
        let (l, now) = p.a.s.settings.data.apps.get(mimes[0]).cloned().unwrap_or_default();
        if l.is_empty() {
            p.text(name, empty).icon(icon);
            continue;
        }
        let icons = l.iter().map(|x| p.a.s.apps.icon(&x.0)).collect();
        // Two apps may have the same name.
        let names = l.iter().map(|x| if l.iter().filter(|y| y.1 == x.1).count() > 1 { format!("{} ({})", x.1, x.0.rsplit('.').next().unwrap_or("")) } else { x.1.clone() }).collect();
        p.choice_by(name, names, l.iter().position(|x| x.0 == now), move |a, i| {
            let id = l[i].0.clone();
            if let Some(d) = a.s.settings.data.apps.get_mut(mimes[0]) {
                d.1 = id.clone();
            }
            a.bg(move || {
                let app = format!("{id}.desktop");
                let mut c = vec!["xdg-mime", "default", &app];
                c.extend(mimes);
                output(&c)
            }, |a, (e, ok)| {
                if !ok {
                    eprintln!("xdg-mime: {e}");
                }
                load_apps(a, true);
            });
        }).icon(icon).icons(icons);
    }
    p.foot("The app that opens links and files of each kind.");
}

// ---- about
pub fn load_about(a: &mut App, on: bool) {
    if !on {
        return;
    }
    a.bg(|| {
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        let after = |t: &str, k: &str| t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_once([':', '='])).map(|x| x.1.trim().trim_matches('"').to_string()).unwrap_or_default();
        let kb = after(&read("/proc/meminfo"), "MemTotal").split(' ').next().and_then(|n| n.parse::<f64>().ok()).unwrap_or(0.);
        let disk = unsafe {
            let mut s: libc::statvfs = std::mem::zeroed();
            let ok = libc::statvfs(c"/".as_ptr(), &mut s) == 0;
            let gb = |n: u64| n as f64 * s.f_frsize as f64 / 1e9;
            if ok { format!("{:.0} GB free of {:.0} GB", gb(s.f_bavail), gb(s.f_blocks)) } else { String::new() }
        };
        let gpu = output(&["lspci"]).0.lines().filter(|l| l.contains("VGA") || l.contains("3D controller")).filter_map(|l| l.split_once("controller: ")).map(|l| l.1.trim().split(" (rev").next().unwrap_or("").to_string()).collect::<Vec<_>>().join(", ");
        let niri = niri::request(&json!("Version")).and_then(|v| v["Version"].as_str().map(String::from)).unwrap_or_default();
        let l = [
            ("Name", read("/etc/hostname").trim().to_string()),
            ("Model", [read("/sys/class/dmi/id/sys_vendor"), read("/sys/class/dmi/id/product_name")].map(|s| s.trim().to_string()).join(" ")),
            ("Processor", after(&read("/proc/cpuinfo"), "model name")),
            ("Graphics", gpu),
            ("Memory", format!("{:.0} GB", kb / 1048576.)),
            ("Disk", disk),
            ("System", after(&read("/etc/os-release"), "PRETTY_NAME")),
            ("Kernel", read("/proc/sys/kernel/osrelease").trim().to_string()),
            ("niri", niri),
            ("macshell", env!("CARGO_PKG_VERSION").to_string()),
        ];
        l.into_iter().filter(|x| !x.1.trim().is_empty()).map(|x| (x.0.to_string(), x.1)).collect::<Vec<_>>()
    }, |a, l| {
        a.s.settings.data.about = l;
        a.redraw("settings");
    });
}
pub fn about(p: &mut Page) {
    p.group("");
    p.custom("About this computer", |_, _| 128., |a, ui, b| {
        let name = super::user_name();
        super::draw_avatar(a, ui, r(b.cx() - 32., b.y + 16., 64., 64.), &name);
        ui.text(r(b.x, b.y + 88., b.w, 24.), &name, font(16.).semi(), Al::Center);
    });
    p.button("Your picture", "Choose…", |a| super::pictures::ask(a, false, |a, f| a.set("look", "avatar", f.into()))).words("avatar photo user");
    p.group("");
    for (k, v) in p.a.s.settings.data.about.clone() {
        p.text(k, v);
    }
    p.group("");
    p.button("Software Update", "Check…", |a| sys::ipc(a, &["apps", "update"]).map_or((), drop)).words("upgrade packages");
    p.button("Activity Monitor", "Open", |a| sys::ipc(a, &["apps", "monitor"]).map_or((), drop));
}

#[cfg(test)]
mod tests {
    #[test]
    fn hidden_line() {
        let t = "[Desktop Entry]\nName=A\nHidden=true\n[Desktop Action x]\nName=B";
        assert_eq!(super::with_hidden(t, false), "[Desktop Entry]\nHidden=false\nName=A\n[Desktop Action x]\nName=B\n");
    }
}
