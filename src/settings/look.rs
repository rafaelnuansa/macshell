//! Appearance
use super::Page;
use crate::{app::App, gfx::*, skins::SKINS, styles::STYLES, sys, ui::*};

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
    p.group("Style");
    let now = crate::styles::of(&p.a.store).id;
    p.tiles("Style", STYLES.iter().map(|s| s.name.to_string()).collect(), STYLES.iter().position(|s| s.id == now), (104., 66.), |_, ui, b, i| draw_style(ui, b, &STYLES[i]), |a, i| crate::styles::choose(a, STYLES[i].id)).words("os system macos material windows fluent gnome omarchy hyprland android chromeos ipad ios kde plasma ubuntu elementary");
    p.switch("Also arrange the bar, Dock and windows", "look.arrange", true).words("layout style").note("Each style keeps its own arrangement for when you come back");
    super::apptheme::follow(p);
    p.button("Arrangement of this style", "Reset", crate::styles::reset).words("layout default style");
    p.foot("The style is how things are built and where they are. Colours are separate, below.");
    p.group("Colours");
    let now = p.a.store.str("look", "theme", "macos").to_string();
    p.tiles("Colours", SKINS.iter().map(|s| s.name.to_string()).collect(), SKINS.iter().position(|s| s.id == now), (104., 62.), |a, ui, b, i| {
        let k = &SKINS[i];
        let own = if k.id == "custom" && a.store.str("look", "theme", "") == "custom" { Some(ui.th) } else { None };
        let c = if ui.th.light { k.light } else { k.dark };
        let (base, raised, ink, primary) = own.map_or((Col::hex(c.0), Col::hex(c.1), Col::hex(c.2), Col::hex(c.3)), |t| (t.base, t.raised, t.ink, t.primary));
        let round = ui.th.round;
        let q = |v: f32| v * round;
        ui.c.gradient(b, 8., primary.mix(base, 0.45), primary.mix(base, 0.8));
        ui.c.rect(r(b.x + 6., b.y + 6., b.w - 12., 8.), q(4.).min(4.), base);
        ui.c.rect(r(b.x + 10., b.y + 9., 14., 2.), 1., ink);
        ui.c.rect(r(b.right() - 20., b.y + 9., 10., 2.), 1., ink.a(0.6));
        let w = r(b.x + 14., b.y + 19., b.w - 28., b.h - 25.);
        soft(ui, w, q(7.), raised);
        if ui.th.line > 0. {
            border(ui, w, q(7.), if ui.th.kit == Kit::Omarchy { primary } else { ink.a(0.25) });
        }
        ui.c.rect(r(w.x + 8., w.y + 8., w.w * 0.5, 4.), 2., ink.a(0.85));
        ui.c.rect(r(w.x + 8., w.y + 16., w.w * 0.34, 4.), 2., ink.a(0.45));
        soft(ui, r(w.right() - 26., w.bottom() - 16., 18., 9.), q(4.).min(4.5), primary);
    }, |a, i| {
        choose_colors(a, SKINS[i].id);
    }).words("skin colors nord dracula gruvbox catppuccin tokyo material fluent matte kanagawa ristretto jade hackerman flexoki monokai github");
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
    }).or("look.accent", "theme".into()).then(recolor).words("color highlight").note("The first is the theme's own");
    let code = if now.starts_with('#') { now } else { String::new() };
    p.field("Own accent", &code, "#ff8800", |a, t| {
        let c = crate::skins::hex(&t);
        if c.is_none() && !t.trim().is_empty() {
            return crate::osd::toast(a, "Not a colour", "Write it like #ff8800", true);
        }
        a.set("look", "accent", c.map_or("theme".into(), |c| format!("#{:06x}", c.to_hex())).into());
        recolor(a);
    }).words("color hex code");
    p.group("Windows and panels");
    p.choice("Window buttons", "look.buttons", "theme", &[("theme", "Style"), ("left", "Left"), ("right", "Right")]).then(crate::apptheme::restyle).words("close traffic lights").note("Of macshell, and of apps when they follow the style");
    p.slide("Shadows", "look.shadow", 100., (0., 200., 25.), "%").words("panel depth").note("Under menus and popups");
    p.group("Shape");
    p.choice("Corners", "look.corners", "theme", &[("theme", "Style"), ("square", "Square"), ("small", "Small"), ("medium", "Medium"), ("large", "Large")]).words("round radius");
    p.choice("Edges", "look.edges", "theme", &[("theme", "Style"), ("none", "None"), ("thin", "Thin"), ("thick", "Thick")]).words("border line");
    p.slide("Transparency", "look.transparency", 25., (0., 60., 5.), "%").words("glass blur opacity").note("Of menus, panels and the Dock; 0 is solid");
    let fonts = p.a.s.settings.data.fonts.clone();
    p.group("Font");
    p.slide("Text size", "look.textSize", 100., (80., 125., 5.), "%").late().words("font size bigger smaller large small").note("Of all text in macshell; the bar has a size of its own on top");
    if !fonts.is_empty() {
        let mut names: Vec<String> = fonts.iter().map(|f| f.0.clone()).collect();
        names.dedup();
        let now = p.a.store.str("look", "font", "");
        let at = if now.is_empty() { Some(0) } else { names.iter().position(|n| n == now).map(|i| i + 1) };
        names.insert(0, "Default".into());
        p.choice_by("Interface font", names.clone(), at, move |a, i| {
            let name = if i == 0 { "" } else { &names[i] };
            a.set("look", "font", name.into());
        }).reset("look.font").then(|a| { crate::skins::apply_font(a); crate::notes::font_changed(a) }).words("typeface text family").note("Type in the open list to find one");
        p.foot("For macshell, its lock screen and login screen. Apps keep their own font.");
    }
    p.group("");
    p.link("Themes, icons and fonts of apps", "App Themes", |a| super::go(a, "apptheme")).words("gtk icons cursor");
}
/// A small desktop as this style builds it
fn draw_style(ui: &mut Ui, b: R, s: &crate::styles::Style) {
    let th = ui.th;
    let (win, ink, p) = (th.raised, th.ink, th.primary);
    let at = |x: f32, y: f32, w: f32, h: f32| r(b.x + x, b.y + y, w, h);
    ui.c.gradient(b, 8., p.mix(th.base, 0.5), p.mix(th.base, 0.85));
    let lines = |ui: &mut Ui, x: f32, y: f32| for (i, w) in [26., 18.].into_iter().enumerate() {
        ui.c.rect(at(x, y + i as f32 * 6., w, 3.), 0., ink.a(0.5));
    };
    // Bar (top, height, inset, corners), corners of the window, Dock (width, height, corners)
    let mini = match s.id {
        "ipados" => Some(((0., 5., 0., 0.), 9., (50., 11., 5.5))),
        "android17" => Some(((0., 5., 0., 0.), 12., (56., 12., 6.))),
        "chromeos" => Some(((56., 10., 0., 0.), 6., (0., 0., 0.))),
        "windows10" => Some(((57., 9., 0., 0.), 0., (0., 0., 0.))),
        "plasma" => Some(((53., 10., 4., 3.), 3., (0., 0., 0.))),
        "ubuntu" => Some(((0., 6., 0., 0.), 6., (62., 11., 3.))),
        "elementary" => Some(((0., 5., 0., 0.), 4., (40., 9., 2.))),
        _ => None,
    };
    if let Some(((y, h, pad, round), corner, (dw, dh, dr))) = mini {
        let dark = matches!(s.id, "windows10" | "ubuntu");
        let glass = if matches!(s.id, "ipados" | "android17" | "elementary") { 0.35 } else { 1. };
        soft(ui, at(pad, y, b.w - 2. * pad, h), round, if dark { Col::BLACK } else { th.base.a(glass) });
        let on = if dark { Col::WHITE } else { ink };
        let (wy, wh) = if y > 0. { (7., 41.) } else { (11., 38.) };
        soft(ui, at(17., wy, 70., wh), corner, win);
        lines(ui, 26., wy + 9.);
        soft(ui, at(56., wy + wh - 14., 23., 8.), corner.min(4.), p);
        if y > 0. {
            let x = if s.id == "chromeos" { 38. } else { pad + 4. };
            for i in 0..4 {
                soft(ui, at(x + i as f32 * 8., y + h / 2. - 2.5, 5., 5.), if s.id == "chromeos" { 2.5 } else { round.min(1.) }, if i == 0 { p } else { on.a(0.6) });
            }
        } else {
            soft(ui, at(if s.id == "ubuntu" { 45. } else { 5. }, 2., 13., 2.), 1., on.a(0.9));
            soft(ui, at(b.w - 15., 2., 10., 2.), 1., on.a(0.6));
            let dock = at((b.w - dw) / 2., 64. - dh, dw, dh);
            soft(ui, dock, dr, th.base.a(0.8));
            for i in 0..4 {
                soft(ui, r(dock.cx() - 17. + i as f32 * 9., dock.cy() - 3., 6., 6.), dr.min(3.), if i == 0 { p } else { ink.a(0.5) });
            }
        }
        return;
    }
    match s.kit {
        Kit::Mac => {
            ui.c.rect(at(0., 0., b.w, 6.), 0., th.base.a(0.6));
            soft(ui, at(18., 12., 68., 34.), 5., win);
            for (i, c) in [th.red, th.yellow, th.green].into_iter().enumerate() {
                soft(ui, at(23. + i as f32 * 6., 16., 4., 4.), 2., c);
            }
            lines(ui, 24., 27.);
            soft(ui, at(30., 53., 44., 9.), 4., th.base.a(0.75));
        }
        Kit::Material => {
            for (x, w) in [(5., 22.), (77., 22.)] {
                soft(ui, at(x, 5., w, 8.), 4., th.base);
            }
            soft(ui, at(16., 18., 72., 42.), 10., win);
            lines(ui, 26., 27.);
            soft(ui, at(54., 44., 26., 10.), 5., p);
        }
        Kit::Fluent => {
            soft(ui, at(18., 8., 68., 40.), 3., win);
            lines(ui, 25., 16.);
            soft(ui, at(58., 36., 22., 7.), 2., p);
            ui.c.rect(at(0., 56., b.w, 10.), 0., th.base);
            for i in 0..4 {
                soft(ui, at(37. + i as f32 * 8., 58.5, 5., 5.), 1., if i == 0 { p } else { ink.a(0.6) });
            }
        }
        Kit::Gnome => {
            ui.c.rect(at(0., 0., b.w, 7.), 0., Col::BLACK);
            soft(ui, at(45., 2.5, 14., 2.), 1., Col::WHITE);
            soft(ui, at(16., 14., 72., 44.), 7., win);
            soft(ui, at(16., 14., 72., 11.), 5., ink.a(0.1));
            soft(ui, at(79., 17., 5., 5.), 2.5, ink.a(0.4));
            lines(ui, 24., 32.);
        }
        Kit::Omarchy => {
            ui.c.rect(at(0., 0., b.w, 6.), 0., th.base);
            for i in 0..3 {
                soft(ui, at(5. + i as f32 * 6., 2., 2.5, 2.5), 0., ink.a(if i == 0 { 1. } else { 0.5 }));
            }
            soft(ui, at(46., 2.5, 12., 2.), 0., ink);
            for (x, y, w, h, c) in [(5., 11., 45., 50., p), (54., 11., 45., 23., ink.a(0.25)), (54., 38., 45., 23., ink.a(0.25))] {
                soft(ui, at(x, y, w, h), 0., th.base);
                border(ui, at(x, y, w, h), 0., c);
            }
            lines(ui, 11., 18.);
        }
    }
}
pub fn choose_colors(a: &mut App, id: &str) {
    // Settings from before styles take theirs from the theme.
    let style = crate::styles::of(&a.store).id;
    a.store.put("look", "style", style.into());
    // The theme brings its own.
    a.store.put("look", "accent", "theme".into());
    a.set("look", "theme", id.into());
    recolor(a);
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
