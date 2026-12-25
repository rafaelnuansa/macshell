//! Appearance
use super::Page;
use crate::{app::{App, run}, gfx::*, sys, ui::*};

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
            for (n, c) in [0xff5f57, 0xfebc2e, 0x28c840].into_iter().enumerate() {
                ui.c.rect(r(w.x + 6. + n as f32 * 7., w.y + 6., 4.5, 4.5), 2.3, Col::hex(c));
            }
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
    p.group("");
    let light = p.a.theme.light;
    let now = p.a.store.str("look", "accent", "blue");
    p.dots("Accent colour", ACCENTS.iter().map(|c| Col::hex(if light { c.2 } else { c.1 })).collect(), ACCENTS.iter().position(|c| c.0 == now), |a, i| a.set("look", "accent", ACCENTS[i].0.into())).words("color highlight");
    p.slide("Transparency", "look.transparency", 25., (0., 60., 5.), "%").words("glass blur opacity").note("Of menus, panels and the Dock; 0 is solid");
    p.switch("Reduce motion", "look.reduceMotion", false).words("animation").note("No sliding, growing or fading");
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
/// Icon themes that hold app icons, not only cursors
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
        v
    }, |a, v| {
        a.s.settings.data.themes = v;
        a.redraw("settings");
    });
}
