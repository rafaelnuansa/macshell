//! Pages about parts of the shell: menu bar, dock, control center, notifications and so on
use super::Page;
use crate::{ai, app::App, bar, chibi, desktop as desk, extras, dock, doll, gfx::*, ipc::shell, plugins, stats, ui::Ui};
use serde_json::json;
use std::rc::Rc;

/// Name and glyph of a plugin in the bar
fn item_of(all: &[[String; 4]], id: &str) -> (String, String) {
    all.iter().find(|x| x[0] == id).map_or((id.into(), "material:extension".into()), |x| (x[1].clone(), format!("material:{}", x[2])))
}
/// Name, style, margin, corner, opacity, colour, edge
type Variation = (&'static str, &'static str, u32, u32, u32, &'static str, &'static str);
const VARIATIONS: [Variation; 12] = [
    ("Glass", "full", 6, 12, 43, "theme", "theme"), ("Clear", "full", 6, 12, 0, "theme", "theme"), ("Solid", "full", 6, 12, 100, "theme", "theme"), ("Black", "full", 6, 12, 100, "black", "theme"),
    ("Accent", "full", 6, 12, 100, "accent", "theme"), ("Round corners", "hug", 6, 12, 100, "theme", "theme"), ("Floating", "floating", 6, 12, 70, "theme", "theme"), ("Compact", "compact", 6, 17, 85, "theme", "theme"),
    ("Islands", "islands", 6, 17, 85, "theme", "theme"), ("Pills", "pills", 6, 17, 85, "theme", "theme"), ("Outline", "islands", 6, 10, 25, "theme", "accent"), ("Notch", "notch", 0, 12, 0, "theme", "theme"),
];
/// A small screen with that bar
fn draw_variation(ui: &mut Ui, b: R, v: &Variation) {
    let th = ui.th;
    ui.c.gradient(b, 8., th.primary.mix(th.base, 0.45), th.primary.mix(th.base, 0.8));
    let bg = match v.5 { "black" => Col::BLACK, "accent" => th.primary, _ => th.base }.a(v.4 as f32 / 100.);
    let ink = match v.5 { "black" => Col::WHITE, "accent" => th.on, _ => th.ink };
    let m = if matches!(v.1, "full" | "hug" | "notch") { 0. } else { 5. };
    let (y, h, w) = (b.y + m, 11., b.w);
    let edge = |ui: &mut Ui, b: R| {
        ui.c.rect(b, 5.5, bg);
        if v.6 == "accent" { ui.c.border(b, 5.5, 1.2, th.primary) }
    };
    let (l, c, e) = (r(b.x + m + 3., y, 24., h), r(b.cx() - 13., y, 26., h), r(b.right() - m - 33., y, 30., h));
    match v.1 {
        "floating" => edge(ui, r(b.x + m, y, w - 2. * m, h)),
        "compact" => edge(ui, r(b.x + 14., y, w - 28., h)),
        "islands" => [l, c, e].into_iter().for_each(|b| edge(ui, b)),
        "pills" => for i in 0..6 { edge(ui, r(b.x + m + 1. + i as f32 * (w - 2. * m) / 6., y, 12., h)) },
        "notch" => ui.c.rect(r(c.x - 6., b.y, c.w + 12., h + 1.), 4., Col::BLACK),
        _ => ui.c.rect(r(b.x, b.y, w, h), 0., bg),
    }
    if v.1 == "hug" {
        for x in [b.x, b.right() - 6.] {
            ui.c.rect(r(x, b.y + h, 6., 3.), 0., bg);
        }
    }
    let inset = if v.1 == "compact" { 14. } else { 0. };
    for (x, w) in [(l.x + 5. + inset, 12.), (c.x + 6., 14.), (e.x + 10. - inset, 14.)] {
        ui.c.rect(r(x, y + h / 2. - 1., w, 2.), 1., if v.1 == "notch" && w == 14. && x < e.x { Col::WHITE } else { ink });
    }
}
const TINTS: [(&str, &str); 3] = [("text", "White or black"), ("color", "Colourful"), ("accent", "Accent")];
/// Which icons the bar has, their colour, and another one for any plugin
pub fn icons(p: &mut Page) {
    p.group("System icons");
    p.choice("Look", "look.glyphs", "theme", &[("theme", "Style"), ("outline", "Outline"), ("filled", "Filled"), ("nerd", "Nerd Font")]).words("glyph omarchy symbols").note("Everywhere in macshell");
    p.choice("Colour in the bar", "look.glyphColor", "text", &TINTS).words("white accent colourful");
    p.group("Your own");
    let all = plugins::all(p.a);
    let list: Vec<(String, String)> = all.iter().filter(|x| bar::has_glyph(&x[0])).map(|x| (x[0].clone(), x[1].clone())).collect();
    let id = Some(p.a.s.settings.icon_of.clone()).filter(|i| !i.is_empty()).unwrap_or("logo".into());
    let ids: Vec<String> = list.iter().map(|x| x.0.clone()).collect();
    p.choice_by("Icon of", list.iter().map(|x| x.1.clone()).collect(), ids.iter().position(|x| *x == id), move |a, i| a.s.settings.icon_of = ids[i].clone()).words("custom plugin replace");
    let now = p.a.store.get("icons", "own")[&id].as_str().unwrap_or("").to_string();
    const CELL: f32 = 38.;
    let count = crate::nerd::choices().count();
    p.custom("Icons to choose from", move |_, w| (count as f32 / ((w - 20.) / CELL).floor()).ceil() * CELL + 20., move |_, ui, b| {
        let columns = ((b.w - 20.) / CELL).floor();
        let left = b.x + (b.w - columns * CELL) / 2.;
        for (i, (name, glyph)) in crate::nerd::choices().enumerate() {
            let c = r(left + i as f32 % columns * CELL, b.y + 10. + (i as f32 / columns).floor() * CELL, CELL, CELL).inset(2.);
            let id = id.clone();
            let over = ui.click(c, move |a| own_icon(a, &id, Some(name)));
            let on = now == name;
            ui.c.rect(c, 8., if on { ui.th.primary } else { ui.th.ink.a(if over { 0.12 } else { 0. }) });
            ui.nerd(c, glyph, 20., if on { ui.th.on } else { ui.th.ink });
        }
    });
    let any = p.a.store.get("icons", "own").as_object().is_some_and(|o| !o.is_empty());
    let id = Some(p.a.s.settings.icon_of.clone()).filter(|i| !i.is_empty()).unwrap_or("logo".into());
    p.buttons("Back to the usual", vec![("This One", false, Rc::new(move |a, _| own_icon(a, &id, None))), ("All", false, Rc::new(|a, _| a.set("icons", "own", json!(null))))]).off(!any).words("reset");
    p.foot("An icon that tells something, such as the strength of Wi-Fi, no longer does when it is replaced.");
    p.group("Icons of apps");
    p.link("In the Dock", "Dock", |a| super::go(a, "dock")).words("nerd white mono");
    p.link("Of background apps", "App Icons", |a| super::go(a, "tray")).words("tray nerd white mono");
}
fn own_icon(a: &mut App, id: &str, name: Option<&str>) {
    let mut m = a.store.get("icons", "own").as_object().cloned().unwrap_or_default();
    match name {
        Some(n) => m.insert(id.into(), n.into()),
        None => m.remove(id),
    };
    a.set("icons", "own", m.into());
}
pub fn bar(p: &mut Page) {
    p.group("Variation");
    let s = &p.a.store;
    let now = VARIATIONS.iter().position(|v| s.str("bar", "style", "full") == v.1 && s.num("bar", "opacity", 43.) == v.4 as f64 && s.str("bar", "color", "theme") == v.5 && s.str("bar", "edge", "theme") == v.6);
    p.tiles("Variation", VARIATIONS.iter().map(|v| v.0.to_string()).collect(), now, (104., 50.), |_, ui, b, i| draw_variation(ui, b, &VARIATIONS[i]), |a, i| {
        let v = &VARIATIONS[i];
        for (k, x) in [("style", json!(v.1)), ("margin", json!(v.2)), ("corner", json!(v.3)), ("opacity", json!(v.4)), ("color", json!(v.5))] {
            a.store.put("bar", k, x);
        }
        a.set("bar", "edge", v.6.into());
    }).words("style preset glass solid notch islands pills outline hug");
    p.group("Position and shape");
    p.choice("Position", "bar.position", "top", &[("top", "Top"), ("bottom", "Bottom"), ("left", "Left"), ("right", "Right")]).words("place screen edge side vertical");
    p.choice("Style", "bar.style", "full", &[("full", "Full width"), ("floating", "Floating"), ("islands", "Islands"), ("pills", "Pills"), ("compact", "Compact"), ("notch", "Notch"), ("hug", "Round screen corners")]).words("shape rounded");
    let full = matches!(p.a.store.str("bar", "style", "full"), "full" | "hug" | "notch");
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

    p.choice("Edge", "bar.edge", "theme", &[("theme", "Style"), ("none", "None"), ("thin", "Thin"), ("accent", "Accent")]).words("border outline");
    p.switch("Line at the edge", "bar.line", false).off(!full).words("border separator");
    p.choice("Under the pointer", "bar.hover", "theme", &[("theme", "Style"), ("rounded", "Rounded"), ("capsule", "Capsule"), ("square", "Square"), ("full", "Full height"), ("line", "Line"), ("none", "Nothing")]).words("hover highlight items plugins");
    p.link("Icons", "Icons", |a| super::go(a, "icons")).words("glyph omarchy symbols nerd white accent colour");
    p.group("Text and use");
    p.slide("Text size", "bar.textSize", 100., (85., 120., 5.), "%").words("font larger smaller");
    p.switch("Minimized windows", "bar.minimized", true).words("minimize hidden restore scratchpad").note("Their icons at the right; click one to get it back");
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
const PRESETS: [Preset; 13] = [
    ("Omarchy", "block", "soft", "number", "text", false), ("GNOME", "thin", "solid", "none", "text", false), ("Line on top", "top", "soft", "number", "accent", false), ("Letters", "capsule", "outline", "letter", "accent", false),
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
    p.choice("Shape", "spaces.shape", "capsule", &[("capsule", "Capsule"), ("square", "Square"), ("line", "Underline"), ("block", "Block"), ("thin", "Thin pill"), ("top", "Line on top"), ("plain", "None")]);
    p.choice("Fill", "spaces.fill", "soft", &[("soft", "Soft"), ("solid", "Solid"), ("outline", "Outline")]).off(matches!(now[0].as_str(), "line" | "plain" | "block" | "thin" | "top"));
    p.choice("Label", "spaces.label", "none", &[("none", "None"), ("number", "1 2 3"), ("roman", "I II III"), ("letter", "A B C"), ("name", "Name"), ("both", "Number and name")]).words("number text");
    let kind = match now[3].as_str() { "accent" => 0, "text" => 1, "rainbow" => 2, _ => 3 };
    p.choice_by("Colour", ["Accent", "Text", "Rainbow", "Own"].map(String::from).to_vec(), Some(kind), |a, i| a.set("spaces", "color", ["accent", "text", "rainbow", "#ff9f0a"][i].into())).or("spaces.color", "accent".into()).words("color");
    if kind == 3 {
        color(p, "Own colour", &now[3], |a, c| a.set("spaces", "color", c.into()));
    }
    tone(p, "Other workspaces", "spaces.others", &[("auto", "Automatic")], "auto");
    tone(p, "Numbers and names", "spaces.text", &[("auto", "Automatic")], "auto");
    tone(p, "Wants attention", "spaces.urgent", &[("auto", "Red")], "auto");
    p.slide("Space between", "spaces.gap", 1., (0., 16., 1.), " px").words("gap");
    p.slide("Width of the active one", "spaces.wide", 28., (17., 80., 1.), " px");
    p.slide("Height", "spaces.height", 24., (12., 36., 1.), " px").words("size mark");
    p.slide("Size of the dots", "spaces.dot", 8., (4., 14., 1.), " px").words("circle");
    p.switch("Plate behind all", "spaces.plate", false).words("background group");
    p.switch("Bouncy animation", "spaces.bounce", true).words("motion");
    p.group("Content");
    p.slide("App icons per workspace", "spaces.icons", 3., (0., 8., 1.), "").note("0 shows none");
    p.switch("Icons on all workspaces", "spaces.all", false).note("Not only on the active one");
    p.slide("Other icons", "spaces.dim", 55., (20., 100., 5.), "%").words("opacity inactive transparency").note("How strong icons on other workspaces are");
    p.switch("Show empty workspaces", "spaces.empty", true).words("hide");
    p.slide("Always show at least", "spaces.least", 0., (0., 10., 1.), "").words("persistent fixed number count").note("Places for workspaces that are not there yet; a click opens a new one");
    p.group("Use");
    p.switch("Scroll to change workspace", "spaces.wheel", true).words("mouse wheel");
    p.switch("Window list under the pointer", "spaces.card", true).words("hover popup titles");
    p.switch("Turn the scrolling around", "spaces.reverse", false).words("reverse invert direction wheel");
    p.switch("From the last to the first", "spaces.wrap", false).words("wrap cycle scroll");
    let does = [("overview", "Overview"), ("move", "Bring the window there"), ("none", "Nothing")];
    p.choice("Right click", "spaces.right", "overview", &does).words("mouse button");
    p.choice("Middle click", "spaces.middle", "none", &does).words("mouse button");
}
pub fn tray(p: &mut Page) {
    p.group("");
    p.switch("Fold them away", "tray.fold", false).words("drawer hidden arrow overflow collapse").note("Behind an arrow, as in Windows and Omarchy; those set to Bar below stay out");
    p.slide("Icon size", "tray.size", p.a.store.num("bar", "iconSize", 17.) as f32, (12., 26., 1.), " px");
    p.slide("Space between", "tray.gap", 9., (2., 24., 1.), " px").words("gap");
    p.choice("Look of the icons", "tray.icons", "app", &[("app", "As they are"), ("mono", "One colour"), ("nerd", "Nerd Font")]).words("white mono monochrome");
    let own = p.a.store.str("tray", "icons", "app") == "app";
    p.choice("Colour", "tray.tint", "text", &TINTS).off(own).words("white accent");
    p.switch("Also show idle ones", "tray.passive", false).words("passive").note("Icons an app itself would hide for now");
    let apps = crate::tray::apps(p.a);
    p.group("Apps");
    if apps.is_empty() {
        p.text("No app has an icon now", "");
    }
    for (key, name, at) in apps {
        let at = ["bar", "drawer", "hidden"].iter().position(|x| *x == at);
        p.choice_by(name, ["Bar", "Folded", "Hidden"].map(String::from).to_vec(), at, move |a, i| crate::tray::put(a, &key, ["bar", "drawer", "hidden"][i]));
    }
    p.foot("Apps that run in the background. One that is hidden keeps running.");
}
/// A colour: one of `first`, the text, the accent, or an own one
pub fn tone(p: &mut Page, label: &'static str, key: &'static str, first: &[(&'static str, &'static str)], or: &str) {
    let (part, name) = key.split_once('.').unwrap();
    let now = p.a.store.str(part, name, or).to_string();
    let mut l = first.to_vec();
    l.extend([("text", "Text"), ("accent", "Accent"), ("#ff9f0a", "Own")]);
    let at = l.iter().position(|x| x.0 == now).unwrap_or(l.len() - 1);
    let ids: Vec<&'static str> = l.iter().map(|x| x.0).collect();
    p.choice_by(label, l.iter().map(|x| x.1.to_string()).collect(), Some(at), move |a, i| a.set(part, name, ids[i].into())).reset(key).words("color tint");
    if at == l.len() - 1 {
        color(p, label, &now, move |a, c| a.set(part, name, c.into()));
    }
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
    p.custom("Preview", |_, _| 58., |a, ui, b| {
        let s = b.inset(8.);
        super::devices::strip(ui, s, 8.);
        crate::playbar::preview(a, ui, s.inset(4.));
    });
    use crate::{playbar, wave};
    p.choice_by("Ready-made", playbar::COMBOS.iter().map(|c| c.0.to_string()).collect(), playbar::combo_at(p.a), playbar::choose).words("combination preset visualizer buttons").note("Sets everything below at once");
    p.choice("Style in the bar", "media.bar", "icon", &playbar::STYLES).words("cover ring capsule controls");
    let text = crate::extras::texts(p.a, "media");
    p.switch_by("Title", text, |a, on| crate::extras::set_text(a, "media", on)).words("text name hide show");
    let own = p.a.store.str("media", "bar", "icon") == "controls";
    p.choice("Buttons after it", "media.keys", "off", &[("off", "None"), ("play", "Play"), ("all", "All three")]).off(own).words("controls previous next pause");
    tone(p, "Colour", "media.color", &[], "text");
    let or = p.a.store.num("extras", "width", 200.) as f32;
    p.slide("Widest", "media.width", or, (80., 700., 20.), " px").words("width long title lyrics");
    p.group("Visualizer");
    let have = wave::installed();
    p.choice("Look", "media.wave", "off", &wave::STYLES).off(!have).words("visualizer spectrum equalizer bars wave cava");
    let off = p.a.store.str("media", "wave", "off") == "off" || !have;
    p.choice("Place", "media.waveAt", "after", &[("before", "Before the title"), ("after", "After it"), ("behind", "Behind it")]).off(off).words("visualizer");
    let behind = p.a.store.str("media", "waveAt", "after") == "behind";
    p.slide("Width", "media.waveWidth", 44., (24., 160., 4.), " px").off(off || behind).words("visualizer");
    tone(p, "Visualizer colour", "media.waveColor", &[], "accent");
    p.pick("Smoothness", "media.waveRate", 25., &[(12., "Low"), (25., "Normal"), (50., "High")]).off(off).then(wave::restart).words("fps frame rate performance power");
    p.foot(if have { "Moves with what the computer plays, and only while music plays. Takes a little more power." } else { "Needs the package cava." });
    p.group("Lyrics in the bar");
    p.switch("Sing along", "media.words", false).words("lyrics words karaoke text").note("The line that is sung takes the place of the title");
    let off = !p.a.store.bool("media", "words", false);
    p.switch("Karaoke", "media.karaoke", true).off(off).words("lyrics animation fill").note("The words light up as they are sung");
    p.switch("Bold", "media.bold", false).off(off).words("lyrics");
    p.choice("Width", "media.fit", "adapt", &[("adapt", "Fits each line"), ("fixed", "Always the same")]).off(off).words("lyrics adaptive");
    p.choice("Long lines", "media.long", "scroll", &[("scroll", "Move along"), ("shrink", "Get smaller"), ("cut", "Are cut")]).off(off).words("lyrics scroll marquee");
    p.foot("Needs lyrics with times. When a line begins is known, not when each word does, so the light moves evenly through it.");
    p.group("Window");
    let now = p.a.store.str("media", "style", "theme").to_string();
    let at = crate::playing::STYLES.iter().position(|s| s.0 == now);
    p.tiles("Layout", crate::playing::STYLES.iter().map(|s| s.1.to_string()).collect(), at, (100., 72.), |_, ui, b, i| crate::playing::miniature(ui, b, crate::playing::STYLES[i].0), |a, i| a.set("media", "style", crate::playing::STYLES[i].0.into())).reset("media.style").words("now playing style poster glow record");
    p.foot("Until you choose one it follows the style of the system.");
    side(p, "media", ["media.place", "media.shape", "media.wide", "media.glass", "media.dim"]);
    p.switch("Look for lyrics online", "media.lyrics", true).words("words text karaoke").note("Sends title and artist to lrclib.net, only while Now Playing is open or the bar sings along");
    p.button("Now Playing", "Open", |a| shell(a, &["media", "toggle"]));
    p.foot("Also opens from Control Center: click the title there. Lyrics that come with the music, or in an .lrc file beside it, are used first.");
}
/// Popup on the bar, or a panel at the side of the screen
fn side(p: &mut Page, part: &str, [place, shape, wide, glass, dim]: [&'static str; 5]) {
    p.choice("Opens", place, "bar", &[("bar", "On the bar"), ("left", "At the left"), ("right", "At the right")]).words("offcanvas sidebar panel drawer side popup");
    let off = crate::panel::place(p.a, part).is_none();
    p.choice("Shape", shape, "float", &[("float", "Floating"), ("edge", "At the edge")]).off(off).under().words("offcanvas sidebar");
    p.slide("Width", wide, 360., (320., 520., 10.), " px").off(off).under().words("offcanvas sidebar");
    let now = (p.a.theme.glass.3 * 100.).round();
    p.slide("Opacity", glass, now, (20., 100., 5.), "%").off(off).under().words("offcanvas transparency");
    p.slide("Darken the rest", dim, 0., (0., 70., 5.), "%").off(off).under().words("offcanvas backdrop dim");
}
/// What the clock opens
pub fn calendar(p: &mut Page) {
    p.group("Calendar");
    p.switch("Show the calendar", "calendar.show", true);
    p.choice("Style", "calendar.style", "theme", &[("theme", "As in the style"), ("month", "Month"), ("big", "Large date"), ("week", "Week")]).words("layout");
    p.choice("Today", "calendar.today", "circle", &[("circle", "Circle"), ("square", "Square"), ("ring", "Ring")]).words("mark");
    p.switch("Week numbers", "calendar.numbers", false).words("iso");
    p.choice("Place", "calendar.place", "below", &[("above", "Above notifications"), ("below", "Below them")]).words("order");
    p.group("With it");
    p.choice("Now Playing", "calendar.player", "off", &[("off", "Off"), ("row", "Row"), ("art", "In colours of the cover")]).words("music player media");
    p.switch("Weather", "calendar.weather", true);
    p.link("Clock and weather", super::def("weather").map_or("", |d| d.name), |a| super::go(a, "weather")).words("time hours seconds");
    p.button("Calendar", "Open", |a| shell(a, &["notifications", "toggle"]));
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
    tone(p, "Icon colour", "ai.color", &[("service", "Its own"), ("usage", "By use")], "service");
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
    let now = dock::style(p.a).to_string();
    p.tiles("Style", dock::STYLES.iter().map(|s| s.1.to_string()).collect(), dock::STYLES.iter().position(|s| s.0 == now), (100., 60.), |_, ui, b, i| dock::miniature(ui, b, dock::STYLES[i].0), |a, i| a.set("dock", "style", dock::STYLES[i].0.into())).reset("dock.style").words("full width taskbar islands notch floating layout");
    p.choice("Apps", "dock.align", "center", &[("left", "At the left"), ("center", "In the middle")]).off(now != "full").note("At the left they don't grow under the pointer").words("alignment full width taskbar");
    p.slide("Opacity", "dock.opacity", 45., (0., 100., 5.), "%").words("transparency background").note("0 shows only the icons");
    p.slide("Corners", "dock.corner", 20., (0., 36., 2.), " px").words("radius round");
    p.choice("Icons", "dock.icons", "theme", &[("theme", "Style"), ("plain", "As they are"), ("circle", "Round"), ("mono", "One colour"), ("nerd", "Nerd Font")]).words("shape circle android nerd white mono");
    let flat = matches!(p.a.store.str("dock", "icons", "theme"), "mono" | "nerd");
    p.choice("Colour of the icons", "dock.tint", "text", &TINTS).off(!flat).words("white accent color");
    p.choice("Under the pointer", "dock.hover", "theme", &[("theme", "Style"), ("plate", "Plate"), ("none", "Nothing")]).words("hover highlight");
    let attached = now == "full" || matches!(p.a.theme.style, "fluent" | "windows10");
    p.switch("At the very edge", "dock.attach", attached).off(now == "notch").words("attach taskbar screen gap floating");
    let edge = now == "notch" || p.a.store.bool("dock", "attach", attached);
    p.slide("Space below", "dock.below", 6., (0., 60., 2.), " px").off(edge).note(if edge { "Not when it is at the very edge" } else { "Between the Dock and the edge of the screen" }).words("margin bottom gap distance");
    p.slide("Space above", "dock.above", 0., (0., 60., 2.), " px").off(mode != "always").note(if mode != "always" { "Only when the Dock always shows" } else { "Between the Dock and the windows" }).words("margin top gap distance");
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
    p.group("Layout");
    p.choice("Switches", "control.look", "theme", &[("theme", "As in the style"), ("cards", "Cards"), ("tiles", "Wide tiles"), ("buttons", "Buttons"), ("circles", "Circles")]).words("style layout");
    p.choice("Now Playing", "control.player", "row", &[("row", "Row"), ("art", "In colours of the cover")]).words("music player media");
    side(p, "control", ["control.place", "control.shape", "control.wide", "control.glass", "control.dim"]);
    let popup = crate::panel::place(p.a, "control").is_none();
    p.switch("Devices and apps below", "control.mixer", true).off(popup).under().words("sound mixer volume offcanvas");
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

/// What shows when a key changes the volume and the like
pub fn osd(p: &mut Page) {
    use crate::osd;
    p.group("");
    p.switch("Show it", "osd.show", true).words("osd overlay volume brightness").note("When a key changes the volume, brightness or a switch");
    let off = !p.a.store.bool("osd", "show", true);
    for (key, name, icon) in [("osd.volume", "Volume", "volume_up"), ("osd.mic", "Microphone", "mic"), ("osd.brightness", "Brightness", "light_mode"), ("osd.switches", "Switches and devices", "toggle_on")] {
        p.switch(name, key, true).off(off).icon(icon).under().words("osd overlay");
    }
    p.group("Look");
    let l = &osd::STYLES[1..];
    let now = p.a.store.str("osd", "style", "theme").to_string();
    p.tiles("Style", l.iter().map(|s| s.1.to_string()).collect(), l.iter().position(|s| s.0 == now), (100., 80.), |_, ui, b, i| osd::miniature(ui, b, osd::STYLES[i + 1].0), |a, i| a.set("osd", "style", osd::STYLES[i + 1].0.into())).reset("osd.style").words("osd layout capsule vertical");
    p.foot("Until you choose one it follows the style of the system.");
    p.slide("Size", "osd.size", 100., (60., 160., 10.), "%").off(off).words("osd scale large small");
    p.slide("Corners", "osd.corner", 24., (0., 40., 2.), " px").off(off).words("osd radius round");
    p.slide("Opacity", "osd.opacity", 100., (20., 100., 5.), "%").off(off).words("osd transparency blur");
    tone(p, "Colour of the bar", "osd.color", &[], "text");
    p.switch("Show the percentage", "osd.number", true).off(off).words("osd number text");
    p.group("Place and time");
    p.choice("Place on the screen", "osd.position", "top", &osd::PLACES).off(off).words("osd position corner");
    let gap = osd::usual_gap(p.a);
    let middle = p.a.store.str("osd", "position", "top") == "center";
    p.slide("Distance to the edge", "osd.away", gap, (0., 200., 5.), " px").off(off || middle).words("osd margin");
    p.pick("Stays for", "osd.seconds", 1.4, &[(0.8, "0.8 s"), (1.4, "1.4 s"), (2.5, "2.5 s"), (4., "4 s")]).off(off).words("osd time");
    p.button("Try it", "Show", osd::sample);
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
    use crate::notify;
    p.custom("Preview", |_, _| 104., |a, ui, b| {
        // Colours behind it, so that a clear one shows
        let th = ui.th;
        ui.c.gradient(b, 10., th.primary.mix(th.base, 0.35), th.primary.mix(th.base, 0.8));
        notify::preview(a, ui, b.inset(4.), None, 1.);
    }).words("banner style look");
    let now = p.a.store.str("notifications", "style", "card").to_string();
    p.tiles("Style", notify::STYLES.iter().map(|s| s.1.to_string()).collect(), notify::STYLES.iter().position(|s| s.0 == now), (130., 50.), |a, ui, b, i| notify::preview(a, ui, b, Some(notify::STYLES[i].0), 0.33), |a, i| a.set("notifications", "style", notify::STYLES[i].0.into())).reset("notifications.style").words("banner look glass compact outline");
    let (corner, solid) = notify::usual(&now);
    p.slide("Corners", "notifications.corner", corner, (0., 24., 1.), " px").words("radius round banner");
    p.slide("Opacity", "notifications.opacity", solid, (20., 100., 5.), "%").words("transparency blur glass banner");
    p.button("Try it", "Show", notify::sample).note("Also in Focus").words("test notification banner");
    p.pick("Show for", "notifications.seconds", 5., &[(3., "3 s"), (5., "5 s"), (10., "10 s"), (20., "20 s")]).words("time timeout").note("Unless the app asks for another time");
    p.choice("Position", "notifications.position", "right", &[("left", "Left"), ("center", "Centre"), ("right", "Right")]);
    p.link("Volume and brightness display", super::def("osd").map_or("", |d| d.name), |a| super::go(a, "osd")).words("osd overlay");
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
        "tray" => "tray",
        "sys:user" => "about",
        "ai" => "ai",
        "battery" => "battery",
        "control" => "control",
        "sys:media" => "media",
        "clock" => "calendar",
        "sys:weather" => "weather",
        "sys:volume" | "sys:mic" => "sound",
        "sys:keyboard" => "keyboard",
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
        "logo" => {
            p.choice("A click opens", "bar.launch", "theme", &[("theme", "As in the style"), ("menu", "The menu"), ("apps", "The apps")]).under().note("The right button opens the other one");
            p.choice("Icon", "bar.logo", "logo", &[("logo", "Logo"), ("apps", "Grid"), ("menu", "Lines"), ("search", "Search"), ("power", "Power")]).under();
        }
        "menus" => drop(p.choice("Show", "bar.menus", "all", &[("all", "Name and menus"), ("name", "Name only"), ("none", "Nothing")]).under()),
        "sys:user" => {
            p.choice("Name", "user.name", "full", &[("full", "Full name"), ("first", "First name"), ("login", "User name"), ("host", "user@computer"), ("none", "Hidden")]).under();
            p.switch("Picture", "user.picture", true).under();
            p.switch("Bold", "user.bold", false).under();
        }
        "sys:anime" => {
            let who: Vec<_> = doll::BUSTS.iter().chain(&doll::CHIBIS).chain(&doll::FAMOUS).map(|w| (w.id, w.name)).collect();
            p.choice("Who", "anime.who", "yuki", &who).under();
            p.switch("Sleeps at night", "anime.sleep", true).under().note("From 23:00 to 6:00, unless music plays");
        }
        "sys:cat" => {
            p.choice("Fur", "cat.color", "white", &[("white", "White"), ("black", "Black"), ("orange", "Orange"), ("accent", "Accent"), ("text", "Text")]).words("color colour").under();
            p.slide("Size", "cat.size", 28., (18., 44., 2.), " px").under().note("At most as high as the bar");
            p.switch("Sleeps after a minute", "cat.sleep", true).under();
            p.switch("Count the taps", "cat.count", false).under();
            p.switch("Look the other way", "cat.flip", false).words("mirror").under().note("It hears that the built-in keyboard moves, never which key. Keyboards on USB it does not hear.");
        }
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
        let on = extras::texts(p.a, &x);
        let label = if matches!(x.as_str(), "volume" | "brightness") { "Show the percentage" } else { "Show text" };
        p.switch_by(label, on, move |a, on| extras::set_text(a, &x, on)).under();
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
/// The widgets on the wallpaper
pub fn desktop(p: &mut Page) {
    p.group("Desktop");
    p.switch("Show widgets", "desktop.show", true);
    p.switch("Right click opens a menu", "desktop.menu", true).note("On the empty desktop; on a widget it always does").words("context");
    p.switch("Keep widgets in place", "desktop.fixed", false).words("lock move drag").note("Otherwise drag them; they fall into rows by themselves");
    p.switch("Show files", "desktop.files", true).then(desk::files).note("What is in your Desktop folder").words("icons folder");
    p.choice("Arrange by", "desktop.arrange", "none", &desk::ARRANGE).note("Icons go in rows by themselves; right click, Clean Up does it once").words("clean up sort grid stack tidy auto");
    let sorted = !matches!(p.a.store.str("desktop", "arrange", "none"), "none" | "grid" | "kind");
    p.switch("Folders first", "desktop.foldersFirst", false).off(!sorted).under().words("sort arrange");
    p.choice("Open icons with", "desktop.open", "single", &[("single", "One click"), ("double", "Double click")]).words("files apps launch");
    p.pick("Size of icons", "desktop.iconSize", 0., &[(0., "Small"), (1., "Medium"), (2., "Large")]).then(desk::resize_icons).words("files apps big");
    p.pick("Room between icons", "desktop.spacing", 8., &[(0., "Little"), (8., "Normal"), (28., "Much")]).words("grid spacing gap").note("Where they are arranged");
    p.choice("Look of the cards", "desktop.look", "glass", &[("glass", "Glass"), ("solid", "Solid"), ("clear", "Clear")]).words("transparent style");
    p.group("Add");
    let names: Vec<String> = desk::KINDS.iter().map(|k| k.1.to_string()).filter(|n| n != "App").collect();
    let kind = |i: usize| desk::KINDS.iter().filter(|k| k.0 != "app").nth(i).unwrap();
    p.tiles("Add a widget", names, None, (84., 52.), move |a, ui, b, i| {
        ui.c.rect(b, 10., ui.th.ink.a(0.07));
        match kind(i).0 {
            "anime" => chibi::draw(a, ui, r(b.x, b.y + 3., b.w, b.h - 3.), "yuki", u64::MAX, false),
            "chibi" => chibi::draw(a, ui, r(b.x, b.y + 1., b.w, b.h - 2.), "aiko", u64::MAX, true),
            "cat" => crate::cat::draw(a, ui, b.cx() - 28., b.y + 6., 1.27),
            _ => ui.glyph(b, kind(i).2, 26., ui.th.primary),
        }
    }, move |a, i| desk::wish(a, kind(i).0, "", None)).words("widget new clock weather photo folder");
    let apps: Vec<Rc<crate::apps::Entry>> = p.a.s.apps.list.iter().filter(|e| !e.hidden).cloned().collect();
    let icons = apps.iter().map(|e| e.icon.clone()).collect();
    p.choice_by("Add an app", apps.iter().map(|e| e.name.clone()).collect(), None, move |a, i| desk::add(a, "app", &apps[i].id)).icons(icons).words("shortcut icon launcher");
    // Files are looked after in the folder.
    let l: Vec<_> = desk::all(p.a).into_iter().filter(|w| desk::KINDS.iter().any(|k| k.0 == w.kind)).collect();
    if l.is_empty() {
        return p.foot("Nothing on the desktop yet.");
    }
    p.group("On the desktop");
    for w in l {
        let (id, size) = (w.id, w.size);
        let k = desk::KINDS.iter().find(|k| k.0 == w.kind).unwrap();
        let name = desk::name(p.a, &w);
        p.buttons(name, vec![
            (["Small", "Medium", "Large"][size], false, Rc::new(move |a: &mut App, _| desk::change(a, id, |w| w.size = (size + 1) % 3)) as super::Do<()>),
            ("Remove", false, Rc::new(move |a, _| desk::remove(a, id))),
        ]).icon(k.2).note(k.1);
        if chibi::KINDS.contains(&w.kind.as_str()) {
            let (l, own) = (desk::cast(&w.kind), w.arg.starts_with('/'));
            p.choice_by("Who", l.iter().map(|c| c.name.to_string()).collect(), l.iter().position(|c| c.id == w.arg), move |a, i| desk::change(a, id, |w| w.arg = l[i].id.into())).under().words("anime chibi character");
            p.button("Own picture", if own { "Another…" } else { "Choose…" }, move |a| super::ask(a, false, move |a, path| desk::change(a, id, |w| w.arg = path))).under().note("Best a PNG without background").words("anime png");
            p.choice_by("Show", desk::WHEN.iter().map(|x| x.1.to_string()).collect(), desk::WHEN.iter().position(|x| x.0 == w.when), move |a, i| desk::change(a, id, |w| w.when = desk::WHEN[i].0.into())).under().words("always hide app window visible");
        }
    }
    p.link("Characters, and how they talk", "Characters", |a| super::go(a, "characters")).words("anime chibi ai");
}
