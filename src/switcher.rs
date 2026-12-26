//! Alt+Tab: a row of the open apps. Letting go of Alt picks one.
use crate::{app::{App, Spec}, gfx::*, ipc::Answer, ui::*};
use serde_json::{Value, json};
use smithay_client_toolkit::seat::keyboard::{Keysym as K, Modifiers};

#[derive(Default)]
pub struct State {
    /// Window ids, most recently focused first
    recent: Vec<u64>,
    open: bool,
    /// Hidden for a moment, so a quick Alt+Tab switches without a flash
    shown: bool,
    apps: Vec<Entry>,
    current: usize,
    last_close: &'static str,
    /// Where the pointer rested, until it really moves: an icon that appears under it isn't picked
    rest: Option<(f32, f32)>,
    armed: bool,
}
#[derive(PartialEq)]
struct Entry {
    id: String,
    name: String,
    icon: String,
    windows: Vec<u64>,
}

pub fn niri_changed(a: &mut App) {
    let s = &mut a.s.switcher;
    let wins = &a.s.niri.windows;
    if s.recent.is_empty() && wins.len() > 1 {
        // The shell was started among open windows
        let l = crate::niri::request(&json!("Windows")).unwrap_or_default();
        let mut l = l["Windows"].as_array().cloned().unwrap_or_default();
        let at = |w: &Value| (w["focus_timestamp"]["secs"].as_u64(), w["focus_timestamp"]["nanos"].as_u64());
        l.sort_by_key(|w| std::cmp::Reverse(at(w)));
        s.recent = l.iter().filter_map(|w| w["id"].as_u64()).collect();
    }
    if let Some(f) = wins.iter().find(|w| w.focused).map(|w| w.id) {
        if s.recent.first() != Some(&f) {
            s.recent.retain(|i| *i != f);
            s.recent.insert(0, f);
        }
    }
    s.recent.retain(|i| wins.iter().any(|w| w.id == *i));
    if s.open {
        reload(a);
    }
}
fn group(a: &mut App) -> Vec<Entry> {
    let mut wins = a.s.niri.windows.clone();
    if a.store.bool("switcher", "here", false) {
        let here: Vec<u64> = a.s.niri.spaces.iter().filter(|w| w.active).map(|w| w.id).collect();
        wins.retain(|w| w.workspace.is_some_and(|s| here.contains(&s)));
    }
    let recent = &a.s.switcher.recent;
    wins.sort_by_key(|w| recent.iter().position(|i| *i == w.id).unwrap_or(recent.len()));
    let mut l: Vec<Entry> = vec![];
    for w in wins {
        let id = [&w.app_id, &w.title].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or("unknown".into());
        if let Some(e) = l.iter_mut().find(|e| e.id == id) {
            e.windows.push(w.id);
            continue;
        }
        let name = match a.s.apps.lookup(&id) {
            Some(e) => e.name.clone(),
            None if w.title.is_empty() => id.clone(),
            None => w.title,
        };
        l.push(Entry { icon: a.s.apps.icon(&id), id, name, windows: vec![w.id] });
    }
    l
}
/// Windows came or went while it is open: the order on screen stays
fn reload(a: &mut App) {
    let mut l = group(a);
    let s = &mut a.s.switcher;
    l.sort_by_key(|e| s.apps.iter().position(|o| o.id == e.id).unwrap_or(usize::MAX));
    if l == s.apps {
        return;
    }
    let id = s.apps.get(s.current).map(|e| e.id.clone());
    s.current = l.iter().position(|e| Some(&e.id) == id.as_ref()).unwrap_or(s.current.min(l.len().saturating_sub(1)));
    s.apps = l;
    if s.apps.is_empty() {
        return close(a, "cancel");
    }
    a.redraw("AppSwitcher");
}
fn step(a: &mut App, d: i32) {
    if a.s.switcher.open {
        return go(a, d);
    }
    let apps = group(a);
    if apps.is_empty() {
        return;
    }
    // On an empty workspace nothing is focused, so the latest app itself is the target.
    let current = if d < 0 { apps.len() - 1 } else { (a.focused_window().is_some() && apps.len() > 1) as usize };
    let spec = Spec { anchor: smithay_client_toolkit::shell::wlr_layer::Anchor::empty(), mods: Some(mods), ..Spec::layer("AppSwitcher", "", view).keys(key) };
    let id = a.open_popup(spec, 0., Some(|a| {
        let s = &mut a.s.switcher;
        (s.open, s.shown, s.apps) = (false, false, vec![]);
    }));
    let s = &mut a.s.switcher;
    (s.open, s.shown, s.apps, s.current, s.rest, s.armed) = (true, false, apps, current, None, false);
    s.last_close = "";
    let wait = a.store.num("switcher", "delay", 110.) as u64;
    a.after(wait, move |a| if a.is_open(id) {
        a.s.switcher.shown = true;
        a.redraw_win(id);
    });
}
fn go(a: &mut App, d: i32) {
    let s = &mut a.s.switcher;
    let n = s.apps.len() as i32;
    s.current = ((s.current as i32 + d + n) % n) as usize;
    s.shown = true;
    a.redraw("AppSwitcher");
}
fn close(a: &mut App, why: &'static str) {
    a.s.switcher.last_close = why;
    if a.s.switcher.open {
        a.close_popup();
    }
}
fn commit(a: &mut App, why: &'static str) {
    let s = &a.s.switcher;
    let target = s.apps.get(s.current).map(|e| e.windows[0]);
    close(a, why);
    if let Some(t) = target {
        a.focus_window(t);
    }
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["next"] => step(a, 1),
        ["previous"] => step(a, -1),
        ["cancel"] => close(a, "cancel"),
        ["status"] => {
            let s = &a.s.switcher;
            let ids: Vec<&str> = s.apps.iter().map(|e| e.id.as_str()).collect();
            return Some(json!({ "open": s.open, "current": s.apps.get(s.current).map_or("", |e| &e.id), "apps": ids, "lastClose": s.last_close }).to_string());
        }
        _ => return None,
    }
    Some("SUCCESS".into())
}
/// Also comes right after the keyboard focus, so a release before that isn't missed.
fn mods(a: &mut App, _: u32, m: Modifiers) {
    if a.s.switcher.open && !m.alt && !m.logo {
        commit(a, "release");
    }
}
fn key(a: &mut App, _: u32, k: &Key) {
    match k.sym {
        K::Tab | K::Right => go(a, 1),
        K::ISO_Left_Tab | K::Left => go(a, -1),
        K::Escape => close(a, "cancel"),
        K::Return | K::KP_Enter => commit(a, "enter"),
        // Quits the app
        K::q | K::Q if !k.repeat => {
            let s = &a.s.switcher;
            for w in s.apps.get(s.current).map_or(vec![], |e| e.windows.clone()) {
                a.close_window(w);
            }
        }
        _ => {}
    }
}

fn view(a: &mut App, ui: &mut Ui) {
    const PAD: f32 = 26.;
    let (gap, pad) = (6., 18.);
    let n = a.s.switcher.apps.len().max(1) as f32;
    let cell = (((a.out(&ui.out).w as f32 * 0.92 - pad * 2.) / n).floor() - gap).min(a.store.num("switcher", "size", 116.) as f32).max(56.);
    let names = a.store.bool("switcher", "names", true);
    let icon = (cell * 0.83).round();
    let (w, h) = (n * (cell + gap) - gap + pad * 2., pad + cell + if names { 34. } else { pad });
    ui.resize(w + 2. * PAD, h + 2. * PAD);
    let s = &a.s.switcher;
    if !s.shown {
        return ui.input_only(vec![]);
    }
    let b = r(PAD, PAD, w, h);
    ui.input_only(vec![b]);
    ui.panel(b, 28.);
    let th = ui.th;
    for (i, e) in s.apps.iter().enumerate() {
        let c = r(b.x + pad + i as f32 * (cell + gap), b.y + pad, cell, cell);
        let ib = c.mid(icon, icon);
        if i == s.current {
            ui.c.rect(c, (cell * 0.2).round(), th.ink.a(if th.light { 0.12 } else { 0.18 }));
        }
        if !ui.icon(ib, &e.icon, 1.) {
            let t = ib.mid(icon * 0.84, icon * 0.84);
            ui.c.rect(t, t.w * 0.23, th.primary);
            ui.text(t, &e.name.chars().take(1).flat_map(char::to_uppercase).collect::<String>(), font(t.w * 0.5).color(th.on), Al::Center);
        }
        if i == s.current && names {
            // Longer than its icon is fine, outside of the panel isn't
            let tw = ui.width(&e.name, font(13.)).min(cell * 1.7) + 2.;
            let x = (c.cx() - tw / 2.).max(b.x + 10.).min(b.right() - 10. - tw);
            ui.text(r(x, c.bottom() + 5., tw.min(w - 20.), 18.), &e.name, font(13.), Al::Center);
        }
        ui.on(c, move |a, e| {
            let s = &mut a.s.switcher;
            match e.what {
                What::Move => {
                    let p = *s.rest.get_or_insert((e.x, e.y));
                    s.armed |= (e.x - p.0).abs() + (e.y - p.1).abs() > 6.;
                    if s.armed && s.current != i {
                        s.current = i;
                        a.redraw("AppSwitcher");
                    }
                }
                What::Release(1, true) => {
                    s.current = i;
                    commit(a, "click");
                }
                _ => {}
            }
        });
    }
}
