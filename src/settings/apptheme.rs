//! App Themes: how other apps look
use super::Page;
use crate::{app::App, apptheme::{UI, WM, put, self}};

pub fn load(a: &mut App, on: bool) {
    super::look::load_themes(a, on);
    if on {
        a.bg(|| {
            let mut cursors: Vec<String> = crate::icons::dirs().iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().filter(|e| e.path().join("cursors").is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            cursors.sort_by_key(|n| n.to_lowercase());
            cursors.dedup();
            (apptheme::read(), apptheme::themes(), cursors, apptheme::changed())
        }, |a, v| {
            let d = &mut a.s.settings.data;
            (d.gtk, d.gtk_themes, d.cursors, d.gtk_own) = v;
            a.redraw("settings");
        });
    }
}
fn now(p: &Page, k: &str) -> String {
    p.a.s.settings.data.gtk.get(k).cloned().unwrap_or_default()
}
fn own(p: &Page, k: &str) -> bool {
    p.a.s.settings.data.gtk_own.iter().any(|x| x == k)
}
fn flag(p: &mut Page, label: &str, key: &'static str, note: &str) {
    let (on, own) = (now(p, key) == "true", own(p, key));
    p.switch_by(label, on, move |a, on| put(a, UI, key, if on { "true" } else { "false" })).undo(own, move |a| apptheme::unset(a, UI, key)).note(note);
}
/// "Inter Bold 11": the name and the size
fn split(font: &str) -> (&str, f32) {
    font.rsplit_once(' ').and_then(|(n, s)| Some((n, s.parse().ok()?))).unwrap_or((font, 11.))
}
pub fn is_mono(name: &str) -> bool {
    ["mono", "code", "hack", "meslo", "courier", "consol", "menlo", "fantasque"].iter().any(|k| name.to_lowercase().contains(k))
}
fn font(p: &mut Page, label: &'static str, key: &'static str, mono: bool) {
    let value = now(p, key);
    let (name, size) = split(&value);
    let mut names: Vec<String> = p.a.s.settings.data.fonts.iter().map(|f| f.0.clone()).filter(|n| !mono || is_mono(n)).collect();
    names.dedup();
    if !names.iter().any(|n| n == name) {
        names.insert(0, name.to_string());
    }
    let (at, l, own) = (names.iter().position(|n| n == name), names.clone(), own(p, key));
    p.choice_by(label, names, at, move |a, i| put(a, UI, key, &format!("{} {size}", l[i]))).undo(own, move |a| apptheme::unset(a, UI, key)).words("font typeface");
    let (name, plain) = (name.to_string(), format!("{name} 11"));
    p.slide_by(&format!("{label} size"), size, (7., 20., 1.), " pt", move |a, v| put(a, UI, key, &format!("{name} {v}"))).undo(size != 11., move |a| put(a, UI, key, &plain)).late().words("font text");
}

/// The two switches that make apps go along; on the Appearance page too
pub fn follow(p: &mut Page) {
    p.switch("Apps follow the style", "apps.style", true).then(apptheme::restyle).words("title bar titlebar window buttons gtk libadwaita close minimize").note("Title bars, their buttons, font and accent. Open apps change fully when started again");
    p.switch("Apps use the colours of the theme", "apps.colors", false).then(|a| {
        let on = a.store.bool("apps", "colors", false);
        apptheme::set(a, on);
    }).words("gtk libadwaita alacritty terminal omarchy").note("GTK apps and Alacritty; open GTK apps follow when started again");
}
pub fn page(p: &mut Page) {
    p.group("Like macshell");
    follow(p);
    p.foot("Adds a line to gtk.css and alacritty.toml. Switching these off takes it out again.");
    p.group("Title bars");
    let off = !p.a.store.bool("apps", "style", true);
    p.choice("Look of title bars", "apps.titles", "style", &crate::titles::TITLES).off(off).then(apptheme::restyle).words("titlebar window buttons traffic lights close minimize maximize").note("Of GTK apps");
    if !p.a.s.settings.data.gtk.is_empty() {
        let v = now(p, "button-layout");
        let l = ["close,minimize,maximize:", ":minimize,maximize,close", ":close", ":"];
        let set = own(p, "button-layout");
        p.choice_by("Buttons", ["Left", "Right", "Only close", "None"].map(String::from).to_vec(), l.iter().position(|x| *x == v || format!("{x}appmenu") == v), move |a, i| put(a, WM, "button-layout", l[i])).undo(set, |a| apptheme::unset(a, WM, "button-layout")).words("close minimize maximize titlebar");
        let acts = [("toggle-maximize", "Fill"), ("minimize", "Put away"), ("none", "Nothing")];
        for (label, key) in [("Double click", "action-double-click-titlebar"), ("Middle click", "action-middle-click-titlebar")] {
            let (v, own) = (now(p, key), own(p, key));
            p.choice_by(label, acts.map(|x| x.1.to_string()).to_vec(), acts.iter().position(|x| x.0 == v), move |a, i| put(a, WM, key, acts[i].0)).undo(own, move |a| apptheme::unset(a, WM, key)).words("title bar titlebar maximize minimize");
        }
        p.foot("Another style brings its own buttons.");
    }
    p.group("Discord");
    let there = apptheme::has_discord();
    let on = p.a.store.bool("apps", "discord", false);
    p.switch("Discord uses the colours of the theme", "apps.discord", false).off(!there && !on).then(|a| {
        let on = a.store.bool("apps", "discord", false);
        apptheme::set_discord(a, on);
    }).words("vesktop vencord equibop betterdiscord chat").note(if there { "Also when you change the theme or go from light to dark" } else { "Needs Vesktop: Discord itself takes no themes" });
    if there {
        p.foot("If it does not show, start Discord again once. In BetterDiscord, switch the theme \"macshell\" on yourself.");
    } else {
        if crate::apps::on_path("paru") {
            p.button("Vesktop", "Install…", |a| a.niri_spawn(&["alacritty", "-e", "paru", "-S", "vesktop-bin"])).note("Opens a terminal that asks before it installs").words("discord");
        }
        p.foot("Vesktop is Discord with the add-on Vencord, made by others. Discord's terms do not allow changed programs; accounts are rarely blocked for it, but it is your choice. Start it once, then come back here.");
    }
    if p.a.s.settings.data.gtk.is_empty() {
        return;
    }
    p.group("Theme");
    let list = p.a.s.settings.data.gtk_themes.clone();
    let gtk = now(p, "gtk-theme");
    let at = list.iter().position(|t| *t == gtk || gtk.strip_suffix("-dark") == Some(t));
    let set = own(p, "gtk-theme");
    p.choice_by("GTK theme", list.clone(), at, move |a, i| {
        a.set("apps", "gtk", list[i].clone().into());
        let light = a.theme.light;
        apptheme::follow(a, light);
    }).undo(set, |a| { a.set("apps", "gtk", serde_json::Value::Null); apptheme::unset(a, UI, "gtk-theme") }).words("gtk3 adwaita").note("Its dark variant follows dark mode");
    let themes = p.a.s.settings.data.themes.clone();
    if !themes.is_empty() {
        let own = p.a.store.get("look", "icons").as_str().map(String::from);
        let at = own.map_or(Some(0), |n| themes.iter().position(|t| *t == n).map(|i| i + 1));
        let mut names = vec!["Follows light and dark".to_string()];
        names.extend(themes.iter().cloned());
        p.choice_by("Icon theme", names, at, move |a, i| {
            let own = i.checked_sub(1).map(|i| themes[i].clone());
            apptheme::set_icons(a, own);
        }).note("macshell uses it too").words("icons");
    }
    let (list, cur) = (p.a.s.settings.data.cursors.clone(), now(p, "cursor-theme"));
    let at = list.iter().position(|t| *t == cur);
    let set = own(p, "cursor-theme");
    p.choice_by("Pointer", list.clone(), at, move |a, i| {
        put(a, UI, "cursor-theme", &list[i]);
        a.set("windows", "cursor", list[i].clone().into());
        super::system::write_windows(a);
    }).undo(set, |a| {
        a.set("windows", "cursor", serde_json::Value::Null);
        super::system::write_windows(a);
        apptheme::unset(a, UI, "cursor-theme");
    }).words("cursor theme mouse").note("Its size is on the Mouse & Touchpad page");

    p.group("Text");
    font(p, "App font", "font-name", false);
    font(p, "Document font", "document-font-name", false);
    font(p, "Monospace font", "monospace-font-name", true);
    let scale = now(p, "text-scaling-factor").parse::<f32>().unwrap_or(1.);
    p.slide_by("Text size", (scale * 100.).round(), (75., 200., 5.), "%", |a, v| put(a, UI, "text-scaling-factor", &format!("{:.2}", v / 100.))).undo(scale != 1., |a| apptheme::unset(a, UI, "text-scaling-factor")).late().words("scale larger font");
    for (label, key, ids, names) in [
        ("Smoothing", "font-antialiasing", ["none", "grayscale", "rgba"], ["None", "Greyscale", "Subpixel"]),
        ("Sharpness", "font-hinting", ["none", "slight", "full"], ["None", "Slight", "Full"]),
    ] {
        let (v, own) = (now(p, key), own(p, key));
        p.choice_by(label, names.map(String::from).to_vec(), ids.iter().position(|x| *x == v), move |a, i| put(a, UI, key, ids[i])).undo(own, move |a| apptheme::unset(a, UI, key)).words("font antialiasing hinting");
    }

    p.group("Behaviour");
    flag(p, "Animations", "enable-animations", "");
    flag(p, "Hide scrollbars until used", "overlay-scrolling", "");
    flag(p, "Middle click pastes", "gtk-enable-primary-paste", "What was selected last");
    flag(p, "Blinking text cursor", "cursor-blink", "");
    p.foot("Qt apps follow these while QT_QPA_PLATFORMTHEME is gtk3.");
}
