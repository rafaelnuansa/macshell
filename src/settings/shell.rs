//! Pages about parts of the shell: menu bar, dock, control center, notifications and so on
use super::Page;
use crate::{ai, app::App, bar, extras, dock, gfx::*, ipc::shell, plugins, stats};
use serde_json::json;
use std::rc::Rc;

/// Name and glyph of a plugin in the bar
fn item_of(all: &[[String; 4]], id: &str) -> (String, String) {
    all.iter().find(|x| x[0] == id).map_or((id.into(), "material:extension".into()), |x| (x[1].clone(), format!("material:{}", x[2])))
}
pub fn bar(p: &mut Page) {
    p.group("Position and shape");
    p.choice("Position", "bar.position", "top", &[("top", "Top"), ("bottom", "Bottom"), ("left", "Left"), ("right", "Right")]).words("place screen edge side vertical");
    p.choice("Style", "bar.style", "full", &[("full", "Full width"), ("floating", "Floating"), ("islands", "Islands"), ("pills", "Pills")]).words("shape rounded");
    let full = p.a.store.str("bar", "style", "full") == "full";
    p.slide("Space around it", "bar.margin", 6., (0., 24., 1.), " px").off(full).words("margin gap");
    p.slide("Corners", "bar.corner", 12., (0., 24., 1.), " px").off(full).words("radius round");
    if bar::side().is_some() {
        p.slide("Bar width", "bar.width", 48., (40., 64., 2.), " px");
    } else {
        p.slide("Bar height", "bar.height", bar::HEIGHT, (26., 48., 2.), " px");
    }
    p.slide("Space between items", "bar.gap", 6., (0., 24., 1.), " px").words("gap");
    p.slide("Icon size", "bar.iconSize", 17., (12., 22., 1.), " px").note("Of the app icons in the bar");

    p.group("Colours");
    p.choice("Bar colour", "bar.color", "theme", &[("theme", "Theme"), ("accent", "Accent"), ("black", "Black")]).words("background");
    p.slide("Bar opacity", "bar.opacity", 43., (0., 100., 5.), "%").words("transparency");
    p.choice("Text colour", "bar.ink", "auto", &[("auto", "Automatic"), ("light", "Light"), ("dark", "Dark")]).words("ink icons");

    p.switch("Line at the edge", "bar.line", false).off(!full).words("border separator");
    p.group("Text and use");
    p.slide("Text size", "bar.textSize", 100., (85., 120., 5.), "%").words("font larger smaller");
    p.choice("Scrolling on the bar", "bar.scroll", "none", &[("none", "Nothing"), ("spaces", "Workspaces"), ("volume", "Volume"), ("brightness", "Brightness")]).words("mouse wheel").note("Where no item takes it");
    screens(p, "bar");

    let all = plugins::all(p.a);
    for (z, title) in bar::ZONES.iter().zip(["Left side", "Middle", "Right side"]) {
        p.group(title);
        let list: Vec<_> = bar::zone(p.a, z).iter().map(|id| { let (n, i) = item_of(&all, id); (id.clone(), n, i) }).collect();
        if list.is_empty() {
            p.text("Nothing here", "");
            continue;
        }
        p.order(title, list, move |a, l| {
            a.set("bar", z, json!(l));
            // Plugins that went
            for n in a.s.plugins.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>() {
                plugins::run(a, &n);
            }
        }).words("menu bar widgets order");
    }
    p.foot("Drag to change the order.");
    p.group("");
    p.link("Add, move or set up plugins", "Plugins", |a| super::go(a, "plugins")).words("items");
    p.button("Bar", "Reset", |a| {
        if let Some(b) = a.store.data["bar"].as_object_mut() {
            b.clear();
        }
        // Saves, and lets the bar follow
        a.set("bar", "position", "top".into());
    }).note("Back to how it was at first, with the plugins it came with").words("default");
}
/// With several screens, a switch for each one
fn screens(p: &mut Page, part: &'static str) {
    let l: Vec<String> = p.a.outs.iter().map(|o| o.name.clone()).collect();
    if l.len() < 2 {
        return;
    }
    for o in l {
        let label = p.a.s.display.list.iter().find(|d| crate::display::name(d) == o).map_or(o.clone(), crate::display::label);
        p.switch_by(format!("Show on {label}"), !bar::hidden_on(p.a, part, &o), move |a, on| {
            let mut off: Vec<String> = a.store.get(part, "off").as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).filter(|x| *x != o).collect();
            if !on {
                off.push(o.clone());
            }
            a.set(part, "off", json!(off));
        }).words("monitor display screen");
    }
}
/// Name, shape, fill, label, colour, icons on all
type Preset = (&'static str, &'static str, &'static str, &'static str, &'static str, bool);
const PRESETS: [Preset; 9] = [
    ("Capsule", "capsule", "soft", "none", "accent", false), ("Numbers", "capsule", "solid", "number", "accent", false), ("Blocks", "square", "solid", "number", "text", false),
    ("Underline", "line", "soft", "number", "accent", false), ("Rainbow", "capsule", "solid", "none", "rainbow", false), ("Rainbow numbers", "plain", "soft", "number", "rainbow", false),
    ("All apps", "square", "soft", "none", "accent", true), ("Roman", "plain", "soft", "roman", "accent", false), ("Outline", "capsule", "outline", "name", "accent", false),
];
pub fn spaces(p: &mut Page) {
    p.group("");
    let now = [("shape", "capsule"), ("fill", "soft"), ("label", "none"), ("color", "accent")].map(|(k, or)| p.a.store.str("spaces", k, or).to_string());
    let all = p.a.store.bool("spaces", "all", false);
    let at = PRESETS.iter().position(|x| [x.1, x.2, x.3, x.4] == [&*now[0], &*now[1], &*now[2], &*now[3]] && x.5 == all);
    p.choice_by("Preset", PRESETS.iter().map(|x| x.0.to_string()).collect(), at, |a, i| {
        let x = PRESETS[i];
        for (k, v) in [("shape", x.1), ("fill", x.2), ("label", x.3), ("color", x.4)] {
            a.set("spaces", k, v.into());
        }
        a.set("spaces", "all", x.5.into());
    }).note("The bar shows it at once").words("style variation");
    p.group("Look");
    p.choice("Shape", "spaces.shape", "capsule", &[("capsule", "Capsule"), ("square", "Square"), ("line", "Underline"), ("block", "Block"), ("plain", "None")]);
    p.choice("Fill", "spaces.fill", "soft", &[("soft", "Soft"), ("solid", "Solid"), ("outline", "Outline")]).off(matches!(now[0].as_str(), "line" | "plain" | "block"));
    p.choice("Label", "spaces.label", "none", &[("none", "None"), ("number", "1 2 3"), ("roman", "I II III"), ("name", "Name")]).words("number text");
    let kind = match now[3].as_str() { "accent" => 0, "text" => 1, "rainbow" => 2, _ => 3 };
    p.choice_by("Colour", ["Accent", "Text", "Rainbow", "Own"].map(String::from).to_vec(), Some(kind), |a, i| a.set("spaces", "color", ["accent", "text", "rainbow", "#ff9f0a"][i].into())).or("spaces.color", "accent".into()).words("color");
    if kind == 3 {
        color(p, "Own colour", &now[3], |a, c| a.set("spaces", "color", c.into()));
    }
    p.slide("Space between", "spaces.gap", 1., (0., 16., 1.), " px").words("gap");
    p.slide("Width of the active one", "spaces.wide", 28., (17., 80., 1.), " px");
    p.switch("Bouncy animation", "spaces.bounce", true).words("motion");
    p.group("Content");
    p.slide("App icons per workspace", "spaces.icons", 3., (0., 8., 1.), "").note("0 shows none");
    p.switch("Icons on all workspaces", "spaces.all", false).note("Not only on the active one");
    p.switch("Show empty workspaces", "spaces.empty", true).words("hide");
    p.group("Use");
    p.switch("Scroll to change workspace", "spaces.wheel", true).words("mouse wheel");
    p.switch("Window list under the pointer", "spaces.card", true).words("hover popup titles");
    p.foot("A right click on a workspace opens the overview.");
}
/// Dots and a field for one colour
pub fn color(p: &mut Page, label: &'static str, now: &str, f: impl Fn(&mut App, String) + Clone + 'static) {
    let l = [0xff453a, 0xff9f0a, 0xffd60a, 0x30d158, 0x2dd4bf, 0x0a84ff, 0x7aa2f7, 0xbf5af2, 0xff375f, 0xffffff];
    let at = crate::skins::hex(now).and_then(|c| l.iter().position(|x| *x == c.to_hex()));
    let g = f.clone();
    p.dots(label, l.map(Col::hex).to_vec(), at, move |a, i| g(a, format!("#{:06x}", l[i]))).words("color");
    p.field(format!("{label}, as a code"), now, "#ff8800", move |a, t| match crate::skins::hex(&t) {
        Some(c) => f(a, format!("#{:06x}", c.to_hex())),
        None => crate::osd::toast(a, "Not a colour", "Write it like #ff8800", true),
    }).words("hex color");
}
pub fn stats(p: &mut Page) {
    let on = bar::items(p.a).iter().any(|i| i == "stats");
    p.group("");
    p.switch_by("Show in the bar", on, |a, on| {
        bar::put(a, "stats", on.then_some("items"));
    }).icon("monitoring").note("Click it for details and the busiest programs");
    p.custom("Preview", |_, _| 58., |a, ui, b| {
        let s = b.inset(10.);
        super::devices::strip(ui, s, 8.);
        let style = a.store.str("stats", "style", "icon").to_string();
        let w = stats::draw(a, ui, &style, 0., 0., false);
        stats::draw(a, ui, &style, s.cx() - w / 2., s.cy(), true);
    });
    p.group("Items");
    let now = stats::shown(p.a);
    let all: Vec<_> = stats::METRICS.iter().filter(|m| stats::there(p.a, m.0)).collect();
    p.order("Order of the values", all_of(&now, &all), |a, l| a.set("stats", "show", json!(l))).words("cpu ram");
    for (id, name, icon, _) in all.into_iter().filter(|m| !now.iter().any(|n| n == m.0)) {
        let mut l = now.clone();
        l.push(id.to_string());
        p.button(*name, "Add", move |a| a.set("stats", "show", json!(l))).icon(icon);
    }
    p.foot("From left to right. Drag to change the order.");
    p.group("Appearance");
    let style = p.a.store.str("stats", "style", "icon").to_string();
    p.choice("Style", "stats.style", "icon", &stats::STYLES).words("icon ring graph label");
    p.switch("Compact", "stats.compact", false).words("small narrow").note("Smaller, with less room between");
    let named = stats::labels(p.a, &style);
    p.switch_by("Show labels", named, |a, on| a.set("stats", "labels", on.into())).reset("stats.labels").words("names cpu ram hide");
    p.switch("Show numbers", "stats.values", true).words("percent values hide");
    p.switch("Show the percent sign", "stats.sign", true).words("hide %");
    p.choice("Colour", "stats.color", "theme", &[("theme", "Automatic"), ("level", "By load"), ("accent", "Accent")]).words("color");
    p.slide("Red from", "stats.warn", 85., (50., 100., 5.), "%").words("warning alert").note("Also for the temperature, in °C");
    p.group("Values");
    p.choice("Memory as", "stats.memory", "percent", &[("percent", "Percentage"), ("used", "Gigabytes")]).words("ram");
    p.choice("Most active by", "stats.top", "cpu", &[("cpu", "Processor"), ("ram", "Memory")]).words("menu programs");
    p.pick("Update every", "stats.every", 3., &[(1., "1 s"), (2., "2 s"), (3., "3 s"), (5., "5 s"), (10., "10 s")]).words("interval refresh").note("Less often saves a little power");
    p.pick("Window updates every", "stats.monitorEvery", 2., &[(1., "1 s"), (2., "2 s"), (5., "5 s")]).words("activity monitor interval");
    p.button("Activity Monitor", "Open", |a| crate::sys::ipc(a, &["apps", "monitor"]).map_or((), drop));
}
pub fn media(p: &mut Page) {
    let on = bar::items(p.a).iter().any(|i| i == "sys:media");
    p.group("");
    p.switch_by("Show in the bar", on, |a, on| bar::put(a, "sys:media", on.then_some("items"))).icon("music_note").note("Click for cover, controls and lyrics, right click to pause, scroll for the next");
    p.switch("Look for lyrics online", "media.lyrics", true).words("words text karaoke").note("Sends title and artist to lrclib.net, only while Now Playing is open");
    p.button("Now Playing", "Open", |a| shell(a, &["media", "toggle"]));
    p.foot("Also opens from Control Center: click the title there. Lyrics that come with the music, or in an .lrc file beside it, are used first.");
}
pub fn ai(p: &mut Page) {
    let on = ai::shown(p.a);
    p.group("");
    p.switch_by("Show in the bar", on, |a, on| bar::put(a, "ai", on.then_some("items"))).icon("smart_toy").note("Click it for all limits");
    p.choice("Style", "ai.style", "numbers", &[("numbers", "Numbers"), ("rings", "Rings"), ("icon", "Icon only")]);
    let names = ai::names(p.a);
    let main = p.a.store.str("ai", "main", "Claude");
    let (at, l) = (names.iter().position(|n| n == main), names.clone());
    p.choice_by("In the bar", names.clone(), at, move |a, i| a.set("ai", "main", l[i].clone().into())).or("ai.main", "Claude".into()).words("provider service").note("Stars in the panel add more beside it");
    p.choice("Icon", "ai.icon", "service", &[("service", "Of the service"), ("robot", "Robot")]).words("logo");
    p.choice("Numbers show", "ai.count", "used", &[("used", "Used"), ("left", "Left")]).words("remaining percent");
    p.pick("Update every", "ai.every", 5., &[(2., "2 min"), (5., "5 min"), (15., "15 min"), (30., "30 min")]).words("interval refresh");
    p.group("Services");
    for name in names {
        let (on, note) = (ai::is_on(p.a, &name), ai::summary(p.a, &name));
        let (n, key) = (name.clone(), ai::MORE.iter().find(|m| m.0 == name).map(|m| m.1));
        p.switch_by(&name, on, move |a, on| ai::set_on(a, &n, on)).note(note).words("provider");
        let Some(key) = key else { continue };
        if key {
            let (n, hint) = (name.clone(), if ai::has_key(p.a, &name) { "Saved; paste to replace" } else { "Paste the key" });
            p.field(format!("API key of {name}"), "", hint, move |a, t| ai::set_key(a, &n, &t)).secret().under().note("In a file only you can read");
        }
        p.button(format!("{name} in this list"), "Remove", move |a| ai::add(a, &name, false)).under();
    }
    p.switch("Tokens and cost of Claude", "ai.costs", true).note("Counted from the logs on this computer, at the prices of the API; a subscription does not bill this");
    p.button("Usage", "Refresh", ai::refresh);
    p.foot("Uses the sign-ins of Claude Code, GitHub (gh) and OpenCode on this computer.");
    p.group("Add a service");
    for (name, key) in ai::MORE {
        if !ai::is_added(p.a, name) {
            p.button(name, "Add", move |a| ai::add(a, name, true)).note(if key { "Balance or limits, with an API key" } else { "Limits, with the sign-in of its command line app" }).words("provider openai chatgpt moonshot");
        }
    }
    p.button("Your own", "Open Folder", |a| {
        let d = ai::own_dir();
        let _ = std::fs::create_dir_all(&d);
        a.niri_spawn(&["xdg-open", &d.to_string_lossy()]);
    }).words("provider custom script plugin").note("Each program there is a service: it prints JSON as described in providers/get-more-usage");
}
fn all_of(now: &[String], all: &[&(&str, &str, &str, &str)]) -> Vec<(String, String, String)> {
    now.iter().filter_map(|n| all.iter().find(|m| m.0 == n)).map(|m| (m.0.into(), m.1.into(), format!("material:{}", m.2))).collect()
}
fn clock(p: &mut Page, title: &str) {
    p.group(title);
    p.switch("24-hour time", "clock.hours24", true).words("clock am pm");
    p.choice("Date", "clock.date", "full", &[("full", "Day and date"), ("day", "Day"), ("none", "Hidden")]).words("clock");
    p.switch("Show seconds", "clock.seconds", false).words("clock").note("The bar is then drawn every second");
    let own = p.a.store.str("clock", "format", "").to_string();
    let shown = if own.is_empty() { "For example %A %H:%M or %d/%m/%Y %T; empty uses the choices above".into() } else { format!("Shows {}", bar::time(&own, None)) };
    p.field("Own format", &own, "%a %-d %b %H:%M", |a, t| a.set("clock", "format", t.trim().into())).reset("clock.format").note(shown).words("clock date custom strftime");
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
        p.pick("Goes away after", "dock.leave", 2.5, &[(0.5, "0.5 s"), (1., "1 s"), (2.5, "2.5 s"), (5., "5 s")]).words("hide delay");
    }
    p.group("Look");
    p.slide("Opacity", "dock.opacity", 45., (0., 100., 5.), "%").words("transparency background").note("0 shows only the icons");
    p.slide("Corners", "dock.corner", 20., (0., 36., 2.), " px").words("radius round");
    p.choice("Mark of open apps", "dock.mark", "dot", &[("dot", "Dot"), ("line", "Line"), ("none", "None")]).words("indicator running");
    p.group("");
    p.switch("Show running apps", "dock.running", true).note("Also those that are not kept in the Dock");
    p.switch("Show the Trash", "dock.trash", true).words("bin");
    p.switch("Names under the pointer", "dock.names", true).words("label tooltip");
    p.switch("Bounce while an app opens", "dock.bounce", true).words("animation launch");
    p.choice("Middle click", "dock.middle", "new", &[("new", "New window"), ("close", "Close all windows")]).words("mouse button");
    screens(p, "dock");
    p.group("Kept in the Dock");
    let pins = dock::pins(p.a);
    let list = pins.iter().map(|k| {
        let icon = match k.as_str() { "launchpad" => "view-app-grid".into(), "settings" => "preferences-system".into(), k => p.a.s.apps.icon(k) };
        (k.clone(), dock::name_of(p.a, k), icon)
    }).collect();
    p.order("Apps in the Dock", list, dock::save_pins).words("pins favourites");
    let mut more: Vec<(String, String)> = [("launchpad", "Launchpad"), ("settings", "Settings")].map(|x| (x.0.to_string(), x.1.to_string())).to_vec();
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
        }).icon(icon);
    }
    p.group("");
    p.button("Control Center", "Open", |a| shell(a, &["controlCenter", "toggle"]));
}

pub fn notifications(p: &mut Page) {
    p.group("");
    p.switch("Focus", "notifications.focus", false).words("do not disturb silence").note("Banners stay hidden; everything still lands in Notification Center");
    p.switch("Hide previews", "notifications.hidePreviews", false).words("privacy").note("Show the text of a banner only under the pointer");
    p.switch("Urgent ones come through Focus", "notifications.urgent", true).words("critical");
    p.switch("Sound", "notifications.sound", false).words("audio alert").note("With each banner");
    p.pick("Keep in Notification Center", "notifications.history", 100., &[(25., "25"), (50., "50"), (100., "100"), (200., "200")]).words("history");
    p.group("Focus schedule");
    p.switch("Turn on by itself", "notifications.schedule", false).words("focus schedule night do not disturb").then(super::minute);
    if p.a.store.bool("notifications", "schedule", false) {
        let hours: Vec<(f64, String)> = (0..24).map(|h| (h as f64 * 60., format!("{h}:00"))).collect();
        let hours: Vec<(f64, &str)> = hours.iter().map(|h| (h.0, h.1.as_str())).collect();
        p.pick("Focus from", "notifications.from", 1320., &hours).then(super::minute);
        p.pick("Focus until", "notifications.to", 420., &hours).then(super::minute);
    }
    p.group("Banners");
    p.pick("Show for", "notifications.seconds", 5., &[(3., "3 s"), (5., "5 s"), (10., "10 s"), (20., "20 s")]).words("time timeout").note("Unless the app asks for another time");
    p.choice("Position", "notifications.position", "right", &[("left", "Left"), ("center", "Centre"), ("right", "Right")]);
    p.group("Volume and brightness display");
    p.switch("Show it", "osd.show", true).words("osd overlay volume brightness").note("When a key changes the volume, brightness or a switch");
    p.choice("Place on the screen", "osd.position", "top", &[("top", "Top"), ("center", "Middle"), ("bottom", "Bottom")]).words("osd position");
    p.pick("Stays for", "osd.seconds", 1.4, &[(0.8, "0.8 s"), (1.4, "1.4 s"), (2.5, "2.5 s"), (4., "4 s")]).words("osd time");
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
    p.slide("Width", "spotlight.width", 680., (520., 960., 20.), " px");
    p.switch("List the apps at once", "spotlight.list", false).note("Before anything is typed, as Walker does").words("omarchy launcher");
    p.pick("Apps in the results", "spotlight.apps", 6., &[(3., "3"), (6., "6"), (9., "9"), (12., "12")]);
    p.group("Search in");
    let off: Vec<String> = p.a.store.get("spotlight", "off").as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
    for (id, icon) in [("Calculator", "calculate"), ("Actions", "bolt"), ("Settings", "settings"), ("Folders", "folder"), ("Files", "description"), ("Web", "travel_explore")] {
        let l = off.clone();
        p.switch_by(id, !off.iter().any(|o| o == id), move |a, on| {
            let mut l = l.clone();
            l.retain(|o| o != id);
            if !on {
                l.push(id.into());
            }
            a.set("spotlight", "off", json!(l));
        }).icon(icon).words("spotlight results");
    }
    p.group("App switcher");
    p.slide("Icon cells", "switcher.size", 116., (56., 160., 4.), " px").words("alt tab size").note("Smaller when there are many apps");
    p.switch("Name of the app", "switcher.names", true).words("alt tab label");
    p.switch("Only this workspace", "switcher.here", false).words("alt tab windows");
    p.pick("Appears after", "switcher.delay", 110., &[(0., "At once"), (110., "0.1 s"), (250., "0.25 s"), (500., "0.5 s")]).words("alt tab delay").note("A quicker Alt+Tab switches without showing it");
    p.group("Clipboard");
    p.switch("Clipboard history", "clipboard.history", true).note("Keeps what you copy, so Spotlight can bring it back");
    p.pick("Remember", "clipboard.max", 200., &[(50., "50 items"), (100., "100 items"), (200., "200 items"), (500., "500 items"), (1000., "1000 items")]).words("clipboard history length");
    p.button("Everything copied so far", "Forget", crate::clip::wipe).words("clipboard clear wipe delete");
}

pub fn weather(p: &mut Page) {
    p.group("Weather");
    let city = p.a.store.str("weather", "city", "").to_string();
    p.field("City", &city, "From your time zone", |a, t| {
        crate::weather::set_place(a, &t);
    }).undo(!city.is_empty(), |a| crate::weather::set_place(a, "")).words("place location");
    let f = p.a.store.bool("weather", "fahrenheit", false);
    p.choice_by("Temperature", vec!["°C".into(), "°F".into()], Some(f as usize), |a, i| a.set("weather", "fahrenheit", (i == 1).into())).or("weather.fahrenheit", false.into()).words("celsius fahrenheit");
    clock(p, "Clock");
    super::system::zone(p);
}

/// The page with more settings of a plugin
fn page_of(id: &str) -> Option<&'static str> {
    Some(match id {
        "stats" => "stats",
        "spaces" => "spaces",
        "ai" => "ai",
        "battery" => "battery",
        "control" => "control",
        "clock" | "sys:weather" => "weather",
        "sys:volume" | "sys:mic" => "sound",
        "sys:brightness" | "sys:night" => "display",
        "sys:wifi" => "wifi",
        "sys:bluetooth" => "bluetooth",
        "sys:focus" => "notifications",
        "sys:dark" => "appearance",
        "sys:search" | "sys:clipboard" => "spotlight",
        _ => return None,
    })
}
/// What an unfolded plugin shows below itself
fn options(p: &mut Page, id: &str) {
    let zone = bar::ZONES.iter().position(|z| bar::zone(p.a, z).iter().any(|i| i == id));
    let i = id.to_string();
    p.choice_by("Place", ["Left", "Middle", "Right"].map(String::from).to_vec(), zone, move |a, n| plugins::place(a, &i, Some(bar::ZONES[n]))).words("position").under();
    match id {
        "logo" => drop(p.choice("Icon", "bar.logo", "logo", &[("logo", "Logo"), ("apps", "Grid"), ("menu", "Lines"), ("search", "Search"), ("power", "Power")]).under()),
        "menus" => drop(p.choice("Show", "bar.menus", "all", &[("all", "Name and menus"), ("name", "Name only"), ("none", "Nothing")]).under()),
        "sys:title" => {
            p.choice("Text", "extras.title", "title", &[("title", "Title"), ("app", "App"), ("both", "App – Title"), ("lines", "Two lines")]).under();
            p.choice("Style", "extras.titleLook", "plain", &[("plain", "Plain"), ("bold", "Bold"), ("capsule", "Capsule"), ("outline", "Outline"), ("underline", "Underline")]).under();
            p.switch("App icon", "extras.titleIcon", false).under();
            let or = p.a.store.num("extras", "width", 200.) as f32;
            p.slide("Longest title", "extras.titleWidth", or, (60., 600., 20.), " px").under();
        }
        _ => {}
    }
    if let Some(x) = id.strip_prefix("sys:").filter(|x| extras::has_text(x)) {
        let x = x.to_string();
        let hidden: Vec<String> = p.a.store.get("extras", "icons").as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
        p.switch_by("Show text", !hidden.contains(&x), move |a, text| {
            let mut l = hidden.clone();
            l.retain(|i| *i != x);
            if !text {
                l.push(x.clone());
            }
            a.set("extras", "icons", json!(l));
        }).under();
    }
    if let Some(n) = id.strip_prefix("plugin:").map(String::from) {
        let running = p.a.s.plugins.list.iter().any(|x| x.name == n && x.running);
        p.button("Output", if running { "Running…" } else { "Refresh" }, move |a| plugins::run(a, &n)).off(zone.is_none()).under();
    }
    if let Some(to) = page_of(id).filter(|id| super::def(id).is_some_and(|d| super::visible(p.a, d))) {
        p.link("More settings", super::def(to).map_or("", |d| d.name), move |a| super::go(a, to)).under();
    }
}
/// A switch that unfolds its options
fn plugin(p: &mut Page, id: &str, name: &str, glyph: &str, note: String) {
    let on = bar::items(p.a).iter().any(|i| i == id);
    let open = p.a.s.settings.open == id;
    let (i, j) = (id.to_string(), id.to_string());
    p.switch_by(name, on, move |a, on| plugins::place(a, &i, on.then(|| plugins::home(&i))))
        .note(note).icon(glyph).words(if id == "sys:title" { "bar widget active style variation capsule outline underline" } else { "bar widget" })
        .unfold(open, move |a| a.s.settings.open = if open { String::new() } else { j.clone() });
    if open {
        options(p, id);
    }
}
pub fn plugins(p: &mut Page) {
    let all = plugins::all(p.a);
    let count = |s: &str| all.iter().filter(|x| x[0].starts_with(s)).count();
    let (own, extra) = (count("plugin:"), count("sys:"));
    for (i, [id, name, glyph, about]) in all.iter().enumerate().take(all.len() - own) {
        if i == 0 {
            p.group("Basics");
        } else if i == all.len() - own - extra {
            p.foot("Everything in the bar is a plugin. Click one for its place and options; the order is on the Bar page.");
            p.group("More");
        }
        plugin(p, id, name, glyph, about.clone());
    }
    p.slide("Longest text", "extras.width", 200., (60., 500., 20.), " px").words("width").note("Of plugins with text, such as Now Playing");
    p.foot("Updates asks the package servers and Weather a weather service; the others only look at this computer.");
    p.group("Your own");
    for x in p.a.s.plugins.list.clone() {
        let every = match x.every { 0 => "once".into(), s if s % 3600 == 0 => format!("every {} h", s / 3600), s if s % 60 == 0 => format!("every {} min", s / 60), s => format!("every {s} s") };
        let by = if x.author.is_empty() { String::new() } else { format!(" by {}", x.author) };
        let mut note = format!("{}{}, runs {every}{by}", if x.about.is_empty() { String::new() } else { format!("{}\n", x.about) }, x.name);
        if plugins::is_on(p.a, &x.name) && !x.error.is_empty() {
            note += &format!("\nProblem: {}", x.error);
        }
        plugin(p, &format!("plugin:{}", x.name), &x.title, "extension", note);
    }
    let shown = plugins::folder().to_string_lossy().replacen(&crate::sys::home(), "~", 1);
    p.buttons("Plugin folder", vec![
        ("Add Examples", false, Rc::new(|a, _| plugins::add_examples(a))),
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
    p.foot("Programs called NAME.INTERVAL.EXT, such as network.5s.sh, made for xbar or SwiftBar work here. A plugin can do everything you can do, so switch on only those you trust. None runs before you switch it on.");
}
