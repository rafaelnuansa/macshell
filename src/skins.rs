//! The colour themes, dark and light. Shapes come from the style, in `styles`.
use crate::{gfx::*, store::Store, ui::{ACCENTS, Icons, Kit, Theme}};

/// Window, raised surface, text, accent
type Colors = (u32, u32, u32, u32);
pub struct Skin {
    pub id: &'static str,
    pub name: &'static str,
    pub dark: Colors,
    pub light: Colors,
}
const fn skin(id: &'static str, name: &'static str, dark: Colors, light: Colors) -> Skin {
    Skin { id, name, dark, light }
}
pub static SKINS: [Skin; 31] = [
    skin("macos", "macOS", (0x1e1e20, 0x29292d, 0xf5f5f7, 0x0a84ff), (0xf2f2f5, 0xf7f7f9, 0x1d1d1f, 0x007aff)),
    skin("fluent", "Fluent", (0x202020, 0x2d2d2d, 0xffffff, 0x60cdff), (0xf3f3f3, 0xfcfcfc, 0x1a1a1a, 0x005fb8)),
    skin("material", "Material", (0x1c1b1f, 0x2b2930, 0xe6e1e5, 0xd0bcff), (0xfef7ff, 0xf3edf7, 0x1d1b20, 0x6750a4)),
    skin("adwaita", "Adwaita", (0x242424, 0x303030, 0xffffff, 0x3584e4), (0xfafafa, 0xffffff, 0x2e3436, 0x3584e4)),
    skin("breeze", "Breeze", (0x1b1e20, 0x2a2e32, 0xfcfcfc, 0x3daee9), (0xeff0f1, 0xfcfcfc, 0x232629, 0x2980b9)),
    skin("nord", "Nord", (0x2e3440, 0x3b4252, 0xeceff4, 0x88c0d0), (0xe5e9f0, 0xeceff4, 0x2e3440, 0x5e81ac)),
    skin("catppuccin", "Catppuccin", (0x1e1e2e, 0x313244, 0xcdd6f4, 0xcba6f7), (0xeff1f5, 0xe6e9ef, 0x4c4f69, 0x8839ef)),
    skin("dracula", "Dracula", (0x282a36, 0x343746, 0xf8f8f2, 0xbd93f9), (0xfffbeb, 0xefeddc, 0x1f1f1f, 0x644ac9)),
    skin("gruvbox", "Gruvbox", (0x282828, 0x3c3836, 0xebdbb2, 0xfabd2f), (0xfbf1c7, 0xf2e5bc, 0x3c3836, 0xaf3a03)),
    skin("tokyo", "Tokyo Night", (0x1a1b26, 0x24283b, 0xc0caf5, 0x7aa2f7), (0xe1e2e7, 0xeceef5, 0x343b58, 0x2e7de9)),
    skin("rosepine", "Rosé Pine", (0x191724, 0x26233a, 0xe0def4, 0xebbcba), (0xfaf4ed, 0xfffaf3, 0x575279, 0xb4637a)),
    skin("everforest", "Everforest", (0x2d353b, 0x3d484d, 0xd3c6aa, 0xa7c080), (0xfdf6e3, 0xf4f0d9, 0x5c6a72, 0x6f8600)),
    skin("solarized", "Solarized", (0x002b36, 0x073642, 0xeee8d5, 0x268bd2), (0xfdf6e3, 0xeee8d5, 0x586e75, 0x268bd2)),
    skin("ocean", "Ocean", (0x0b1d2a, 0x12303f, 0xe3f4f7, 0x2dd4bf), (0xeef7f9, 0xffffff, 0x0f2f3b, 0x0d8f84)),
    skin("neon", "Neon", (0x0b0614, 0x1a0f2e, 0xf5e9ff, 0xff2bd6), (0xfdf0ff, 0xffffff, 0x2a0b3d, 0xc400a5)),
    skin("terminal", "Terminal", (0x050805, 0x0d140d, 0x9dffb3, 0x33ff66), (0xf2f7ef, 0xffffff, 0x123a1c, 0x1b8a3a)),
    skin("paper", "Paper", (0x2a2621, 0x38332c, 0xefe6d5, 0xd9a066), (0xf6efe0, 0xfffaf0, 0x3b3228, 0xa8541a)),
    skin("mono", "Monochrome", (0x0c0c0c, 0x1a1a1a, 0xffffff, 0xffffff), (0xffffff, 0xf2f2f2, 0x000000, 0x000000)),
    skin("contrast", "High Contrast", (0x000000, 0x000000, 0xffffff, 0xffe100), (0xffffff, 0xffffff, 0x000000, 0x0033cc)),
    skin("matte", "Matte Black", (0x121212, 0x1e1e1e, 0xbebebe, 0xe68e0d), (0xf2f0ec, 0xffffff, 0x222222, 0xa85f00)),
    skin("kanagawa", "Kanagawa", (0x1f1f28, 0x2a2a37, 0xdcd7ba, 0x7e9cd8), (0xf2ecbc, 0xf7f3d4, 0x545464, 0x4d699b)),
    skin("ristretto", "Ristretto", (0x2c2525, 0x3a3131, 0xe6d9db, 0xf38d70), (0xf7efe9, 0xfffaf6, 0x3d2f2c, 0xb4482a)),
    skin("jade", "Osaka Jade", (0x111c18, 0x1d2c26, 0xc1c497, 0x71cead), (0xeef5ef, 0xffffff, 0x1d3329, 0x2c7a5b)),
    skin("hackerman", "Hackerman", (0x0b0c16, 0x171a2b, 0xddf7ff, 0x82fb9c), (0xeef6f3, 0xffffff, 0x12202a, 0x14783a)),
    skin("ethereal", "Ethereal", (0x060b1e, 0x131a35, 0xffcead, 0x7d82d9), (0xfaf3ee, 0xffffff, 0x2b2f55, 0x4b51b8)),
    skin("flexoki", "Flexoki", (0x100f0f, 0x1c1b1a, 0xcecdc3, 0x4385be), (0xfffcf0, 0xf2f0e5, 0x100f0f, 0x205ea6)),
    skin("miasma", "Miasma", (0x222222, 0x2f2f2f, 0xc2c2b0, 0xc9a554), (0xf1efe3, 0xfbfaf2, 0x35352b, 0x685742)),
    skin("onedark", "One Dark", (0x282c34, 0x353b45, 0xd7dae0, 0x61afef), (0xfafafa, 0xffffff, 0x383a42, 0x4078f2)),
    skin("monokai", "Monokai", (0x272822, 0x3a3b33, 0xf8f8f2, 0xa6e22e), (0xfafaf5, 0xffffff, 0x2c2b27, 0x5c7f00)),
    skin("github", "GitHub", (0x0d1117, 0x161b22, 0xe6edf3, 0x2f81f7), (0xffffff, 0xf6f8fa, 0x1f2328, 0x0969da)),
    // The colours come from the settings.
    skin("custom", "Your Own", (0x1e1e20, 0x29292d, 0xf5f5f7, 0x0a84ff), (0xf2f2f5, 0xf7f7f9, 0x1d1d1f, 0x007aff)),
];
pub fn find(id: &str) -> &'static Skin {
    // Omarchy was a theme before it was a style; these are its colours.
    let id = if id == "omarchy" { "tokyo" } else { id };
    SKINS.iter().find(|s| s.id == id).unwrap_or(&SKINS[0])
}
/// "#ff8800" or "ff8800"
/// A colour as the settings name it: "text", "accent" or a code
pub fn tone(th: &Theme, name: &str) -> Option<Col> {
    match name { "text" => Some(th.ink), "accent" => Some(th.primary), c => hex(c) }
}
pub fn hex(s: &str) -> Option<Col> {
    let h = s.trim().trim_start_matches('#');
    (h.len() == 6).then(|| u32::from_str_radix(h, 16).ok().map(Col::hex)).flatten()
}
/// The theme of the settings, in its dark or light colours
pub fn theme(s: &Store, light: bool) -> Theme {
    let k = find(s.str("look", "theme", "macos"));
    let st = crate::styles::of(s);
    let c = if light { k.light } else { k.dark };
    let (mut base, mut raised, mut ink, mut primary) = (Col::hex(c.0), Col::hex(c.1), Col::hex(c.2), Col::hex(c.3));
    let mut light = light;
    if k.id == "custom" {
        base = hex(s.str("look", "customBase", "")).unwrap_or(base);
        ink = hex(s.str("look", "customInk", "")).unwrap_or(ink);
        light = base.brightness() > 0.5;
        // Text nobody could read
        if (ink.brightness() - base.brightness()).abs() < 0.25 {
            ink = if light { Col::BLACK } else { Col::WHITE };
        }
        raised = base.mix(ink, if light { 0.02 } else { 0.07 });
    }
    let accent = s.str("look", "accent", "theme");
    if let Some(a) = ACCENTS.iter().find(|a| a.0 == accent) {
        primary = Col::hex(if light { a.2 } else { a.1 });
    } else if let Some(c) = hex(accent) {
        primary = c;
    }
    let mac = k.id == "macos";
    let mut glass = if mac { if light { Col(0.97, 0.97, 0.98, st.glass.max(0.78)) } else { Col(0.12, 0.12, 0.135, st.glass) } } else if st.id == "android17" { base.mix(primary, 0.1).a(st.glass) } else { base.a(st.glass) };
    // 25 is the look it is designed for, 0 is opaque
    glass.3 = (1. - (1. - glass.3) * s.num("look", "transparency", 25.) as f32 / 25.).clamp(0.05, 1.);
    // Without blur the text behind shows through sharp and makes menus unreadable.
    if s.num("windows", "blur", 3.) == 0. {
        glass.3 = glass.3.max(0.96);
    }
    let line = match s.str("look", "edges", "theme") { "none" => 0., "thin" => 1., "thick" => 2., _ if k.id == "contrast" => 2., _ => st.line };
    let edge = if line == 0. { Col::CLEAR } else if k.id == "contrast" { ink } else if st.kit == Kit::Omarchy { primary.a(0.9) } else if light { Col::BLACK.a(0.14) } else { Col::WHITE.a(0.17) };
    let kit = st.kit;
    Theme {
        kit,
        left: match s.str("look", "buttons", "theme") { "left" => true, "right" => false, _ => kit == Kit::Mac },
        shadow: s.num("look", "shadow", 100.) as f32 / 100.,
        light,
        calm: s.bool("look", "reduceMotion", false),
        bold: st.id == "android17",
        style: st.id,
        icons: match s.str("look", "glyphs", "theme") { "outline" => Icons::Outline, "filled" => Icons::Filled, "nerd" => Icons::Nerd, _ if st.kit == Kit::Omarchy => Icons::Nerd, _ => Icons::Outline },
        ink,
        primary,
        on: on(primary),
        red: Col::hex(if light { 0xff3b30 } else { 0xff453a }),
        green: Col::hex(if light { 0x28cd41 } else { 0x30d158 }),
        yellow: Col::hex(if light { 0xffcc00 } else { 0xffd60a }),
        base,
        raised,
        side: if mac { if light { Col(0.92, 0.92, 0.935, 0.88) } else { Col(0.155, 0.155, 0.165, 0.86) } } else { base.mix(ink, 0.05).a(glass.3.max(0.86)) },
        bar: if mac { if light { Col::WHITE } else { Col(0.07, 0.07, 0.08, 1.) } } else { base },
        glass,
        edge,
        line,
        card: if light { Col::WHITE.a(0.55) } else { ink.a(0.09) },
        round: match s.str("look", "corners", "theme") { "square" => 0., "small" => 0.45, "medium" => 1., "large" => 1.5, _ => st.round },
    }
}
/// The font of the settings; Omarchy is monospace without one. Empty: the usual one.
pub fn apply_font(a: &mut crate::app::App) {
    let chosen = a.store.str("look", "font", "").to_string();
    if chosen.is_empty() && a.theme.kit != Kit::Omarchy {
        return a.gfx().text.set_family("", &[]);
    }
    let all = families();
    let name = if chosen.is_empty() {
        ["JetBrainsMono Nerd Font", "JetBrains Mono", "CaskaydiaMono Nerd Font", "CaskaydiaCove Nerd Font", "MesloLGS Nerd Font", "Maple Mono NF", "Hack", "DejaVu Sans Mono"].into_iter().find(|n| all.iter().any(|f| f.0 == *n)).unwrap_or("").to_string()
    } else {
        chosen
    };
    a.gfx().text.set_family(&name, &all);
}
/// Text on this colour
pub fn on(c: Col) -> Col {
    if c.brightness() > 0.69 { Col::hex(0x16161a) } else { Col::WHITE }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readable() {
        for k in &SKINS {
            for c in [k.dark, k.light] {
                let (b, r, i, p) = (Col::hex(c.0), Col::hex(c.1), Col::hex(c.2), Col::hex(c.3));
                assert!((b.brightness() - i.brightness()).abs() > 0.4 && (r.brightness() - i.brightness()).abs() > 0.4, "text of {}", k.name);
                assert!((p.brightness() - on(p).brightness()).abs() > 0.25, "accent of {}", k.name);
            }
            assert!(k.dark.0 != k.light.0 && SKINS.iter().filter(|s| s.id == k.id).count() == 1);
        }
        assert_eq!((hex("#ff8800"), hex("zz"), hex("#fff")), (Some(Col::hex(0xff8800)), None, None));
    }
}
