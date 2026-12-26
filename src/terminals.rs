//! How terminals look: colours, font, space and cursor of each style, for Alacritty, kitty, foot,
//! Ghostty and WezTerm. Each gets a file of ours, and one line in its own config that reads it.
use crate::{app::{App, output}, apps, apptheme::{self, config, own, with_import, without_import, write}, gfx::Col, ui::Theme};
use smithay_client_toolkit::reexports::calloop::RegistrationToken;
use std::{fs, io, path::{Path, PathBuf}};

/// Command and name
pub const ALL: [(&str, &str); 5] = [("alacritty", "Alacritty"), ("kitty", "kitty"), ("foot", "foot"), ("ghostty", "Ghostty"), ("wezterm", "WezTerm")];
#[derive(Default)]
pub struct State {
    wait: Option<RegistrationToken>,
}

/// What a style brings; the settings `term.*` go before it.
pub struct Preset {
    /// The first of these that is installed
    pub fonts: &'static [&'static str],
    pub pad: f32,
    pub opacity: f32,
    /// "block", "beam" or "underline"
    pub cursor: &'static str,
    pub blink: bool,
    /// Tabs of kitty
    tabs: &'static str,
}
pub fn preset(style: &str) -> Preset {
    let p = |fonts, pad, opacity, cursor, blink, tabs| Preset { fonts, pad, opacity, cursor, blink, tabs };
    match style {
        "material" | "android17" => p(&["Roboto Mono", "Google Sans Code", "JetBrains Mono"], 18., 100., "beam", true, "slant"),
        "chromeos" => p(&["Noto Sans Mono", "Roboto Mono"], 12., 100., "block", true, "slant"),
        "fluent" => p(&["Cascadia Mono", "Cascadia Code", "CaskaydiaMono Nerd Font", "Consolas"], 10., 92., "beam", true, "fade"),
        "windows10" => p(&["Consolas", "Cascadia Mono", "CaskaydiaMono Nerd Font"], 4., 100., "underline", true, "separator"),
        "plasma" => p(&["Hack", "Hack Nerd Font"], 6., 96., "block", true, "powerline"),
        "gnome" => p(&["Adwaita Mono", "Source Code Pro"], 12., 100., "block", true, "slant"),
        "ubuntu" => p(&["Ubuntu Mono", "UbuntuMono Nerd Font", "Ubuntu Sans Mono"], 8., 100., "block", true, "slant"),
        "elementary" => p(&["Roboto Mono", "Noto Sans Mono"], 12., 95., "beam", true, "fade"),
        "omarchy" => p(&["JetBrainsMono Nerd Font", "CaskaydiaMono Nerd Font", "JetBrains Mono"], 14., 95., "block", false, "powerline"),
        "ipados" => p(&["SF Mono", "Menlo", "MesloLGS Nerd Font"], 20., 88., "beam", true, "slant"),
        _ => p(&["SF Mono", "Menlo", "MesloLGS Nerd Font"], 14., 92., "block", false, "slant"),
    }
}
/// Dark and light background and text, and the 16 colours
type Palette = ((u32, u32), (u32, u32), [u32; 16]);
/// Of the terminal that system comes with; None: the theme's own colours fit better
fn palette(style: &str) -> Option<Palette> {
    const GNOME: [u32; 16] = [0x241f31, 0xc01c28, 0x2ec27e, 0xf5c211, 0x1e78e4, 0x9841bb, 0x0ab9dc, 0xc0bfbc, 0x5e5c64, 0xed333b, 0x57e389, 0xf8e45c, 0x51a1ff, 0xc061cb, 0x4fd2fd, 0xf6f5f4];
    Some(match style {
        "macos" | "ipados" => ((0x1e1e1e, 0xf5f5f7), (0xffffff, 0x1d1d1f), [0x1a1a1a, 0xcc372e, 0x26a439, 0xcdac08, 0x0869cb, 0x9647bf, 0x479ec2, 0x98989d, 0x464646, 0xff453a, 0x32d74b, 0xffd60a, 0x0a84ff, 0xbf5af2, 0x76d6ff, 0xffffff]),
        "chromeos" => ((0x202124, 0xe8eaed), (0xffffff, 0x202124), [0x3c4043, 0xf28b82, 0x81c995, 0xfdd663, 0x8ab4f8, 0xc58af9, 0x78d9ec, 0xe8eaed, 0x5f6368, 0xf6aea9, 0xa8dab5, 0xfde293, 0xaecbfa, 0xd7aefb, 0xa1e4f2, 0xffffff]),
        "fluent" | "windows10" => ((0x0c0c0c, 0xcccccc), (0xffffff, 0x0c0c0c), [0x0c0c0c, 0xc50f1f, 0x13a10e, 0xc19c00, 0x0037da, 0x881798, 0x3a96dd, 0xcccccc, 0x767676, 0xe74856, 0x16c60c, 0xf9f1a5, 0x3b78ff, 0xb4009e, 0x61d6d6, 0xf2f2f2]),
        "plasma" => ((0x232627, 0xfcfcfc), (0xffffff, 0x232627), [0x232627, 0xed1515, 0x11d116, 0xf67400, 0x1d99f3, 0x9b59b6, 0x1abc9c, 0xfcfcfc, 0x7f8c8d, 0xc0392b, 0x1cdc9a, 0xfdbc4b, 0x3daee9, 0x8e44ad, 0x16a085, 0xffffff]),
        "gnome" => ((0x1d1d20, 0xffffff), (0xffffff, 0x2e2e32), GNOME),
        "ubuntu" => ((0x300a24, 0xffffff), (0xffffff, 0x300a24), [0x171421, 0xc01c28, 0x26a269, 0xa2734c, 0x12488b, 0xa347ba, 0x2aa1b3, 0xd0cfcc, 0x5e5c64, 0xf66151, 0x33da7a, 0xe9ad0c, 0x2a7bde, 0xc061cb, 0x33c7de, 0xffffff]),
        "elementary" => ((0x252e32, 0x94a3a5), (0xfdf6e3, 0x586e75), [0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5, 0x586e75, 0xcb4b16, 0x9fb318, 0xd3a41c, 0x4aa8ea, 0xe35b9d, 0x4fc4ba, 0xfdf6e3]),
        _ => return None,
    })
}
pub fn look_of_theme(t: &Theme) -> Colors {
    colors(t, None)
}
/// Everything the files need, decided
#[derive(Clone, Debug)]
pub struct Look {
    /// None: the user's own colours stay
    pub colors: Option<Colors>,
    /// Families to try, "" for the user's own
    fonts: Vec<String>,
    /// 0: the user's own
    pub size: f32,
    pub pad: f32,
    pub opacity: f32,
    pub cursor: String,
    pub blink: bool,
    /// None: as it is
    title: Option<bool>,
    tabs: &'static str,
}
#[derive(Clone, Copy, Debug)]
pub struct Colors {
    pub back: Col,
    pub ink: Col,
    /// Cursor and selection
    pub mark: Col,
    on: Col,
    pub all: [Col; 16],
}
pub fn style(a: &App) -> &'static str {
    let own = a.store.str("term", "style", "theme");
    crate::styles::STYLES.iter().find(|s| s.id == own).map_or(a.theme.style, |s| s.id)
}
fn colors(t: &Theme, p: Option<Palette>) -> Colors {
    let Some((dark, light, all)) = p else {
        let c = apptheme::terminal_colors(t);
        return Colors { back: t.base, ink: t.ink, mark: t.primary, on: t.on, all: c };
    };
    let (back, ink) = if t.light { light } else { dark };
    let all = std::array::from_fn(|i| {
        let c = Col::hex(all[i]);
        // Made for a dark ground; on a light one the colours need more weight. White stays readable too.
        match i { _ if !t.light => c, 0 | 8 => c, 7 | 15 => c.mix(Col::BLACK, 0.45), _ => c.mix(Col::BLACK, 0.22) }
    });
    Colors { back: Col::hex(back), ink: Col::hex(ink), mark: t.primary, on: t.on, all }
}
pub fn look(a: &App) -> Look {
    let id = style(a);
    let p = preset(id);
    let s = &a.store;
    let num = |k: &str, or: f32| s.num("term", k, or as f64) as f32;
    let font = s.str("term", "font", "style");
    Look {
        colors: match s.str("term", "colors", "style") { "keep" => None, "theme" => Some(colors(&a.theme, None)), _ => Some(colors(&a.theme, palette(id))) },
        fonts: match font { "style" => p.fonts.iter().map(|f| f.to_string()).collect(), "keep" => vec![], f => vec![f.into()] },
        size: num("size", 0.), pad: num("pad", p.pad), opacity: num("opacity", p.opacity) / 100.,
        cursor: match s.str("term", "cursor", "style") { "style" => p.cursor, c => c }.into(),
        blink: s.bool("term", "blink", p.blink),
        title: match s.str("term", "title", "keep") { "show" => Some(true), "hide" => Some(false), _ => None },
        tabs: p.tabs,
    }
}

// ---- their files
fn hex(c: Col) -> String {
    format!("#{:06x}", c.to_hex())
}
const HEAD: &str = "Written by macshell, see Settings, Terminals";
/// `font`: installed, or empty
fn text(app: &str, l: &Look, font: &str) -> String {
    let mut t = String::new();
    let mut put = |s: String| { t += &s; t.push('\n') };
    let beam = l.cursor == "beam";
    match app {
        "alacritty" => {
            put(format!("# {HEAD}"));
            if let Some(c) = &l.colors {
                put(format!("[colors.primary]\nbackground = '{}'\nforeground = '{}'\n[colors.cursor]\ntext = '{}'\ncursor = '{}'\n[colors.selection]\ntext = '{}'\nbackground = '{}'", hex(c.back), hex(c.ink), hex(c.back), hex(c.mark), hex(c.on), hex(c.mark)));
                for (part, from) in [("normal", 0), ("bright", 8)] {
                    put(format!("[colors.{part}]"));
                    for (i, n) in ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"].iter().enumerate() {
                        put(format!("{n} = '{}'", hex(c.all[from + i])));
                    }
                }
            }
            put(format!("[window]\npadding = {{ x = {0}, y = {0} }}\nopacity = {1}", l.pad, l.opacity));
            if let Some(on) = l.title {
                put(format!("decorations = \"{}\"", if on { "Full" } else { "None" }));
            }
            put(format!("[cursor]\nstyle = {{ shape = \"{}\", blinking = \"{}\" }}", if beam { "Beam" } else if l.cursor == "underline" { "Underline" } else { "Block" }, if l.blink { "On" } else { "Off" }));
            if !font.is_empty() {
                put(format!("[font.normal]\nfamily = \"{font}\""));
            }
            if l.size > 0. {
                put(format!("[font]\nsize = {}", l.size));
            }
        }
        "kitty" => {
            put(format!("# {HEAD}"));
            if let Some(c) = &l.colors {
                put(format!("background {}\nforeground {}\ncursor {}\ncursor_text_color {}\nselection_background {}\nselection_foreground {}", hex(c.back), hex(c.ink), hex(c.mark), hex(c.back), hex(c.mark), hex(c.on)));
                put(format!("active_tab_background {}\nactive_tab_foreground {}\ninactive_tab_background {}\ninactive_tab_foreground {}\nurl_color {}", hex(c.mark), hex(c.on), hex(c.back.mix(c.ink, 0.1)), hex(c.ink.mix(c.back, 0.3)), hex(c.mark)));
                c.all.iter().enumerate().for_each(|(i, c)| put(format!("color{i} {}", hex(*c))));
            }
            put(match l.tabs { "slant" => "tab_bar_style powerline\ntab_powerline_style slanted".into(), "powerline" => "tab_bar_style powerline\ntab_powerline_style angled".into(), s => format!("tab_bar_style {s}") });
            // Its own unit is the point, a third more than a pixel.
            put(format!("window_padding_width {:.0}\nbackground_opacity {}\ncursor_shape {}\ncursor_blink_interval {}", l.pad * 0.75, l.opacity, l.cursor, if l.blink { "-1" } else { "0" }));
            // kitty gives the cursor of the shell integration a shape of its own otherwise.
            put("shell_integration no-cursor".into());
            if let Some(on) = l.title {
                put(format!("hide_window_decorations {}", if on { "no" } else { "yes" }));
            }
            if !font.is_empty() {
                put(format!("font_family {font}"));
            }
            if l.size > 0. {
                put(format!("font_size {}", l.size));
            }
        }
        "foot" => {
            put(format!("# {HEAD}\n[main]\npad={0:.0}x{0:.0}", l.pad));
            match (font.is_empty(), l.size > 0.) {
                (false, true) => put(format!("font={font}:size={}", l.size)),
                (false, _) => put(format!("font={font}")),
                (_, true) => put(format!("font=monospace:size={}", l.size)),
                _ => {}
            }
            put(format!("[cursor]\nstyle={}\nblink={}", l.cursor, if l.blink { "yes" } else { "no" }));
            if let Some(on) = l.title {
                put(format!("[csd]\npreferred={}", if on { "server" } else { "none" }));
            }
            put(format!("[colors]\nalpha={}", l.opacity));
            if let Some(c) = &l.colors {
                let h = |c: Col| hex(c)[1..].to_string();
                put(format!("background={}\nforeground={}\nselection-background={}\nselection-foreground={}", h(c.back), h(c.ink), h(c.mark), h(c.on)));
                c.all.iter().enumerate().for_each(|(i, c)| put(format!("{}{}={}", if i < 8 { "regular" } else { "bright" }, i % 8, h(*c))));
            }
        }
        "ghostty" => {
            put(format!("# {HEAD}"));
            if let Some(c) = &l.colors {
                put(format!("background = {}\nforeground = {}\ncursor-color = {}\ncursor-text = {}\nselection-background = {}\nselection-foreground = {}", hex(c.back), hex(c.ink), hex(c.mark), hex(c.back), hex(c.mark), hex(c.on)));
                c.all.iter().enumerate().for_each(|(i, c)| put(format!("palette = {i}={}", hex(*c))));
            }
            put(format!("window-padding-x = {0:.0}\nwindow-padding-y = {0:.0}\nbackground-opacity = {1}\ncursor-style = {2}\ncursor-style-blink = {3}\nshell-integration-features = no-cursor", l.pad, l.opacity, if beam { "bar" } else { &l.cursor }, l.blink));
            if let Some(on) = l.title {
                put(format!("window-decoration = {on}"));
            }
            if !font.is_empty() {
                // Families add up; an empty one starts the list anew.
                put(format!("font-family = \"\"\nfont-family = \"{font}\""));
            }
            if l.size > 0. {
                put(format!("font-size = {}", l.size));
            }
        }
        _ => {
            put(format!("-- {HEAD}\nlocal M = {{}}\nfunction M.apply(c)"));
            if let Some(c) = &l.colors {
                let list = |r: &[Col]| r.iter().map(|c| format!("\"{}\"", hex(*c))).collect::<Vec<_>>().join(", ");
                put(format!("  c.colors = {{ background = \"{b}\", foreground = \"{i}\", cursor_bg = \"{m}\", cursor_border = \"{m}\", cursor_fg = \"{b}\", selection_bg = \"{m}\", selection_fg = \"{o}\", ansi = {{ {} }}, brights = {{ {} }} }}", list(&c.all[..8]), list(&c.all[8..]), b = hex(c.back), i = hex(c.ink), m = hex(c.mark), o = hex(c.on)));
            }
            let shape = match l.cursor.as_str() { "beam" => "Bar", "underline" => "Underline", _ => "Block" };
            put(format!("  c.window_padding = {{ left = {0}, right = {0}, top = {0}, bottom = {0} }}\n  c.window_background_opacity = {1}\n  c.default_cursor_style = \"{2}{shape}\"", l.pad, l.opacity, if l.blink { "Blinking" } else { "Steady" }));
            if let Some(on) = l.title {
                put(format!("  c.window_decorations = \"{}\"", if on { "TITLE | RESIZE" } else { "RESIZE" }));
            }
            if !font.is_empty() {
                put(format!("  c.font = require(\"wezterm\").font(\"{font}\")"));
            }
            if l.size > 0. {
                put(format!("  c.font_size = {}", l.size));
            }
            put("  return c\nend\nreturn M".into());
        }
    }
    t
}
/// Own config of a terminal, and our file beside it
fn files(app: &str) -> (PathBuf, PathBuf) {
    let d = config().join(app);
    match app {
        "alacritty" => (d.join("alacritty.toml"), d.join("macshell.toml")),
        "kitty" => (d.join("kitty.conf"), d.join("macshell.conf")),
        "foot" => (d.join("foot.ini"), d.join("macshell.ini")),
        "ghostty" => (if d.join("config.ghostty").exists() { d.join("config.ghostty") } else { d.join("config") }, d.join("macshell")),
        _ => {
            // It also reads a file right in the home folder, and that one first.
            let home = PathBuf::from(crate::sys::home()).join(".wezterm.lua");
            (if home.exists() { home } else { d.join("wezterm.lua") }, d.join("macshell.lua"))
        }
    }
}
const OFF: &str = "#macshell# ";
/// The lines of alacritty.toml that would win over our file, set aside as comments. Imports count less there.
fn set_aside(toml: &str, keys: &[&str]) -> String {
    let mut part = String::new();
    toml.split_inclusive('\n').map(|l| {
        let s = l.trim();
        if s.starts_with('[') {
            part = s.trim_matches(['[', ']']).to_string();
        } else if let Some((k, _)) = s.split_once('=').filter(|_| !s.starts_with('#')) {
            let key = format!("{part}.{}", k.trim());
            if keys.iter().any(|w| key == *w || key.strip_prefix(w).is_some_and(|r| r.starts_with('.'))) {
                return format!("{OFF}{l}");
            }
        }
        l.to_string()
    }).collect()
}
fn put_back(toml: &str) -> String {
    toml.split_inclusive('\n').map(|l| l.strip_prefix(OFF).unwrap_or(l)).collect()
}
/// The user's config with our file read by it, or without; None: it is not one we can change
fn wire(app: &str, now: &str, ours: &str, l: Option<(&Look, bool)>) -> Option<String> {
    let block = |line: &str| -> String {
        let rest = now.replace(&format!("\n{line}\n"), "\n").replace(&format!("{line}\n"), "");
        if l.is_none() { return rest }
        let gap = if rest.is_empty() || rest.ends_with('\n') { "" } else { "\n" };
        format!("{rest}{gap}{line}\n")
    };
    Some(match app {
        "alacritty" => {
            let now = put_back(now);
            let Some((l, font)) = l else { return Some(without_import(&now, ours)) };
            let mut keys = vec!["window.padding", "window.opacity", "cursor.style"];
            if l.colors.is_some() { keys.push("colors") }
            if l.title.is_some() { keys.push("window.decorations") }
            if font { keys.push("font.normal") }
            if l.size > 0. { keys.push("font.size") }
            with_import(&set_aside(&now, &keys), ours)?
        }
        // Read last, so it wins.
        "kitty" => block("include macshell.conf"),
        "foot" => block(&format!("[main]\ninclude={ours}")),
        "ghostty" => block("config-file = macshell"),
        // Lua: only a file that is ours, or empty.
        _ if now.is_empty() && l.is_some() => WEZTERM.into(),
        _ if now == WEZTERM && l.is_none() => String::new(),
        _ => return if now == WEZTERM || now.contains("require(\"macshell\")") || l.is_none() { Some(now.into()) } else { None },
    })
}
const WEZTERM: &str = "-- Written by macshell; add your own lines above \"return\"\nlocal config = require(\"wezterm\").config_builder()\nrequire(\"macshell\").apply(config)\nreturn config\n";
fn installed(font: &str) -> bool {
    output(&["fc-list", font, "family"]).0.lines().next().is_some()
}
fn one(app: &str, l: Option<&Look>) -> io::Result<()> {
    let (main, ours) = files(app);
    let now = own(&main)?;
    let name = ours.to_string_lossy().into_owned();
    let Some(l) = l else {
        let back = wire(app, &now, &name, None).unwrap_or(now.clone());
        // One that only held our line was made by us.
        return if main.exists() && back.trim().is_empty() && !now.trim().is_empty() { fs::remove_file(&main) } else if main.exists() { write(&main, &back) } else { Ok(()) };
    };
    let font = l.fonts.iter().find(|f| installed(f)).cloned().unwrap_or_default();
    fs::create_dir_all(ours.parent().unwrap_or(Path::new("/")))?;
    write(&ours, &text(app, l, &font))?;
    match wire(app, &now, &name, Some((l, !font.is_empty()))) {
        Some(t) => write(&main, &t),
        None => Err(io::Error::other(if app == "wezterm" { "add require(\"macshell\").apply(config) to your wezterm.lua" } else { "its config has comments in the import list" })),
    }?;
    // These two read their files again when told; the others look by themselves or on the next start.
    match app { "kitty" => drop(output(&["pkill", "-USR1", "-x", "kitty"])), "ghostty" => drop(output(&["pkill", "-USR2", "-x", "ghostty"])), _ => {} }
    Ok(())
}
pub fn found() -> impl Iterator<Item = (&'static str, &'static str)> {
    ALL.into_iter().filter(|t| apps::on_path(t.0))
}
pub fn wanted(a: &App, app: &str) -> bool {
    a.store.bool("term", "on", false) && !a.store.get("term", "skip").as_array().is_some_and(|l| l.iter().any(|x| x == app))
}
/// Theme or settings changed
pub fn sync(a: &mut App) {
    if a.store.bool("term", "on", false) {
        // A slider that is being dragged should not write files all the way.
        let mut t = a.s.terminals.wait.take();
        a.cancel(&mut t);
        a.s.terminals.wait = Some(a.after(250, apply));
    }
}
/// Dresses those that are wanted and undresses the others
pub fn apply(a: &mut App) {
    a.s.terminals.wait = None;
    let l = look(a);
    let list: Vec<_> = found().map(|(id, name)| (id, name, wanted(a, id))).collect();
    a.bg(move || list.into_iter().filter_map(|(id, name, on)| one(id, on.then_some(&l)).err().map(|e| format!("{name}: {e}"))).collect::<Vec<_>>(), |a, bad| {
        if !bad.is_empty() {
            crate::osd::toast(a, "Could not style every terminal", &bad.join("; "), true);
        }
        // Without us, GTK's switch still gives Alacritty its colours.
        if !a.store.bool("term", "on", false) && a.store.bool("apps", "colors", false) {
            apptheme::set(a, true);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Look {
        let t = crate::skins::theme(&crate::store::Store::empty(), false);
        Look { colors: Some(colors(&t, palette("ubuntu"))), fonts: vec![], size: 12., pad: 8., opacity: 0.9, cursor: "beam".into(), blink: true, title: None, tabs: "slant" }
    }
    #[test]
    fn there_and_back() {
        let l = sample();
        let toml = "[general]\nimport = [\"~/a.toml\"]\n\n[window]\ndecorations = \"None\"\npadding = { x = 24, y = 24 }\n[cursor]\nstyle = { shape = \"Block\" }\nblink_interval = 500\n[font.normal]\nfamily = \"X\"\n";
        for (app, now) in [("alacritty", toml), ("kitty", "font_size 11\n"), ("kitty", ""), ("foot", "[main]\nfont=X\n[key-bindings]\na=b\n"), ("ghostty", "theme = dark\n"), ("wezterm", "")] {
            let on = wire(app, now, "/c/macshell", Some((&l, false))).unwrap();
            assert!(on.contains("macshell") && on != now, "{app}");
            assert_eq!(wire(app, &on, "/c/macshell", Some((&l, false))).unwrap(), on, "{app} twice");
            assert_eq!(wire(app, &on, "/c/macshell", None).unwrap(), now, "{app} back");
        }
        let on = wire("alacritty", toml, "/m", Some((&l, false))).unwrap();
        assert!(on.contains("\n#macshell# padding") && on.contains("\n#macshell# style") && on.contains("\ndecorations") && on.contains("\nblink_interval") && on.contains("\nfamily"));
        assert!(wire("wezterm", "return {}\n", "/m", Some((&l, false))).is_none());
    }
    #[test]
    fn every_style() {
        for s in &crate::styles::STYLES {
            assert!(!preset(s.id).fonts.is_empty());
        }
        let l = sample();
        assert!(text("alacritty", &l, "Hack").contains("background = '#300a24'") && text("foot", &l, "").contains("bright7=ffffff"));
        assert!(text("kitty", &l, "").contains("color15 #ffffff") && text("ghostty", &l, "Hack").contains("palette = 15=#ffffff"));
    }
}
