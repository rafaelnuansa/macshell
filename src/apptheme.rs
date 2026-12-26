//! How other apps look: what GTK reads from gsettings, and our colours for GTK and Alacritty
use crate::{app::{App, output, run}, gfx::Col, sys, ui::Theme};
use std::{collections::HashMap, fs, path::{Path, PathBuf}};

pub const UI: &str = "org.gnome.desktop.interface";
pub const WM: &str = "org.gnome.desktop.wm.preferences";

fn config() -> PathBuf {
    std::env::var("XDG_CONFIG_HOME").map_or_else(|_| format!("{}/.config", sys::home()).into(), PathBuf::from)
}
/// Everything of these two parts, without quotes
pub fn read() -> HashMap<String, String> {
    [UI, WM].iter().flat_map(|s| output(&["gsettings", "list-recursively", s]).0.lines().filter_map(|l| {
        let mut p = l.splitn(3, ' ');
        p.next()?;
        Some((p.next()?.to_string(), p.next()?.trim_matches('\'').to_string()))
    }).collect::<Vec<_>>()).collect()
}
pub fn put(a: &mut App, part: &str, key: &str, v: &str) {
    a.s.settings.data.gtk.insert(key.into(), v.into());
    a.s.settings.data.gtk_own.push(key.into());
    run(&["gsettings", "set", part, key, v]);
    a.redraw("settings");
}
/// Names of what was changed from what the system comes with
pub fn changed() -> Vec<String> {
    ["/org/gnome/desktop/interface/", "/org/gnome/desktop/wm/preferences/"].iter().flat_map(|d| output(&["dconf", "list", d]).0.lines().map(String::from).collect::<Vec<_>>()).collect()
}
pub fn unset(a: &mut App, part: &'static str, key: &'static str) {
    a.bg(move || {
        output(&["gsettings", "reset", part, key]);
        (read(), changed())
    }, |a, v| {
        (a.s.settings.data.gtk, a.s.settings.data.gtk_own) = v;
        a.redraw("settings");
    });
}

// ---- GTK themes
fn theme_dirs() -> [PathBuf; 3] {
    [format!("{}/.themes", sys::home()).into(), format!("{}/.local/share/themes", sys::home()).into(), "/usr/share/themes".into()]
}
/// Installed GTK themes; of a light and dark pair only the light one
pub fn themes() -> Vec<String> {
    let mut v: Vec<String> = theme_dirs().iter().filter_map(|d| fs::read_dir(d).ok()).flatten().flatten().filter(|e| e.path().join("gtk-3.0/gtk.css").exists()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.push("Adwaita".into());
    v.sort_by_key(|n| n.to_lowercase());
    v.dedup();
    let all = v.clone();
    v.retain(|n| !n.strip_suffix("-dark").is_some_and(|b| all.iter().any(|x| x == b)));
    v
}
/// The chosen theme in the variant for light or dark
pub fn follow(a: &mut App, light: bool) {
    let name = a.store.str("apps", "gtk", "").to_string();
    if name.is_empty() {
        return;
    }
    let dark = format!("{name}-dark");
    let name = if !light && theme_dirs().iter().any(|d| d.join(&dark).exists()) { dark } else { name };
    put(a, UI, "gtk-theme", &name);
}

// ---- our colours
fn css(t: &Theme) -> String {
    let h = |c: Col| format!("#{:06x}", c.to_hex());
    let (base, ink, raised, side) = (h(t.base), h(t.ink), h(t.raised), h(t.base.mix(t.ink, 0.05)));
    let mut s = String::from("/* Written by macshell, see Settings, App Themes */\n");
    for (names, bg) in [("window theme", &base), ("view", &base), ("headerbar", &raised), ("sidebar secondary_sidebar", &side), ("card popover dialog", &raised)] {
        for n in names.split(' ') {
            s += &format!("@define-color {n}_bg_color {bg};\n@define-color {n}_fg_color {ink};\n");
        }
    }
    let (p, on) = (h(t.primary), h(t.on));
    s + &format!("@define-color headerbar_backdrop_color {base};\n@define-color sidebar_backdrop_color {side};\n@define-color accent_color {p};\n@define-color accent_bg_color {p};\n@define-color accent_fg_color {on};\n@define-color theme_base_color {base};\n@define-color theme_text_color {ink};\n@define-color theme_selected_bg_color {p};\n@define-color theme_selected_fg_color {on};\n")
}
fn terminal(t: &Theme) -> String {
    let h = |c: Col| format!("'#{:06x}'", c.to_hex());
    let bright = |c: Col| c.mix(t.ink, 0.3);
    let c = [t.base.mix(t.ink, 0.12), t.red, t.green, t.yellow.mix(Col::BLACK, if t.light { 0.3 } else { 0. }), t.primary, t.primary.mix(t.red, 0.5), t.primary.mix(t.green, 0.5), t.ink.mix(t.base, 0.15)];
    let names = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
    let list = |f: &dyn Fn(Col) -> Col| names.iter().zip(c).map(|(n, c)| format!("{n} = {}\n", h(f(c)))).collect::<String>();
    format!("# Written by macshell, see Settings, App Themes\n[colors.primary]\nbackground = {b}\nforeground = {i}\n\n[colors.cursor]\ntext = {b}\ncursor = {p}\n\n[colors.selection]\ntext = {on}\nbackground = {p}\n\n[colors.normal]\n{}\n[colors.bright]\n{}", list(&|c| c), list(&bright), b = h(t.base), i = h(t.ink), p = h(t.primary), on = h(t.on))
}
const CSS: &str = "@import url(\"macshell.css\"); /* macshell */\n";
/// With our file as the last import, which wins. None: this layout is not one we know.
fn with_import(toml: &str, file: &str) -> Option<String> {
    let entry = format!("\"{file}\"");
    if toml.contains(&entry) {
        return Some(toml.into());
    }
    let mut at = 0;
    let line = toml.split_inclusive('\n').find(|l| {
        at += l.len();
        l.trim_start().strip_prefix("import").is_some_and(|r| r.trim_start().starts_with('='))
    });
    let Some(line) = line else {
        let mut at = 0;
        return Some(match toml.split_inclusive('\n').find(|l| { at += l.len(); l.trim() == "[general]" }) {
            Some(_) => format!("{}import = [{entry}]\n{}", &toml[..at], &toml[at..]),
            None => format!("{}\n\n[general]\nimport = [{entry}]\n", toml.trim_end()),
        });
    };
    let from = at - line.len();
    let end = from + toml[from..].find(']')?;
    let head = toml[..end].trim_end();
    // A comment there could hide what we add.
    if toml[from..end].contains('#') {
        return None;
    }
    let comma = if head.ends_with(['[', ',']) { "" } else { "," };
    let space = if comma.is_empty() { "" } else { " " };
    Some(format!("{head}{comma}{space}{entry}{}", &toml[head.len()..]))
}
fn without_import(toml: &str, file: &str) -> String {
    let e = format!("\"{file}\"");
    toml.replace(&format!(", {e}"), "").replace(&e, "")
}
/// Never leaves half a file behind; keeps a link a link
fn write(p: &Path, t: &str) -> std::io::Result<()> {
    if fs::read_to_string(p).is_ok_and(|old| old == t) {
        return Ok(());
    }
    let p = fs::canonicalize(p).unwrap_or(p.into());
    let tmp = p.with_extension("macshell-new");
    fs::write(&tmp, t)?;
    fs::rename(&tmp, p)
}
/// Reads a file of the user; only one that isn't there counts as empty.
fn own(p: &Path) -> std::io::Result<String> {
    match fs::read_to_string(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        r => r,
    }
}
fn apply(t: &Theme, on: bool) -> std::io::Result<()> {
    for v in ["gtk-3.0", "gtk-4.0"] {
        let (dir, main) = (config().join(v), config().join(v).join("gtk.css"));
        let rest = own(&main)?.replace(CSS, "");
        if on {
            fs::create_dir_all(&dir)?;
            write(&dir.join("macshell.css"), &css(t))?;
            // Imports only count at the top.
            write(&main, &(CSS.to_string() + &rest))?;
        } else if main.exists() {
            write(&main, &rest)?;
        }
    }
    let main = config().join("alacritty/alacritty.toml");
    if main.exists() {
        let ours = config().join("alacritty/macshell.toml");
        let (name, now) = (ours.to_string_lossy().into_owned(), own(&main)?);
        if on {
            write(&ours, &terminal(t))?;
            write(&main, &with_import(&now, &name).ok_or(std::io::Error::other("alacritty.toml has comments in its import list"))?)?;
        } else {
            write(&main, &without_import(&now, &name))?;
        }
    }
    Ok(())
}
/// The theme changed: apps that take our colours get the new ones.
pub fn sync(a: &mut App) {
    if !a.greeter && a.store.bool("apps", "colors", false) {
        set(a, true);
    }
}
pub fn set(a: &mut App, on: bool) {
    if let Err(e) = apply(&a.theme, on) {
        crate::osd::toast(a, "Could not colour apps", &e.to_string(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import() {
        for (t, want) in [
            ("[general]\nimport = [\n  \"~/a.toml\"\n]\n[font]\n", "[general]\nimport = [\n  \"~/a.toml\", \"/m\"\n]\n[font]\n"),
            ("import = []\n", "import = [\"/m\"]\n"),
            ("[general]\nlive = true\n", "[general]\nimport = [\"/m\"]\nlive = true\n"),
            ("[font]\nsize = 9\n", "[font]\nsize = 9\n\n[general]\nimport = [\"/m\"]\n"),
        ] {
            let got = with_import(t, "/m").unwrap();
            assert_eq!(got, want);
            assert_eq!(with_import(&got, "/m").unwrap(), want);
            let back = without_import(&got, "/m");
            assert!(!back.contains("/m") && (!t.contains("import") || back == t));
        }
        assert_eq!(with_import("import = [ # mine\n]\n", "/m"), None);
    }
}
