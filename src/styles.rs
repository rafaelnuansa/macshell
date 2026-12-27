//! The style of a system: whose widgets, corners and edges, and how it arranges the bar, the
//! Dock and the windows. Colours are apart from it, in `skins`.
use crate::{app::App, store::Store, ui::Kit};
use serde_json::{Map, Value, json};

pub struct Style {
    pub id: &'static str,
    pub name: &'static str,
    pub kit: Kit,
    /// Times the corner radius of the macOS look
    pub round: f32,
    /// Width of the edges; 0 is none
    pub line: f32,
    /// Opacity of panels before the transparency setting
    pub glass: f32,
}
const fn style(id: &'static str, name: &'static str, kit: Kit, round: f32, line: f32, glass: f32) -> Style {
    Style { id, name, kit, round, line, glass }
}
pub static STYLES: [Style; 12] = [
    style("macos", "macOS", Kit::Mac, 1., 1., 0.74),
    style("ipados", "iPadOS", Kit::Mac, 1.4, 1., 0.62),
    style("material", "Material", Kit::Material, 1.5, 0., 0.97),
    style("android17", "Android 17", Kit::Material, 1.8, 0., 0.7),
    style("chromeos", "ChromeOS", Kit::Material, 1.3, 0., 0.92),
    style("fluent", "Windows", Kit::Fluent, 0.55, 1., 0.84),
    style("windows10", "Windows 10", Kit::Fluent, 0., 1., 0.88),
    style("plasma", "KDE Plasma", Kit::Fluent, 0.5, 1., 0.9),
    style("gnome", "GNOME", Kit::Gnome, 1., 1., 0.97),
    style("ubuntu", "Ubuntu", Kit::Gnome, 0.9, 1., 0.97),
    style("elementary", "elementary", Kit::Gnome, 0.7, 1., 0.9),
    style("omarchy", "Omarchy", Kit::Omarchy, 0., 2., 0.97),
];
/// The style of the settings. Before it was one, the theme and `look.controls` decided.
pub fn of(s: &Store) -> &'static Style {
    let id = match (s.str("look", "style", ""), s.str("look", "controls", "theme")) {
        ("", "theme") => match s.str("look", "theme", "macos") {
            "macos" | "custom" => "macos",
            "material" => "material",
            "adwaita" => "gnome",
            "omarchy" | "matte" | "kanagawa" => "omarchy",
            _ => "fluent",
        },
        ("", old) => old,
        (id, _) => id,
    };
    STYLES.iter().find(|x| x.id == id).unwrap_or(&STYLES[0])
}

/// What a style arranges. Each style keeps its own values of these while another one is on.
const KEYS: [&str; 74] = [
    "bar.left", "bar.center", "bar.items", "bar.style", "bar.position", "bar.height", "bar.color", "bar.opacity", "bar.ink", "bar.menus", "bar.logo", "bar.gap", "bar.line", "bar.corner", "bar.margin", "bar.iconSize", "bar.textSize",
    "spaces.shape", "spaces.fill", "spaces.label", "spaces.color", "spaces.all", "spaces.empty", "spaces.gap", "spaces.wide", "spaces.icons",
    "clock.format", "battery.style", "battery.percent", "battery.color", "battery.size", "stats.style", "stats.values", "stats.labels", "stats.show", "dock.show",
    "windows.gaps", "windows.ring", "windows.ringColor", "windows.radius", "windows.shadow", "windows.inactive",
    "look.font", "look.transparency", "look.corners", "look.edges", "look.buttons", "notifications.position", "osd.position", "spotlight.list", "spotlight.width", "spotlight.topPercent",
    "dock.corner", "dock.opacity", "dock.mark", "dock.magnify", "dock.icons", "dock.attach", "dock.hover",
    "bar.edge", "bar.hover", "bar.launch", "look.glyphs", "tray.fold", "spaces.least", "spaces.height", "spaces.dot",
    "look.speed", "look.popup", "look.ease", "windows.opening", "windows.spring", "spaces.bounce", "look.icons",
];
pub const MOTION: [&str; 6] = ["look.speed", "look.popup", "look.ease", "windows.opening", "windows.spring", "spaces.bounce"];
/// How a style moves, in the order of `MOTION`; macOS is what everything starts as.
pub fn motion(id: &str) -> [Value; 6] {
    let m = |speed: u32, popup: &str, ease: &str, opening: &str, spring: &str, bounce: bool| [speed.into(), popup.into(), ease.into(), opening.into(), spring.into(), bounce.into()];
    match id {
        "ipados" => m(100, "grow", "spring", "pop", "bouncy", true),
        "material" => m(100, "grow", "snappy", "rise", "smooth", true),
        "android17" => m(90, "grow", "spring", "pop", "bouncy", true),
        "chromeos" => m(110, "slide", "snappy", "rise", "smooth", false),
        "fluent" => m(110, "slide", "snappy", "rise", "quick", false),
        "windows10" => m(125, "slide", "snappy", "slide", "quick", false),
        "plasma" => m(125, "fade", "smooth", "zoom", "quick", false),
        "gnome" | "ubuntu" | "elementary" => m(110, "grow", "smooth", "zoom", "smooth", false),
        "omarchy" => m(100, "fade", "snappy", "glide", "quick", false),
        _ => Default::default(),
    }
}
fn preset(id: &str) -> Value {
    let mut p = layout(id);
    for (k, v) in MOTION.into_iter().zip(motion(id)).filter(|x| !x.1.is_null()) {
        p[k] = v;
    }
    p
}
fn layout(id: &str) -> Value {
    match id {
        "ipados" => json!({
            "bar.style": "full", "bar.position": "top", "bar.height": 28, "bar.opacity": 20, "bar.color": "theme", "bar.ink": "auto", "bar.menus": "name",
            "bar.left": ["clock"], "bar.center": ["spaces"], "bar.items": ["tray", "ai", "wifi", "bluetooth", "sys:volume", "battery", "control"],
            "spaces.shape": "capsule", "spaces.fill": "soft", "spaces.label": "none", "spaces.color": "text", "spaces.icons": 0, "clock.format": "%H:%M  %a %-d %b",
            "dock.show": "covered", "dock.corner": 30, "dock.opacity": 35, "dock.mark": "none", "windows.radius": 20, "look.transparency": 35,
        }),
        // A clear status bar, a rounded taskbar, and panels of tinted, blurred glass
        "android17" => json!({
            "bar.style": "full", "bar.position": "top", "bar.height": 32, "bar.opacity": 30, "bar.color": "theme", "bar.ink": "auto", "bar.menus": "name",
            "bar.left": ["clock"], "bar.center": ["spaces"], "bar.items": ["tray", "ai", "bluetooth", "wifi", "sys:volume", "battery", "control"],
            "spaces.shape": "capsule", "spaces.fill": "solid", "spaces.label": "none", "spaces.color": "accent", "spaces.icons": 0, "spaces.wide": 32, "clock.format": "%H:%M  %a %-d %b",
            "dock.show": "covered", "dock.corner": 32, "dock.mark": "line", "windows.radius": 26, "windows.gaps": 10, "notifications.position": "center",
            "dock.magnify": false, "dock.opacity": 75,
        }),
        "chromeos" => json!({
            "bar.style": "full", "bar.position": "bottom", "bar.height": 46, "bar.opacity": 85, "bar.color": "theme", "bar.ink": "auto", "bar.logo": "apps", "bar.iconSize": 22,
            "bar.left": ["logo"], "bar.center": ["spaces"], "bar.items": ["tray", "ai", "wifi", "bluetooth", "sys:volume", "battery", "control", "clock"],
            "spaces.shape": "capsule", "spaces.fill": "soft", "spaces.label": "none", "spaces.all": true, "spaces.icons": 6, "clock.format": "%H:%M", "dock.show": "hidden", "windows.radius": 14, "osd.position": "bottom",
            "dock.magnify": false,
        }),
        "windows10" => json!({
            "bar.style": "full", "bar.position": "bottom", "bar.height": 40, "bar.opacity": 90, "bar.color": "black", "bar.ink": "light", "bar.logo": "apps", "bar.iconSize": 22,
            "bar.left": ["logo", "sys:search", "spaces"], "bar.center": [], "bar.items": ["tray", "ai", "bluetooth", "wifi", "sys:volume", "battery", "clock", "control"],
            "spaces.shape": "line", "spaces.fill": "soft", "spaces.label": "none", "spaces.all": true, "spaces.icons": 6, "dock.show": "hidden", "dock.mark": "line", "dock.corner": 0, "dock.opacity": 90, "windows.radius": 0, "windows.gaps": 6, "osd.position": "bottom",
            "tray.fold": true, "dock.magnify": false,
        }),
        "plasma" => json!({
            "bar.style": "floating", "bar.position": "bottom", "bar.height": 44, "bar.margin": 8, "bar.corner": 8, "bar.opacity": 85, "bar.color": "theme", "bar.ink": "auto", "bar.logo": "apps", "bar.iconSize": 22,
            "bar.left": ["logo", "spaces"], "bar.center": [], "bar.items": ["tray", "ai", "bluetooth", "wifi", "sys:volume", "battery", "control", "clock"],
            "spaces.shape": "square", "spaces.fill": "outline", "spaces.label": "none", "spaces.all": true, "spaces.icons": 6, "dock.show": "hidden", "dock.mark": "line", "dock.corner": 14, "dock.opacity": 90, "windows.radius": 6, "osd.position": "bottom",
            "dock.magnify": false,
        }),
        "ubuntu" => json!({
            "bar.style": "full", "bar.position": "top", "bar.height": 30, "bar.opacity": 100, "bar.color": "black", "bar.ink": "light",
            "bar.left": ["spaces"], "bar.center": ["clock"], "bar.items": ["tray", "ai", "wifi", "bluetooth", "sys:volume", "battery", "control"],
            "spaces.shape": "capsule", "spaces.fill": "solid", "spaces.label": "none", "spaces.color": "text", "spaces.all": false, "spaces.icons": 0,
            "dock.show": "always", "dock.corner": 16, "dock.opacity": 80, "dock.mark": "dot", "windows.radius": 12, "osd.position": "bottom", "notifications.position": "center",
            "dock.magnify": false,
        }),
        "elementary" => json!({
            "bar.style": "full", "bar.position": "top", "bar.height": 30, "bar.opacity": 15, "bar.color": "theme", "bar.ink": "auto", "bar.logo": "apps",
            "bar.left": ["logo", "spaces"], "bar.center": ["clock"], "bar.items": ["tray", "ai", "bluetooth", "wifi", "sys:volume", "battery", "control"],
            "spaces.shape": "capsule", "spaces.fill": "soft", "spaces.label": "none", "spaces.icons": 0,
            "dock.show": "covered", "dock.corner": 12, "dock.opacity": 70, "dock.mark": "dot", "windows.radius": 9,
        }),
        "material" => json!({
            "bar.style": "islands", "bar.position": "top", "bar.height": 34, "bar.corner": 17, "bar.margin": 6, "bar.opacity": 100, "bar.color": "theme", "bar.ink": "auto", "bar.menus": "name",
            "spaces.shape": "capsule", "spaces.fill": "solid", "spaces.label": "none", "spaces.color": "accent", "windows.radius": 20,
            "dock.corner": 28, "dock.mark": "line", "dock.magnify": false, "dock.opacity": 85,
        }),
        "fluent" => json!({
            "bar.style": "full", "bar.position": "bottom", "bar.height": 44, "bar.opacity": 85, "bar.color": "theme", "bar.ink": "auto", "bar.logo": "apps", "bar.iconSize": 22,
            "bar.left": ["sys:weather"], "bar.center": ["logo", "sys:search", "spaces"], "bar.items": ["tray", "ai", "wifi", "bluetooth", "sys:volume", "battery", "control", "clock"],
            "spaces.shape": "square", "spaces.fill": "soft", "spaces.label": "none", "spaces.all": true, "spaces.icons": 6, "dock.show": "hidden", "dock.mark": "line", "dock.corner": 14, "dock.opacity": 85, "windows.radius": 8, "osd.position": "bottom",
            "tray.fold": true, "dock.magnify": false,
        }),
        "gnome" => json!({
            "bar.style": "full", "bar.position": "top", "bar.height": 32, "bar.opacity": 100, "bar.color": "black", "bar.ink": "light",
            "bar.left": ["spaces"], "bar.center": ["clock"], "bar.items": ["stats", "ai", "tray", "wifi", "bluetooth", "sys:volume", "battery", "control"],
            "spaces.fill": "solid", "spaces.label": "none", "spaces.color": "text", "spaces.all": false, "spaces.icons": 0, "spaces.wide": 34,
            "windows.radius": 12, "osd.position": "bottom", "notifications.position": "center",
            "dock.corner": 24, "dock.magnify": false, "dock.opacity": 85, "spaces.shape": "thin",
        }),
        // Waybar, Hyprland and Walker as Omarchy sets them up
        "omarchy" => json!({
            "bar.style": "full", "bar.position": "top", "bar.height": 26, "bar.opacity": 100, "bar.color": "theme", "bar.ink": "auto", "bar.gap": 2, "bar.line": false, "bar.textSize": 95, "bar.logo": "logo",
            "bar.left": ["logo", "spaces"], "bar.center": ["clock"], "bar.items": ["tray", "bluetooth", "wifi", "sys:volume", "stats", "battery"],
            "spaces.shape": "block", "spaces.fill": "soft", "spaces.label": "number", "spaces.color": "text", "spaces.all": false, "spaces.empty": true, "spaces.gap": 3, "spaces.wide": 17, "spaces.icons": 0,
            "clock.format": "%A %H:%M", "battery.style": "icon", "battery.percent": "hidden", "battery.color": "theme",
            "stats.style": "icon", "stats.values": false, "stats.labels": false, "stats.show": ["cpu"], "dock.show": "hidden",
            "windows.gaps": 10, "windows.ring": 2, "windows.ringColor": "accent", "windows.radius": 0, "windows.shadow": false, "windows.inactive": 90,
            "look.font": "", "look.transparency": 25, "look.corners": "theme", "look.edges": "theme", "look.buttons": "theme",
            "notifications.position": "right", "osd.position": "bottom", "spotlight.list": true, "spotlight.width": 640, "spotlight.topPercent": 25,
            "tray.fold": true, "spaces.least": 5, "dock.magnify": false, "dock.corner": 0, "dock.opacity": 95, "dock.mark": "line",
        }),
        _ => json!({}),
    }
}
/// Puts another style on, with the arrangement it had last or comes with.
fn change(s: &mut Store, to: &str, arrange: bool) {
    let from = of(s).id;
    let split = |k: &'static str| k.split_once('.').unwrap();
    if arrange && from != to {
        let kept: Map<String, Value> = KEYS.iter().map(|k| (k.to_string(), s.get(split(k).0, split(k).1).clone())).collect();
        s.put("styles", from, Value::Object(kept));
        // What a style did not arrange before was the same in all of them.
        if s.get("styles", "macos").is_object() {
            for k in KEYS.into_iter().filter(|k| s.get("styles", "macos").get(k).is_none()).collect::<Vec<_>>() {
                let v = s.get(split(k).0, split(k).1).clone();
                s.data["styles"]["macos"][k] = v;
            }
        }
        let (own, new) = (s.get("styles", to).clone(), preset(to));
        let mac = s.get("styles", "macos").clone();
        for k in KEYS {
            let v = own.get(k).or(new.get(k)).or(mac.get(k)).cloned().unwrap_or_default();
            s.put(split(k).0, split(k).1, v);
        }
    }
    s.put("look", "style", to.into());
}
pub fn choose(a: &mut App, to: &str) {
    let arrange = a.store.bool("look", "arrange", true);
    let new = arrange && of(&a.store).id != to && a.store.get("styles", to).get("look.icons").is_none();
    change(&mut a.store, to, arrange);
    if let Some(i) = crate::apptheme::icons_of(to, a.theme.light).filter(|_| new) {
        a.store.put("look", "icons", i.into());
    }
    let icons = a.store.get("look", "icons").as_str().map(String::from);
    if a.gfx().icons.theme != icons {
        crate::apptheme::set_icons(a, icons);
    }
    crate::settings::apply_all(a);
    crate::apptheme::restyle(a);
}
/// What a setting is in this style until it is changed; null leaves it to the reader
pub fn initial(s: &Store, key: &str) -> Value {
    if s.bool("look", "arrange", true) { preset(of(s).id).get(key).cloned().unwrap_or_default() } else { Value::Null }
}
/// The arrangement the style comes with
pub fn reset(a: &mut App) {
    let id = of(&a.store).id;
    let new = preset(id);
    for k in KEYS {
        let (s, n) = k.split_once('.').unwrap();
        a.store.put(s, n, new.get(k).cloned().unwrap_or_default());
    }
    crate::settings::apply_all(a);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn there_and_back() {
        let mut s = Store::empty();
        s.data = json!({ "look": { "theme": "nord", "style": "macos" }, "bar": { "height": 28, "items": ["clock"], "off": ["HDMI-A-1"] } });
        change(&mut s, "omarchy", true);
        assert_eq!((of(&s).kit, s.num("bar", "height", 0.), s.str("look", "theme", "")), (Kit::Omarchy, 26., "nord"));
        s.put("bar", "height", 30.into());
        change(&mut s, "macos", true);
        assert_eq!((s.num("bar", "height", 0.), s.get("bar", "items"), s.get("bar", "off")), (28., &json!(["clock"]), &json!(["HDMI-A-1"])));
        assert!(s.get("windows", "ring").is_null() && initial(&s, "bar.height").is_null());
        change(&mut s, "omarchy", true);
        assert_eq!((s.num("bar", "height", 0.), initial(&s, "bar.height")), (30., json!(26)));
        // Settings a style began to arrange later survive in macOS.
        s.data["styles"]["macos"].as_object_mut().unwrap().remove("dock.corner");
        s.put("dock", "corner", 8.into());
        change(&mut s, "ubuntu", true);
        assert_eq!((s.num("dock", "corner", 0.), s.str("look", "popup", "")), (16., "grow"));
        change(&mut s, "macos", true);
        assert!(s.num("dock", "corner", 0.) == 8. && s.get("look", "popup").is_null());
        // What a preset names is something a style keeps.
        for x in &STYLES {
            assert!(preset(x.id).as_object().unwrap().keys().all(|k| KEYS.contains(&k.as_str())), "{}", x.id);
        }
    }
}
