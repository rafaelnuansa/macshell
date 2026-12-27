//! Title bars of other apps in the style that is on: which buttons, at which side, and their
//! look. GTK reads the order live from gsettings; the look is CSS, read when an app starts.
use crate::{app::App, gfx::Col};

/// Whose title bars, as `apps.titles` has it; "style" goes with the style of the shell
pub const TITLES: [(&str, &str); 7] = [("style", "Style"), ("macos", "macOS"), ("fluent", "Windows"), ("plasma", "KDE Plasma"), ("gnome", "GNOME"), ("material", "Material"), ("omarchy", "No buttons")];
fn of(a: &App) -> &str {
    match a.store.str("apps", "titles", "style") { "style" | "" => a.theme.style, own => own }
}
/// What GTK calls button-layout
pub fn order(a: &App) -> String {
    layout(of(a), a.store.str("look", "buttons", "theme"))
}
fn layout(id: &str, side: &str) -> String {
    let left = match side { "left" => true, "right" => false, _ => matches!(id, "macos" | "ipados") };
    match (id, left) {
        ("omarchy", _) => ":".into(),
        // One at each side
        ("elementary", _) if side == "theme" => "close:maximize".into(),
        ("gnome", true) => "close:".into(),
        ("gnome", _) => ":close".into(),
        (_, true) => "close,minimize,maximize:".into(),
        _ => ":minimize,maximize,close".into(),
    }
}
pub fn css(a: &App, gtk4: bool) -> String {
    look(of(a), gtk4)
}
/// Comes before the user's own rules, so it has to weigh more than those: hence the classes nobody has.
const TOP: &str = "window:not(.macshell-a):not(.macshell-b):not(.macshell-c)";
fn look(id: &str, gtk4: bool) -> String {
    if matches!(id, "macos" | "ipados") {
        return lights(gtk4);
    }
    // Width, height, corners, room between, opacity at rest and under the pointer, whether close turns red, room taken back from the edge
    let (w, h, round, gap, rest, hot, red, out) = match id {
        "fluent" | "windows10" => (46, 46, 0, 0, 0., 0.1, true, true),
        "plasma" => (24, 24, 12, 4, 0., 0.15, true, false),
        "elementary" => (26, 26, 6, 4, 0., 0.12, false, false),
        "material" | "android17" | "chromeos" => (32, 32, 16, 2, 0., 0.12, false, false),
        _ => (24, 24, 12, 10, 0.1, 0.18, false, false),
    };
    let close = if red { ("#c42b1c", "#ffffff") } else { ("alpha(currentColor,0.22)", "inherit") };
    if gtk4 {
        // Up to the edge of the bar, as in Windows
        let edge = if out { "margin: -6px -7px -6px 0;" } else { "margin: 0;" };
        // A button is as high as the bar, so what is round is drawn on the picture in it.
        let (part, size, inner) = if out { ("", format!("min-width: {w}px; min-height: {h}px;"), "min-width: 0; min-height: 0;".to_string()) } else { (" > image", "min-width: 0; min-height: 0;".into(), format!("min-width: {w}px; min-height: {h}px;")) };
        format!("
{TOP} windowcontrols {{ border-spacing: {gap}px; }}
{TOP} windowcontrols.start {{ margin: 0; }}
{TOP} windowcontrols.end:not(.empty) {{ {edge} }}
{TOP} windowcontrols > button {{ {size} padding: 0; margin: 0; border-radius: 0; background: none; box-shadow: none; }}
{TOP} windowcontrols > button > image, {TOP} windowcontrols:hover > button > image, {TOP} windowcontrols:backdrop:not(:hover) > button > image {{ {inner} padding: 0; border-radius: {round}px; background: alpha(currentColor,{rest}); box-shadow: none; color: inherit; -gtk-icon-size: 16px; -gtk-icon-filter: none; }}
{TOP} windowcontrols:hover > button:hover{part} {{ background: alpha(currentColor,{hot}); }}
{TOP} windowcontrols:hover > button.close:hover{part} {{ background: {}; color: {}; }}
", close.0, close.1)
    } else {
        format!("
{TOP} button.titlebutton {{ min-width: {w}px; min-height: {h}px; padding: 0; margin: 0 {}px; border: none; border-radius: {round}px; box-shadow: none; text-shadow: none; background-image: none; background-color: alpha(currentColor,{rest}); color: inherit; -gtk-icon-transform: none; }}
{TOP} button.titlebutton:backdrop:not(:hover) {{ background-image: none; }}
{TOP} button.titlebutton:hover {{ background-image: none; background-color: alpha(currentColor,{hot}); color: inherit; -gtk-icon-transform: none; }}
{TOP} button.titlebutton.close:hover {{ background-color: {}; color: {}; }}
", if gap > 6 { 2 } else { 0 }, close.0, close.1)
    }
}
/// The three lights of macOS, with their signs only under the pointer
fn lights(gtk4: bool) -> String {
    let mut s = if gtk4 {
        format!("
{TOP} windowcontrols {{ border-spacing: 8px; }}
{TOP} windowcontrols:not(.empty) {{ margin: 0 7px; }}
{TOP} windowcontrols > button {{ min-width: 12px; min-height: 12px; padding: 0; margin: 0; background: none; box-shadow: none; }}
{TOP} windowcontrols > button > image {{ min-width: 12px; min-height: 12px; padding: 0; border-radius: 9999px; box-shadow: none; -gtk-icon-size: 8px; -gtk-icon-filter: opacity(0); }}
{TOP} windowcontrols:hover > button > image {{ color: rgba(0,0,0,0.6); -gtk-icon-filter: none; }}
{TOP} windowcontrols > button:active > image {{ filter: brightness(0.8); }}
{TOP} windowcontrols > button:disabled, {TOP} windowcontrols > button:disabled > image {{ opacity: 1; filter: none; }}
")
    } else {
        // Icons are always 16 px here, so the light is a gradient in the middle of the button.
        format!("
{TOP} button.titlebutton {{ min-width: 12px; min-height: 12px; padding: 0; margin: 0 -1px; border: none; border-radius: 9999px; box-shadow: none; text-shadow: none; background-color: transparent; color: transparent; -gtk-icon-shadow: none; -gtk-icon-transform: scale(0); }}
{TOP} button.titlebutton:hover {{ color: rgba(0,0,0,0.6); -gtk-icon-transform: scale(0.55); }}
")
    };
    let rest = "128,128,128,0.45";
    for (name, c) in [("close", "255,95,87,1"), ("minimize", "254,188,46,1"), ("maximize", "40,200,64,1")] {
        let clear = |c: &str| format!("rgba({},0)", c.rsplit_once(',').unwrap().0);
        let dot = |c: &str| format!("radial-gradient(circle 6px at center, rgba({c}) 0, rgba({c}) 5.5px, {} 6.5px)", clear(c));
        s += &if gtk4 {
            format!("{TOP} windowcontrols > button.{name} > image {{ background: rgba({c}); }}\n{TOP} windowcontrols:backdrop:not(:hover) > button.{name} > image {{ background: rgba({rest}); }}\n")
        } else {
            format!("{TOP} button.titlebutton.{name} {{ background-image: {}; }}\n{TOP} button.titlebutton.{name}:backdrop:not(:hover) {{ background-image: {}; }}\n", dot(c), dot(rest))
        };
    }
    s
}
/// The accent colours GNOME has a name for
const ACCENTS: [(&str, u32); 9] = [("blue", 0x3584e4), ("teal", 0x2190a4), ("green", 0x3a944a), ("yellow", 0xc88800), ("orange", 0xed5b00), ("red", 0xe62d42), ("pink", 0xd56199), ("purple", 0x9141ac), ("slate", 0x6f8396)];
/// The one closest to this colour, by hue; greys are slate
pub fn accent(c: Col) -> &'static str {
    let hue = |c: Col| {
        let (hi, lo) = (c.0.max(c.1).max(c.2), c.0.min(c.1).min(c.2));
        let d = hi - lo;
        let h = if d == 0. { 0. } else if hi == c.0 { ((c.1 - c.2) / d).rem_euclid(6.) } else if hi == c.1 { (c.2 - c.0) / d + 2. } else { (c.0 - c.1) / d + 4. };
        (h, if hi == 0. { 0. } else { d / hi })
    };
    let (h, full) = hue(c);
    if full < 0.2 {
        return "slate";
    }
    let far = |x: u32| { let d = (hue(Col::hex(x)).0 - h).abs(); d.min(6. - d) };
    ACCENTS[..8].iter().min_by(|a, b| far(a.1).total_cmp(&far(b.1))).unwrap().0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn follows() {
        let l = |id| layout(id, "theme");
        assert_eq!([l("macos"), l("fluent"), l("gnome"), l("omarchy")], ["close,minimize,maximize:", ":minimize,maximize,close", ":close", ":"]);
        assert_eq!([layout("macos", "right"), layout("fluent", "left"), layout("elementary", "right")], [":minimize,maximize,close", "close,minimize,maximize:", ":minimize,maximize,close"]);
        assert_eq!([0x0a84ff, 0xff375f, 0x34c759, 0xffd60a, 0x8e8e93].map(|c| accent(Col::hex(c))), ["blue", "red", "green", "yellow", "slate"]);
        for s in &crate::styles::STYLES {
            for v in [false, true] {
                let c = look(s.id, v);
                assert_eq!(c.matches('{').count(), c.matches('}').count());
            }
        }
    }
}
