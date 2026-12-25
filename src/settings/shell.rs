//! Pages about parts of the shell: menu bar, dock, control center, notifications and so on
use super::Page;
use crate::{app::App, bar, dock, gfx::*, ipc::shell, plugins};
use serde_json::json;
use std::rc::Rc;

/// Name and glyph of an item of the bar
fn item_of(a: &App, id: &str) -> (String, String) {
    if let Some(p) = id.strip_prefix("plugin:") {
        let title = a.s.plugins.list.iter().find(|x| x.name == p).map_or(p, |x| &x.title);
        return (format!("{title} (plugin)"), "material:extension".into());
    }
    let icon = match id { "spaces" => "select_window", "tray" => "apps", "ai" => "auto_awesome", "battery" => "battery_full", "control" => "toggle_on", "clock" => "schedule", _ => "extension" };
    (bar::ITEMS.iter().find(|i| i.0 == id).map_or(id, |i| i.1).into(), format!("material:{icon}"))
}
pub fn bar(p: &mut Page) {
    let on = bar::items(p.a);
    p.group("Items");
    let list = on.iter().map(|id| { let (n, i) = item_of(p.a, id); (id.clone(), n, i) }).collect();
    p.order("Order of the items", list, |a, l| {
        a.set("bar", "items", json!(l));
        // Plugins that came or went
        for n in a.s.plugins.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>() {
            plugins::run(a, &n);
        }
    }).words("menu bar widgets");
    for (id, name) in bar::ITEMS.iter().filter(|i| !on.iter().any(|o| o == i.0)) {
        let on = on.clone();
        p.button(*name, "Add", move |a| {
            let mut l = on.clone();
            l.push(id.to_string());
            a.set("bar", "items", json!(l));
        });
    }
    p.foot("From left to right, on the right side of the bar. Drag to change the order. More items come from plugins.");

    p.group("Appearance");
    p.slide("Bar height", "bar.height", bar::HEIGHT, (26., 44., 2.), " px");
    p.slide("Bar opacity", "bar.opacity", 43., (0., 100., 5.), "%").words("transparency");
    p.slide("Icon size", "bar.iconSize", 17., (12., 22., 1.), " px").note("Of the app icons in the bar");
    p.choice("App menus", "bar.menus", "all", &[("all", "All"), ("name", "App name only"), ("none", "Hidden")]).words("file edit view");

    clock(p, "Clock");
    p.group("Workspaces");
    p.slide("App icons per workspace", "spaces.icons", 3., (0., 8., 1.), "").note("On the active workspace; 0 shows a dot");
    p.group("Other items");
    p.switch("AI usage", "ai.show", true);
    p.link("Battery style", "", |a| super::go(a, "battery"));
    p.link("Plugins", "", |a| super::go(a, "plugins"));
}
fn clock(p: &mut Page, title: &str) {
    p.group(title);
    p.switch("24-hour time", "clock.hours24", true).words("clock am pm");
    p.choice("Date", "clock.date", "full", &[("full", "Day and date"), ("day", "Day"), ("none", "Hidden")]).words("clock");
    p.switch("Show seconds", "clock.seconds", false).words("clock").note("The bar is then drawn every second");
}

pub fn dock(p: &mut Page) {
    p.group("");
    p.slide("Icon size", "dock.iconSize", 50., (32., 72., 2.), " px");
    p.switch("Magnification", "dock.magnify", true);
    let grows = p.a.store.bool("dock", "magnify", true);
    p.slide("How much", "dock.zoom", 1.6, (1.1, 2., 0.1), "×").off(!grows).words("magnification zoom");
    p.group("");
    let mode = p.a.store.str("dock", "show", "covered").to_string();
    p.choice("Show the Dock", "dock.show", "covered", &[("covered", "When not covered"), ("always", "Always"), ("hidden", "Hidden")]).words("autohide hide automatically");
    if mode != "always" {
        p.switch("Show at the screen edge", "dock.edge", mode == "hidden").words("autohide").note("Push the pointer against the bottom of the screen");
    }
    p.switch("Show running apps", "dock.running", true).note("Also those that are not kept in the Dock");
    p.group("Kept in the Dock");
    let pins = dock::pins(p.a);
    let list = pins.iter().map(|k| {
        let icon = match k.as_str() { "launchpad" => "view-app-grid".into(), "settings" => "preferences-system".into(), k => p.a.s.apps.icon(k) };
        (k.clone(), dock::name_of(p.a, k), icon)
    }).collect();
    p.order("Apps in the Dock", list, dock::save_pins).words("pins favourites");
    let mut more: Vec<(String, String)> = [("launchpad", "Launchpad"), ("settings", "System Settings")].map(|x| (x.0.to_string(), x.1.to_string())).to_vec();
    more.extend(p.a.s.apps.list.iter().filter(|e| !e.hidden).map(|e| (e.id.clone(), e.name.clone())));
    more.retain(|m| !pins.contains(&m.0));
    p.choice_by("Add an app", more.iter().map(|m| m.1.clone()).collect(), None, move |a, i| {
        let mut l = pins.clone();
        l.push(more[i].0.clone());
        dock::save_pins(a, l);
    });
}

/// `control.tiles`: ids of the tiles to show, for control.rs to honour
const TILES: [(&str, &str, &str); 11] = [
    ("wifi", "Wi-Fi", "wifi"), ("bluetooth", "Bluetooth", "bluetooth"), ("power", "Power Mode", "bolt"), ("focus", "Focus", "bedtime"), ("dark", "Dark Mode", "contrast"), ("night", "Night Shift", "wb_twilight"),
    ("display", "Display", "light_mode"), ("sound", "Sound", "volume_up"), ("media", "Now Playing", "music_note"), ("awake", "Keep Awake", "coffee"), ("screenshot", "Screenshot", "screenshot_region"),
];
pub fn control(p: &mut Page) {
    let on: Vec<String> = match p.a.store.get("control", "tiles").as_array() {
        Some(l) => l.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        None => TILES.iter().map(|t| t.0.into()).collect(),
    };
    p.group("Controls");
    for (id, name, icon) in TILES {
        let l = on.clone();
        p.switch_by(name, on.iter().any(|o| o == id), move |a, on| {
            let l: Vec<&str> = TILES.iter().map(|t| t.0).filter(|t| if *t == id { on } else { l.iter().any(|o| o == t) }).collect();
            a.set("control", "tiles", json!(l));
        }).icon(icon, Col::hex(0x8e8e93));
    }
    p.group("");
    p.button("Control Center", "Open", |a| shell(a, &["controlCenter", "toggle"]));
}

pub fn notifications(p: &mut Page) {
    p.group("");
    p.switch("Focus", "notifications.focus", false).words("do not disturb silence").note("Banners stay hidden; everything still lands in Notification Center");
    p.switch("Hide previews", "notifications.hidePreviews", false).words("privacy").note("Show the text of a banner only under the pointer");
    p.group("Banners");
    p.pick("Show for", "notifications.seconds", 5., &[(3., "3 s"), (5., "5 s"), (10., "10 s"), (20., "20 s")]).words("time timeout").note("Unless the app asks for another time");
    p.choice("Position", "notifications.position", "right", &[("left", "Left"), ("center", "Centre"), ("right", "Right")]);
    p.group("Apps");
    let muted: Vec<String> = p.a.store.get("notifications", "muted").as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
    let set = |a: &mut App, l: Vec<String>| a.set("notifications", "muted", json!(l));
    for m in &muted {
        let l: Vec<String> = muted.iter().filter(|x| *x != m).cloned().collect();
        let name = p.a.s.apps.lookup(m).map_or(m.clone(), |e| e.name.clone());
        p.button(name, "Allow", move |a| set(a, l.clone())).note("Shows no banners");
    }
    let l: Vec<(String, String)> = p.a.s.apps.list.iter().filter(|e| !e.hidden && !muted.contains(&e.id)).map(|e| (e.id.clone(), e.name.clone())).collect();
    p.choice_by("Mute an app", l.iter().map(|e| e.1.clone()).collect(), None, move |a, i| {
        let mut m = muted.clone();
        m.push(l[i].0.clone());
        set(a, m);
    });
}

pub fn spotlight(p: &mut Page) {
    p.group("");
    p.slide("Distance from the top", "spotlight.topPercent", 22., (5., 50., 1.), "%").words("position");
    const SITES: [(&str, &str); 5] = [("https://www.google.com/search?q=%s", "Google"), ("https://duckduckgo.com/?q=%s", "DuckDuckGo"), ("https://www.bing.com/search?q=%s", "Bing"), ("https://search.brave.com/search?q=%s", "Brave"), ("https://www.startpage.com/sp/search?query=%s", "Startpage")];
    p.choice("Web search", "spotlight.webSearchUrl", SITES[0].0, &SITES).words("google engine");
    p.group("Clipboard");
    p.switch("Clipboard history", "clipboard.history", true).note("Keeps what you copy, so Spotlight can bring it back");
}

pub fn weather(p: &mut Page) {
    p.group("Weather");
    let city = p.a.store.str("weather", "city", "").to_string();
    p.field("City", &city, "From your time zone", |a, t| {
        // Coordinator: `crate::weather::set_place(a, t.trim())` once weather.rs has it
        a.set("weather", "city", t.trim().into());
    }).words("place location");
    let f = p.a.store.bool("weather", "fahrenheit", false);
    p.choice_by("Temperature", vec!["°C".into(), "°F".into()], Some(f as usize), |a, i| a.set("weather", "fahrenheit", (i == 1).into())).words("celsius fahrenheit");
    clock(p, "Clock");
}

pub fn plugins(p: &mut Page) {
    p.group("");
    let folder = plugins::folder();
    let shown = folder.to_string_lossy().replacen(&crate::sys::home(), "~", 1);
    p.buttons("Plugin folder", vec![
        ("Open", false, Rc::new(|a, _| {
            let d = plugins::folder();
            let _ = std::fs::create_dir_all(&d);
            crate::sys::open_path(a, &d.to_string_lossy());
        })),
        ("Reload", false, Rc::new(|a, _| {
            plugins::scan(a);
            for n in a.s.plugins.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>() {
                plugins::run(a, &n);
            }
        })),
    ]).note(shown);
    p.foot("Programs called NAME.INTERVAL.EXT, such as cpu.5s.sh, made for xbar or SwiftBar work here. A plugin can do everything you can do, so switch on only those you trust. None runs before you switch it on.");
    let list = p.a.s.plugins.list.clone();
    p.group("Plugins");
    for x in &list {
        let (name, on) = (x.name.clone(), plugins::is_on(p.a, &x.name));
        let every = match x.every { 0 => "once".into(), s if s % 3600 == 0 => format!("every {} h", s / 3600), s if s % 60 == 0 => format!("every {} min", s / 60), s => format!("every {s} s") };
        let by = if x.author.is_empty() { String::new() } else { format!(" by {}", x.author) };
        let mut note = format!("{}{}, runs {every}{by}", if x.about.is_empty() { String::new() } else { format!("{}\n", x.about) }, x.name);
        if on && !x.error.is_empty() {
            note += &format!("\nProblem: {}", x.error);
        }
        p.switch_by(&x.title, on, move |a, on| plugins::set_on(a, &name, on)).note(note).icon("extension", Col::hex(0xff9f0a));
        if on {
            let n = x.name.clone();
            p.button(format!("Run {} now", x.title), if x.running { "Running…" } else { "Refresh" }, move |a| plugins::run(a, &n));
        }
    }
    p.button(if list.is_empty() { "No plugins yet" } else { "Examples" }, "Add Examples", plugins::add_examples).note("CPU and memory, network speed, uptime");
}
