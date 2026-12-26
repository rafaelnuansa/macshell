//! Terminals: how they look
use super::Page;
use crate::{app::App, gfx::*, terminals::{self, preset}, ui::*};
use serde_json::json;

/// A small terminal as it will look
fn preview(a: &mut App, ui: &mut Ui, b: R) {
    let l = terminals::look(a);
    let th = ui.th;
    let c = l.colors.unwrap_or_else(|| terminals::look_of_theme(&th));
    ui.c.gradient(b, 10., Col::hex(0x5b6ee1), Col::hex(0xc061cb));
    let w = b.inset(12.);
    ui.c.rect(w, 8., c.back.a(l.opacity));
    ui.c.border(w, 8., 1., th.ink.a(0.12));
    let p = (l.pad * 0.7).clamp(4., 24.);
    let z = if l.size > 0. { l.size.clamp(9., 15.) } else { 12. };
    let f = font(z).mono();
    let (x, mut y) = (w.x + p, w.y + p);
    let mut line = |ui: &mut Ui, parts: &[(&str, Col)]| {
        let mut x = x;
        for (t, c) in parts {
            let tw = ui.width(t, f);
            ui.text(r(x, y, tw + 2., z * 1.4), t, f.color(*c), Al::Left);
            x += tw;
        }
        y += z * 1.45;
        (x, y - z * 1.45)
    };
    line(ui, &[("me", c.all[10]), ("@", c.ink), ("home ", c.all[12]), ("~/code ", c.all[14]), ("git:", c.all[13]), ("main", c.all[11])]);
    line(ui, &[("$ cargo ", c.ink), ("test", c.all[2]), ("   ok", c.all[10]), ("   1 failed", c.all[9])]);
    let (cx, cy) = line(ui, &[("$ ", c.ink)]);
    let k = z * 0.6;
    let q = match l.cursor.as_str() { "beam" => r(cx, cy + 1., 2., z * 1.25), "underline" => r(cx, cy + z * 1.2, k, 2.), _ => r(cx, cy + 1., k, z * 1.25) };
    ui.c.rect(q, 0., c.mark);
    // The palette
    for i in 0..16 {
        ui.c.rect(r(w.right() - 14. - 8. * 13. + 13. * (i % 8) as f32, w.bottom() - 32. + 13. * (i / 8) as f32, 10., 10.), 3., c.all[i]);
    }
}
pub fn page(p: &mut Page) {
    let on = p.a.store.bool("term", "on", false);
    p.group("");
    p.switch("Style terminals", "term.on", false).then(terminals::apply).words("alacritty kitty foot ghostty wezterm console").note("Colours, font, space and cursor as in the style; switching this off gives you your own back");
    p.custom("Preview", |_, _| 158., preview);
    p.group("Look");
    let mut l = vec![("theme", "As the desktop")];
    l.extend(crate::styles::STYLES.iter().map(|s| (s.id, s.name)));
    p.choice("Style", "term.style", "theme", &l).words("macos ubuntu windows gnome omarchy");
    p.choice("Colours", "term.colors", "style", &[("style", "Of the style"), ("theme", "Of the theme"), ("keep", "Mine")]).words("palette ansi").note("Material and Omarchy always take those of the theme");
    let d = preset(terminals::style(p.a));
    p.slide("Opacity", "term.opacity", d.opacity, (40., 100., 2.), "%").words("transparent");
    p.slide("Space around the text", "term.pad", d.pad, (0., 40., 2.), " px").words("padding margin");
    p.choice("Title bar", "term.title", "keep", &[("keep", "As it is"), ("show", "Show"), ("hide", "Hide")]).words("decorations window");
    p.group("Text");
    let mut names: Vec<String> = p.a.s.settings.data.fonts.iter().map(|f| f.0.clone()).filter(|n| super::apptheme::is_mono(n)).collect();
    names.dedup();
    let now = p.a.store.str("term", "font", "style").to_string();
    let at = match now.as_str() { "style" => Some(0), "keep" => Some(1), n => names.iter().position(|x| x == n).map(|i| i + 2) };
    let shown = ["Of the style".to_string(), "Mine".into()].into_iter().chain(names.iter().cloned()).collect();
    p.choice_by("Font", shown, at, move |a, i| a.set("term", "font", match i { 0 => "style", 1 => "keep", i => &names[i - 2] }.into())).reset("term.font").words("typeface monospace").note("Of the style, when that font is installed");
    let sizes: Vec<(f64, String)> = std::iter::once((0., "Mine".into())).chain((8..=20).map(|n| (n as f64, format!("{n} pt")))).collect();
    let sizes: Vec<(f64, &str)> = sizes.iter().map(|s| (s.0, s.1.as_str())).collect();
    p.pick("Size", "term.size", 0., &sizes).words("font text");
    p.choice("Cursor", "term.cursor", "style", &[("style", "Of the style"), ("block", "Block"), ("beam", "Line"), ("underline", "Underline")]).words("shape caret");
    p.switch("Blinking cursor", "term.blink", d.blink);
    p.group("Terminals");
    for (id, name) in terminals::found() {
        let skip: Vec<String> = p.a.store.get("term", "skip").as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).filter(|s| s != id).collect();
        p.switch_by(name, terminals::wanted(p.a, id), move |a, on| {
            let mut l = skip.clone();
            if !on {
                l.push(id.into());
            }
            a.set("term", "skip", json!(l));
            terminals::apply(a);
        }).off(!on).words("terminal app");
    }
    p.foot("Adds one line to the config of each, which reads a file of macshell. In alacritty.toml, lines that say otherwise become comments until you switch this off.");
}
