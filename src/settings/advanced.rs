//! Advanced: copies of all settings
use super::Page;
use crate::app::App;
use serde_json::{Value, json};
use std::{path::PathBuf, rc::Rc};

fn folder(a: &App) -> PathBuf {
    a.store.dir.join("backups")
}
pub fn load(a: &mut App, on: bool) {
    a.s.settings.data.sure = false;
    if on {
        let mut l: Vec<String> = std::fs::read_dir(folder(a)).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".json")).collect();
        l.sort_by(|a, b| b.cmp(a));
        a.s.settings.data.backups = l;
        a.redraw("settings");
    }
}
/// Copies the settings as they are now; whether that worked
fn backup(a: &mut App) -> bool {
    let dir = folder(a);
    let file = dir.join(crate::bar::time("%Y-%m-%d %H.%M.%S.json", None));
    let r = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&file, serde_json::to_string_pretty(&a.store.data).unwrap_or_default()));
    if let Err(e) = &r {
        crate::osd::toast(a, "Could not save a copy", &e.to_string(), true);
    }
    load(a, true);
    r.is_ok()
}
/// Other settings for everything. The screens stay as they are: a mode from another day may show nothing.
fn replace(a: &mut App, mut new: Value) {
    let screens = a.store.data["displays"].clone();
    if let Some(o) = new.as_object_mut() {
        o.remove("displays");
        if !screens.is_null() {
            o.insert("displays".into(), screens);
        }
    }
    let colored = a.store.bool("apps", "colors", false);
    a.store.data = new;
    if colored && !a.store.bool("apps", "colors", false) {
        crate::apptheme::set(a, false);
    }
    // The bar already has its Wi-Fi and Bluetooth, or was arranged without them.
    a.store.put("bar", "split", true.into());
    apply(a);
    a.store.save();
}
/// All settings may have changed.
pub fn apply(a: &mut App) {
    a.theme = crate::app::theme(&a.store);
    crate::skins::apply_font(a);
    for s in ["look", "bar", "clock", "battery", "stats", "ai", "lock", "notifications", "dock", "clipboard", "login", "desktop", "media", "term"] {
        crate::setting_changed(a, s);
    }
    super::system::write_windows(a);
    a.redraw_all();
}
fn read(p: PathBuf) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok().filter(Value::is_object)
}

pub fn page(p: &mut Page) {
    p.group("Copies of your settings");
    p.button("All settings", "Save a Copy", |a| if backup(a) { crate::osd::toast(a, "Copy saved", "", false) }).words("backup export profile");
    for n in p.a.s.settings.data.backups.clone().into_iter().take(10) {
        let (m, k) = (n.clone(), n.clone());
        let use_it: super::Do<()> = Rc::new(move |a, _| match read(folder(a).join(&m)) {
            Some(v) => if backup(a) { replace(a, v) },
            None => crate::osd::toast(a, "Could not read this copy", &m, true),
        });
        let delete: super::Do<()> = Rc::new(move |a, _| {
            let _ = std::fs::remove_file(folder(a).join(&k));
            load(a, true);
        });
        p.buttons(n.trim_end_matches(".json").to_string(), vec![("Delete", false, delete), ("Use", true, use_it)]).words("backup restore import");
    }
    p.button("Folder", "Open", |a| {
        let d = folder(a);
        let _ = std::fs::create_dir_all(&d);
        crate::sys::open_path(a, &d.to_string_lossy());
    }).note("Put a copy from another computer here to use it");
    p.foot("Using a copy or resetting saves the current settings first. Displays, notes, keyboard and mouse are not touched.");

    p.group("Start over");
    p.button("settings.json", "Read Again", |a| {
        a.store.reload();
        apply(a);
    }).words("file reload config json").note("After changing the file by hand");
    let sure = p.a.s.settings.data.sure;
    p.button("Reset all settings", if sure { "Really Reset" } else { "Reset…" }, move |a| {
        if !sure {
            a.s.settings.data.sure = true;
        } else if backup(a) {
            replace(a, json!({}));
        }
    }).words("default factory");
}
