//! How other apps look: what GTK reads from gsettings, and our colours for GTK and Alacritty
use crate::{app::{App, output, run}, gfx::Col, sys, ui::Theme};
use std::{collections::HashMap, fs, path::{Path, PathBuf}};

pub const UI: &str = "org.gnome.desktop.interface";
pub const WM: &str = "org.gnome.desktop.wm.preferences";

pub fn config() -> PathBuf {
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
/// The 16 colours of a terminal, made of the theme's
pub fn terminal_colors(t: &Theme) -> [Col; 16] {
    let c = [t.base.mix(t.ink, 0.12), t.red, t.green, t.yellow.mix(Col::BLACK, if t.light { 0.3 } else { 0. }), t.primary, t.primary.mix(t.red, 0.5), t.primary.mix(t.green, 0.5), t.ink.mix(t.base, 0.15)];
    std::array::from_fn(|i| if i < 8 { c[i] } else { c[i - 8].mix(t.ink, 0.3) })
}
fn terminal(t: &Theme) -> String {
    let h = |c: Col| format!("'#{:06x}'", c.to_hex());
    let c = terminal_colors(t);
    let names = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
    let list = |c: &[Col]| names.iter().zip(c).map(|(n, c)| format!("{n} = {}\n", h(*c))).collect::<String>();
    format!("# Written by macshell, see Settings, App Themes\n[colors.primary]\nbackground = {b}\nforeground = {i}\n\n[colors.cursor]\ntext = {b}\ncursor = {p}\n\n[colors.selection]\ntext = {on}\nbackground = {p}\n\n[colors.normal]\n{}\n[colors.bright]\n{}", list(&c[..8]), list(&c[8..]), b = h(t.base), i = h(t.ink), p = h(t.primary), on = h(t.on))
}
const CSS: &str = "@import url(\"macshell.css\"); /* macshell */\n";
/// With our file as the last import, which wins. None: this layout is not one we know.
pub fn with_import(toml: &str, file: &str) -> Option<String> {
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
pub fn without_import(toml: &str, file: &str) -> String {
    let e = format!("\"{file}\"");
    toml.replace(&format!(", {e}"), "").replace(&e, "")
}
/// Folders of the Discord programs that take themes: Vencord and those built on it, BetterDiscord
fn discords() -> Vec<PathBuf> {
    let flat: PathBuf = format!("{}/.var/app/dev.vencord.Vesktop/config", sys::home()).into();
    let mut v: Vec<PathBuf> = ["vesktop", "Vencord", "equibop", "Equicord", "legcord", "BetterDiscord"].iter().map(|n| config().join(n)).collect();
    v.push(flat.join("vesktop"));
    v.retain(|d| d.is_dir());
    v
}
pub fn has_discord() -> bool {
    !discords().is_empty()
}
const DISCORD: &str = "macshell.theme.css";
fn discord_css(t: &Theme) -> String {
    let h = |c: Col| format!("#{:06x}", c.to_hex());
    let ink = |k: f32| h(t.base.mix(t.ink, k));
    let clear = |c: Col, a: f32| format!("rgba({:.0}, {:.0}, {:.0}, {a})", c.0 * 255., c.1 * 255., c.2 * 255.);
    let (base, raised, side, p, on) = (h(t.base), h(t.raised), h(t.base.mix(t.ink, 0.04)), h(t.primary), h(t.on));
    let link = h(t.primary.mix(t.ink, 0.15));
    let sets: [(&str, &str); 21] = [
        ("background-base-lowest background-base-lower app-frame-background background-secondary-alt background-tertiary background-secondary home-background", &side),
        ("background-base-low chat-background-default background-primary bg-overlay-chat", &base),
        ("background-surface-high background-surface-higher background-surface-highest modal-background modal-footer-background card-background-default background-floating bg-surface-overlay bg-surface-raised background-code", &raised),
        ("channeltextarea-background input-background-default input-background", &ink(0.07)),
        ("text-default text-normal text-strong header-primary icon-strong interactive-text-active interactive-text-hover interactive-icon-active interactive-icon-hover interactive-active interactive-hover input-text-default control-secondary-text-default control-secondary-text-hover control-secondary-text-active", &ink(1.)),
        ("text-subtle header-secondary icon-default icon-subtle interactive-text-default interactive-icon-default interactive-normal control-secondary-icon-default", &ink(0.78)),
        ("text-muted icon-muted channels-default input-placeholder-text-default input-foreground-placeholder channel-icon", &ink(0.6)),
        ("interactive-muted", &ink(0.35)),
        ("border-subtle border-normal border-strong app-frame-border input-border-default input-border-hover control-secondary-border-default user-profile-border", &clear(t.ink, 0.12)),
        ("background-mod-subtle background-mod-muted interactive-background-hover background-modifier-hover message-background-hover control-secondary-background-default", &clear(t.ink, 0.07)),
        ("background-mod-normal interactive-background-active background-modifier-active control-secondary-background-hover", &clear(t.ink, 0.11)),
        ("background-mod-strong interactive-background-selected background-modifier-selected control-secondary-background-active", &clear(t.ink, 0.15)),
        ("brand-500 brand-experiment control-primary-background-default button-filled-brand-background text-brand checkbox-background-checked input-border-active border-focus", &p),
        ("brand-560 brand-600 control-primary-background-hover control-primary-background-active button-filled-brand-background-hover", &h(t.primary.mix(t.base, 0.2))),
        ("control-primary-text-default control-primary-text-hover control-primary-text-active control-primary-icon-default button-filled-brand-text", &on),
        ("text-link icon-link", &link),
        ("mention-foreground", &link),
        ("mention-background message-mentioned-background-default message-reacted-background-default", &clear(t.primary, 0.16)),
        ("status-danger text-feedback-critical icon-feedback-critical status-dnd icon-status-dnd", &h(t.red)),
        ("status-positive text-feedback-positive icon-feedback-positive status-online icon-status-online", &h(t.green)),
        ("scrollbar-thin-thumb scrollbar-auto-thumb scrollbar-auto-scrollbar-color-thumb", &clear(t.ink, 0.25)),
    ];
    let vars: String = sets.iter().flat_map(|(names, c)| names.split(' ').map(move |n| format!("    --{n}: {c} !important;\n"))).collect();
    format!("/**\n * @name macshell\n * @description Follows the colours of macshell. Written by it: changes here are lost.\n * @author macshell\n * @version 1\n */\n:root, .theme-dark, .theme-light, .theme-darker, .theme-midnight, .visual-refresh {{\n{vars}}}\n")
}
/// The settings of Vencord with our theme switched on or off; None when they are not understood
fn discord_settings(text: &str, on: bool) -> Option<String> {
    let mut v: serde_json::Value = serde_json::from_str(if text.trim().is_empty() { "{}" } else { text }).ok()?;
    let l = v.as_object_mut()?.entry("enabledThemes").or_insert_with(|| serde_json::json!([])).as_array_mut()?;
    l.retain(|x| x != DISCORD);
    if on {
        l.push(DISCORD.into());
    }
    serde_json::to_string_pretty(&v).ok()
}
fn discord_apply(t: &Theme, on: bool) -> std::io::Result<()> {
    for d in discords() {
        let file = d.join("themes").join(DISCORD);
        if on {
            fs::create_dir_all(d.join("themes"))?;
            write(&file, &discord_css(t))?;
        } else if file.exists() {
            fs::remove_file(&file)?;
        }
        // BetterDiscord keeps this elsewhere; there the theme is switched on by hand.
        let main = d.join("settings/settings.json");
        if d.ends_with("BetterDiscord") || !d.join("settings").is_dir() {
            continue;
        }
        if let Some(s) = discord_settings(&own(&main)?, on) {
            write(&main, &s)?;
        }
    }
    Ok(())
}
pub fn set_discord(a: &mut App, on: bool) {
    let t = a.theme;
    a.bg(move || discord_apply(&t, on), |a, r| if let Err(e) = r {
        crate::osd::toast(a, "Could not colour Discord", &e.to_string(), true);
    });
}
/// Never leaves half a file behind; keeps a link a link
pub fn write(p: &Path, t: &str) -> std::io::Result<()> {
    if fs::read_to_string(p).is_ok_and(|old| old == t) {
        return Ok(());
    }
    let p = fs::canonicalize(p).unwrap_or(p.into());
    let tmp = p.with_extension("macshell-new");
    fs::write(&tmp, t)?;
    fs::rename(&tmp, p)
}
/// Reads a file of the user; only one that isn't there counts as empty.
pub fn own(p: &Path) -> std::io::Result<String> {
    match fs::read_to_string(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        r => r,
    }
}
/// What we have to say to GTK 3 and 4; nothing takes our line out again
fn gtk(css: [String; 2]) -> std::io::Result<()> {
    for (v, css) in ["gtk-3.0", "gtk-4.0"].into_iter().zip(css) {
        let (dir, main) = (config().join(v), config().join(v).join("gtk.css"));
        let rest = own(&main)?.replace(CSS, "");
        if !css.is_empty() {
            fs::create_dir_all(&dir)?;
            write(&dir.join("macshell.css"), &css)?;
            // Imports only count at the top.
            write(&main, &(CSS.to_string() + &rest))?;
        } else if main.exists() {
            write(&main, &rest)?;
        }
    }
    Ok(())
}
/// `terminals`: Alacritty too, unless the Terminals page takes care of it
fn alacritty(t: &Theme, on: bool, terminals: bool) -> std::io::Result<()> {
    let main = config().join("alacritty/alacritty.toml");
    if terminals && main.exists() {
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
    if a.greeter {
        return;
    }
    if a.store.bool("apps", "colors", false) {
        set(a, true);
    } else {
        set_gtk(a);
    }
    if styled(a) && a.store.get("apps", "before").is_object() {
        live(a, "accent-color", UI, crate::titles::accent(a.theme.primary));
    }
    if a.store.bool("apps", "discord", false) {
        set_discord(a, true);
    }
    crate::terminals::sync(a);
}
pub fn set(a: &mut App, on: bool) {
    if let Err(e) = alacritty(&a.theme, on, !crate::terminals::wanted(a, "alacritty")) {
        crate::osd::toast(a, "Could not colour apps", &e.to_string(), true);
    }
    set_gtk(a);
}
fn set_gtk(a: &mut App) {
    let colors = if a.store.bool("apps", "colors", false) { css(&a.theme) } else { String::new() };
    let titles = |v4| if styled(a) { crate::titles::css(a, v4) } else { String::new() };
    let css = [false, true].map(|v4| match colors.clone() + &titles(v4) {
        s if s.is_empty() || s.starts_with("/*") => s,
        s => format!("/* Written by macshell, see Settings, App Themes */{s}"),
    });
    if let Err(e) = gtk(css) {
        crate::osd::toast(a, "Could not change the look of apps", &e.to_string(), true);
    }
}

// ---- the style of the shell for apps
fn styled(a: &App) -> bool {
    a.store.bool("apps", "style", true)
}
/// Sets it when it isn't so already: this comes with every step of a slider
fn live(a: &mut App, key: &str, part: &str, v: &str) {
    if a.store.get("apps", "now")[key] != v {
        let mut now = a.store.get("apps", "now").clone();
        if !now.is_object() {
            now = serde_json::json!({});
        }
        now[key] = v.into();
        a.store.put("apps", "now", now);
        put(a, part, key, v);
    }
}
/// A style was chosen, or whether apps go with it: buttons and font at once, title bars when an app starts
pub fn restyle(a: &mut App) {
    if a.greeter {
        return;
    }
    let keys = [("button-layout", WM), ("font-name", UI), ("accent-color", UI)];
    if styled(a) {
        // What was there comes back when this is switched off.
        if !a.store.get("apps", "before").is_object() {
            let old = read();
            let l: serde_json::Map<_, _> = keys.iter().filter_map(|k| Some((k.0.to_string(), old.get(k.0)?.clone().into()))).collect();
            a.store.put("apps", "before", l.into());
        }
        a.store.put("apps", "now", serde_json::Value::Null);
        let order = crate::titles::order(a);
        live(a, "button-layout", WM, &order);
        let font = a.store.str("look", "font", "").to_string();
        let was = a.s.settings.data.gtk.get("font-name").cloned().unwrap_or_else(|| a.store.get("apps", "before")["font-name"].as_str().unwrap_or("").into());
        let size = was.rsplit(' ').next().and_then(|n| n.parse::<f32>().ok()).unwrap_or(11.);
        if !font.is_empty() {
            live(a, "font-name", UI, &format!("{font} {size}"));
        }
    } else if let Some(old) = a.store.get("apps", "before").as_object().cloned() {
        for (key, part) in keys {
            if let Some(v) = old.get(key).and_then(|v| v.as_str()) {
                put(a, part, key, v);
            }
        }
        a.store.put("apps", "before", serde_json::Value::Null);
        a.store.put("apps", "now", serde_json::Value::Null);
    }
    // Saves it, and `sync` does the rest
    let on = styled(a);
    a.set("apps", "style", on.into());
    sync(a);
}
/// Icons for macshell and apps; None follows light and dark
pub fn set_icons(a: &mut App, own: Option<String>) {
    a.set("look", "icons", own.clone().into());
    let icons = &mut a.gfx().icons;
    icons.theme = own.clone();
    icons.forget();
    let name = own.unwrap_or(if a.theme.light { crate::icons::LIGHT } else { crate::icons::DARK }.into());
    put(a, UI, "icon-theme", &name);
    a.redraw_all();
}
/// The installed icon theme that belongs to a style
pub fn icons_of(style: &str, light: bool) -> Option<&'static str> {
    let l: &[&'static str] = match style {
        // Not Adwaita: it has no icons of apps.
        "ubuntu" => &["Yaru"],
        "elementary" => &["elementary"],
        "plasma" => if light { &["breeze"] } else { &["breeze-dark", "breeze"] },
        "fluent" | "windows10" => &["Fluent", "Win11", "Windows-10"],
        "material" | "android17" | "chromeos" => if light { &["Papirus-Light", "Papirus"] } else { &["Papirus-Dark", "Papirus"] },
        _ => &[],
    };
    l.iter().find(|n| crate::icons::dirs().iter().any(|d| d.join(n).join("index.theme").exists())).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discord() {
        let on = discord_settings("{\"plugins\": {\"A\": 1}, \"enabledThemes\": [\"x.css\"]}", true).unwrap();
        assert_eq!(discord_settings(&on, true).unwrap(), on);
        let v: serde_json::Value = serde_json::from_str(&discord_settings(&on, false).unwrap()).unwrap();
        assert_eq!((v["enabledThemes"].to_string(), &v["plugins"]["A"]), ("[\"x.css\"]".into(), &serde_json::json!(1)));
        assert!(on.contains(DISCORD) && discord_settings("[]", true).is_none() && discord_settings("", true).is_some());
        let css = discord_css(&crate::skins::theme(&crate::store::Store::empty(), false));
        assert!(css.contains("--background-base-low: #1e1e20") && css.contains("rgba(245, 245, 247, 0.12)"), "{css}");
    }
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
