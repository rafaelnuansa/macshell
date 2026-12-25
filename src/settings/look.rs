//! Appearance
use super::Page;
use crate::{app::{App, run}, gfx::*, skins::SKINS, sys, ui::*};

pub fn appearance(p: &mut Page) {
    p.group("");
    let auto = p.a.store.bool("look", "auto", false);
    let at = if auto { 2 } else if p.a.theme.light { 0 } else { 1 };
    p.tiles("Appearance", ["Light", "Dark", "Auto"].map(String::from).to_vec(), Some(at), (104., 66.), |_, ui, b, i| {
        for (half, light) in [(0., i != 1), (0.5, false)] {
            // Auto is light on the left and dark on the right.
            if half > 0. && i != 2 {
                break;
            }
            let part = r(b.x + b.w * half, b.y, b.w * (1. - half), b.h);
            let old = ui.clip;
            ui.c.set_clip(Some((part, 0.)));
            ui.c.gradient(b, 9., Col::hex(if light { 0x9fc8f5 } else { 0x23364f }), Col::hex(if light { 0x5b9be8 } else { 0x101a2b }));
            let w = r(b.x + 20., b.y + 18., b.w - 32., b.h);
            ui.c.rect(w, 6., Col::hex(if light { 0xfbfbfd } else { 0x2a2a2d }));
            ui.c.rect(r(w.x + 6., w.y + 7., 16., 3.), 1.5, Col::hex(if light { 0x9a9ea6 } else { 0x8a8a90 }));
            ui.c.rect(r(w.x + 6., w.y + 18., w.w - 24., 5.), 2.5, Col::hex(if light { 0xd5d8de } else { 0x4b4b50 }));
            ui.c.rect(r(w.x + 6., w.y + 28., w.w - 44., 5.), 2.5, ui.th.primary);
            ui.c.set_clip(None);
            ui.clip = old;
        }
    }, |a, i| {
        a.set("look", "auto", (i == 2).into());
        if i == 2 {
            super::minute(a);
        } else {
            sys::set_light(a, i == 0);
        }
    }).words("dark mode light mode theme automatic");
    if auto {
        let hours: Vec<String> = (0..24).map(|h| format!("{h}:00")).collect();
        for (label, key, or) in [("Light from", "lightFrom", 420.), ("Dark from", "lightTo", 1140.)] {
            let now = (p.a.store.num("look", key, or) / 60.) as usize;
            p.choice_by(label, hours.clone(), Some(now), move |a, i| {
                a.set("look", key, (i * 60).into());
                super::minute(a);
            });
        }
    }
    p.group("Theme");
    let now = p.a.store.str("look", "theme", "macos").to_string();
    p.tiles("Theme", SKINS.iter().map(|s| s.name.to_string()).collect(), SKINS.iter().position(|s| s.id == now), (104., 62.), |a, ui, b, i| {
        let k = &SKINS[i];
        let own = if k.id == "custom" && a.store.str("look", "theme", "") == "custom" { Some(ui.th) } else { None };
        let c = if ui.th.light { k.light } else { k.dark };
        let (base, raised, ink, primary) = own.map_or((Col::hex(c.0), Col::hex(c.1), Col::hex(c.2), Col::hex(c.3)), |t| (t.base, t.raised, t.ink, t.primary));
        // In the theme's own corners, not those of the current one
        let q = |v: f32| v * k.round;
        ui.c.gradient(b, 8., primary.mix(base, 0.45), primary.mix(base, 0.8));
        ui.c.rect(r(b.x + 6., b.y + 6., b.w - 12., 8.), q(4.).min(4.), base);
        ui.c.rect(r(b.x + 10., b.y + 9., 14., 2.), 1., ink);
        ui.c.rect(r(b.right() - 20., b.y + 9., 10., 2.), 1., ink.a(0.6));
        let w = r(b.x + 14., b.y + 19., b.w - 28., b.h - 25.);
        soft(ui, w, q(7.), raised);
        if k.line > 0. {
            border(ui, w, q(7.), if k.glow { primary } else { ink.a(0.25) });
        }
        ui.c.rect(r(w.x + 8., w.y + 8., w.w * 0.5, 4.), 2., ink.a(0.85));
        ui.c.rect(r(w.x + 8., w.y + 16., w.w * 0.34, 4.), 2., ink.a(0.45));
        soft(ui, r(w.right() - 26., w.bottom() - 16., 18., 9.), q(4.).min(4.5), primary);
    }, |a, i| {
        a.set("look", "theme", SKINS[i].id.into());
        // The theme brings its own.
        a.set("look", "accent", "theme".into());
        recolor(a);
    }).words("skin colors nord dracula gruvbox catppuccin tokyo material fluent windows omarchy matte kanagawa");
    if now == "custom" {
        let of = |a: &App, k: &str, or: Col| Some(a.store.str("look", k, "").to_string()).filter(|s| !s.is_empty()).unwrap_or(format!("#{:06x}", or.to_hex()));
        let (base, ink) = (of(p.a, "customBase", p.a.theme.base), of(p.a, "customInk", p.a.theme.ink));
        super::shell::color(p, "Background", &base, |a, c| a.set("look", "customBase", c.into()));
        super::shell::color(p, "Text", &ink, |a, c| a.set("look", "customInk", c.into()));
    }
    let light = p.a.theme.light;
    let now = p.a.store.str("look", "accent", "theme").to_string();
    let k = crate::skins::find(p.a.store.str("look", "theme", "macos"));
    let mut dots = vec![Col::hex(if light { k.light.3 } else { k.dark.3 })];
    dots.extend(ACCENTS.iter().map(|c| Col::hex(if light { c.2 } else { c.1 })));
    let at = if now == "theme" { Some(0) } else { ACCENTS.iter().position(|c| c.0 == now).map(|i| i + 1) };
    p.dots("Accent colour", dots, at, |a, i| {
        a.set("look", "accent", i.checked_sub(1).map_or("theme", |i| ACCENTS[i].0).into());
        recolor(a);
    }).words("color highlight").note("The first is the theme's own");
    let code = if now.starts_with('#') { now } else { String::new() };
    p.field("Own accent", &code, "#ff8800", |a, t| {
        let c = crate::skins::hex(&t);
        if c.is_none() && !t.trim().is_empty() {
            return crate::osd::toast(a, "Not a colour", "Write it like #ff8800", true);
        }
        a.set("look", "accent", c.map_or("theme".into(), |c| format!("#{:06x}", c.to_hex())).into());
        recolor(a);
    }).words("color hex code");
    p.group("Controls");
    p.choice("Switches, sliders and buttons", "look.controls", "theme", &[("theme", "Theme"), ("macos", "macOS"), ("material", "Material"), ("fluent", "Fluent"), ("gnome", "GNOME"), ("omarchy", "Omarchy")]).words("widgets style material macos gnome omarchy fluent");
    p.choice("Window buttons", "look.buttons", "theme", &[("theme", "Theme"), ("left", "Left"), ("right", "Right")]).words("close traffic lights");
    p.slide("Shadows", "look.shadow", 100., (0., 200., 25.), "%").words("panel depth").note("Under menus and popups");
    p.group("Shape");
    p.choice("Corners", "look.corners", "theme", &[("theme", "Theme"), ("square", "Square"), ("small", "Small"), ("medium", "Medium"), ("large", "Large")]).words("round radius");
    p.choice("Edges", "look.edges", "theme", &[("theme", "Theme"), ("none", "None"), ("thin", "Thin"), ("thick", "Thick")]).words("border line");
    p.slide("Transparency", "look.transparency", 25., (0., 60., 5.), "%").words("glass blur opacity").note("Of menus, panels and the Dock; 0 is solid");
    p.switch("Reduce motion", "look.reduceMotion", false).words("animation").note("No sliding, growing or fading");
    let fonts = p.a.s.settings.data.fonts.clone();
    if !fonts.is_empty() {
        p.group("Font");
        let mut names: Vec<String> = fonts.iter().map(|f| f.0.clone()).collect();
        names.dedup();
        let now = p.a.store.str("look", "font", "");
        let at = if now.is_empty() { Some(0) } else { names.iter().position(|n| n == now).map(|i| i + 1) };
        names.insert(0, "Default".into());
        p.choice_by("Interface font", names.clone(), at, move |a, i| {
            let name = if i == 0 { "" } else { &names[i] };
            a.gfx().text.set_family(name, &fonts);
            crate::notes::font_changed(a);
            a.set("look", "font", name.into());
        }).words("typeface text family").note("Type in the open list to find one");
        p.foot("For macshell, its lock screen and login screen. Apps keep their own font.");
    }
    let themes = p.a.s.settings.data.themes.clone();
    if !themes.is_empty() {
        p.group("Icons");
        let now = p.a.store.get("look", "icons").as_str().map(String::from);
        let at = now.map_or(Some(0), |n| themes.iter().position(|t| *t == n).map(|i| i + 1));
        let mut names = vec!["Follows light and dark".to_string()];
        names.extend(themes.iter().cloned());
        p.choice_by("Icon theme", names, at, move |a, i| {
            let own = i.checked_sub(1).map(|i| themes[i].clone());
            a.set("look", "icons", own.clone().into());
            let icons = &mut a.gfx().icons;
            icons.theme = own.clone();
            icons.forget();
            let name = own.unwrap_or(if a.theme.light { crate::icons::LIGHT } else { crate::icons::DARK }.into());
            run(&["gsettings", "set", "org.gnome.desktop.interface", "icon-theme", &name]);
            a.redraw_all();
        });
        p.foot("Also used by GTK apps.");
    }
}
/// The ring around windows has the accent colour.
fn recolor(a: &mut App) {
    if a.store.num("windows", "ring", 0.) > 0. {
        super::system::write_windows(a);
    }
}
/// A box whose corners the current theme does not change
fn soft(ui: &mut Ui, b: R, radius: f32, c: Col) {
    if let Some(p) = rrect(b, radius) {
        ui.c.path(&p, c);
    }
}
fn border(ui: &mut Ui, b: R, radius: f32, c: Col) {
    if let Some(p) = rrect(b.inset(0.5), radius) {
        ui.c.stroke(&p, 1., c);
    }
}
/// Installed fonts, and icon themes that hold app icons, not only cursors
pub fn load_themes(a: &mut App, on: bool) {
    if !on {
        return;
    }
    a.bg(|| {
        let mut v: Vec<String> = crate::icons::dirs().iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().filter(|e| {
            let t = std::fs::read_to_string(e.path().join("index.theme")).unwrap_or_default();
            t.lines().any(|l| l.starts_with("Directories=") && l.contains("apps")) && !t.contains("Hidden=true")
        }).map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n != "hicolor" && n != "locolor").collect();
        v.sort_by_key(|n| n.to_lowercase());
        v.dedup();
        (v, families())
    }, |a, (v, fonts)| {
        (a.s.settings.data.themes, a.s.settings.data.fonts) = (v, fonts);
        a.redraw("settings");
    });
}
