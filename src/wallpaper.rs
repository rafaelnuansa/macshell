//! The picture behind everything. Decoded at screen size, drawn once, and not kept.
//! A source is a file or a plain colour like "#1c1c1e".
use crate::{app::{App, Spec}, gfx::*, ui::{Ease, Tween, Ui}};
use serde_json::json;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, Layer};
use std::{collections::HashMap, path::{Path, PathBuf}};
use tiny_skia::Pixmap;

#[derive(Default)]
pub struct State {
    /// Per window: what it shows or is about to, and pictures waiting to be drawn
    shown: HashMap<u32, Want>,
    ready: HashMap<u32, Frame>,
    /// Per output: how bright it is behind the bar, at the top and the bottom, from left to right
    bright: HashMap<String, [[f32; COLUMNS]; 2]>,
}
const COLUMNS: usize = 16;
/// Brightness behind the bar around `x`, of a screen `w` wide
pub fn behind(a: &App, out: &str, x: f32, w: f32, bottom: bool) -> Option<f32> {
    let i = ((x / w * COLUMNS as f32) as usize).min(COLUMNS - 1);
    a.s.wallpaper.bright.get(out).map(|b| b[bottom as usize][i])
}
fn brightness(p: &Pixmap) -> [[f32; COLUMNS]; 2] {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let rows = h.min(40);
    [0, h - rows].map(|y0| std::array::from_fn(|i| {
        let (mut sum, mut n) = (0., 0.);
        for y in (y0..y0 + rows).step_by(4) {
            for x in (i * w / COLUMNS..(i + 1) * w / COLUMNS).step_by(4) {
                let c = &p.data()[(y * w + x) * 4..]; // BGRA
                sum += Col(c[2] as f32, c[1] as f32, c[0] as f32, 255.).brightness() / 255.;
                n += 1.;
            }
        }
        if n > 0. { sum / n } else { 0. }
    }))
}
#[derive(Clone, PartialEq, Debug)]
struct Want {
    src: String,
    fit: String,
    color: String,
    size: (u32, u32),
}
struct Frame {
    new: Pixmap,
    old: Option<Pixmap>,
    fade: Tween,
}
pub const FITS: [(&str, &str); 4] = [("fill", "Fill Screen"), ("fit", "Fit to Screen"), ("center", "Center"), ("tile", "Tile")];

pub fn start(_: &mut App) {}
pub fn outputs_changed(a: &mut App) {
    let open: Vec<String> = a.wins.iter().filter(|w| w.spec.name == "wallpaper").map(|w| w.spec.output.clone()).collect();
    for o in a.outs.clone() {
        if !open.contains(&o.name) {
            a.open(Spec { layer: Layer::Background, anchor: Anchor::all(), size: (0, 0), ..Spec::layer("wallpaper", &o.name, view) });
        }
    }
    let wins: Vec<u32> = a.wins.iter().map(|w| w.id).collect();
    a.s.wallpaper.shown.retain(|k, _| wins.contains(k));
    a.s.wallpaper.ready.retain(|k, _| wins.contains(k));
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn columns() {
        let mut p = Pixmap::new(160, 100).unwrap();
        // White on the left half
        p.data_mut().chunks_exact_mut(4).enumerate().for_each(|(i, c)| c.fill(if i % 160 < 80 { 255 } else { 0 }));
        let b = brightness(&p);
        assert!(b[0][0] > 0.99 && b[1][7] > 0.99 && b[0][8] < 0.01 && b[1][15] < 0.01);
    }
}
/// The source for this theme, on screens without one of their own
pub fn path(a: &App) -> String {
    a.store.str("look", key(a), a.store.str("look", "wallpaper", "")).into()
}
fn key(a: &App) -> &'static str {
    if a.theme.light && a.store.bool("look", "wallpaperPair", false) { "wallpaperLight" } else { "wallpaper" }
}
pub fn path_for(a: &App, out: &str) -> String {
    a.store.get("look", "wallpapers")[out].as_str().map_or_else(|| path(a), String::from)
}
/// Chooses a source, for one screen, or for all when `out` is empty
pub fn pick(a: &mut App, out: &str, src: &str) {
    if out.is_empty() {
        a.store.put("look", "wallpapers", json!({}));
        a.set("look", key(a), src.into());
    } else {
        let mut m = a.store.get("look", "wallpapers").clone();
        if !m.is_object() {
            m = json!({});
        }
        m[out] = src.into();
        a.set("look", "wallpapers", m);
    }
}
pub fn color(s: &str) -> Option<Col> {
    s.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()).map(Col::hex)
}

fn want(a: &App, out: &str, size: (u32, u32)) -> Want {
    Want { src: path_for(a, out), fit: a.store.str("look", "wallpaperFit", "fill").into(), color: a.store.str("look", "wallpaperColor", "#1c1c1e").into(), size }
}
/// The settings changed: loads what is different, and fades to it.
pub fn changed(a: &mut App) {
    for (id, out) in a.wins.iter().filter(|w| w.spec.name == "wallpaper").map(|w| (w.id, w.spec.output.clone())).collect::<Vec<_>>() {
        if let Some(old) = a.s.wallpaper.shown.get(&id).cloned() {
            let new = want(a, &out, old.size);
            if new != old {
                let from = (!a.theme.calm).then_some(old);
                load_for(a, id, new, from);
            }
        }
    }
}
fn load_for(a: &mut App, id: u32, w: Want, from: Option<Want>) {
    a.s.wallpaper.shown.insert(id, w.clone());
    let job = w.clone();
    a.bg(move || (compose(&job), from.map(|f| compose(&f))), move |a, (new, old)| {
        // Something else may have been picked meanwhile.
        if a.s.wallpaper.shown.get(&id) == Some(&w) {
            let fade = Tween::new(0., 1., if old.is_some() { 350 } else { 0 }, Ease::Linear);
            if let Some(out) = a.wins.iter().find(|w| w.id == id).map(|w| w.spec.output.clone()) {
                a.s.wallpaper.bright.insert(out, brightness(&new));
                a.redraw("bar");
            }
            a.s.wallpaper.ready.insert(id, Frame { new, old, fade });
            a.redraw_win(id);
        }
    });
}
fn compose(w: &Want) -> Pixmap {
    let mut p = Pixmap::new(w.size.0.max(1), w.size.1.max(1)).unwrap();
    let mut c = Canvas::new(p.as_mut(), 1.);
    let all = r(0., 0., w.size.0 as f32, w.size.1 as f32);
    c.rect(all, 0., color(&w.src).or(color(&w.color)).unwrap_or(Col::hex(0x1c1c1e)));
    if color(&w.src).is_none() && !w.src.is_empty() {
        let (f, own) = (Path::new(&w.src), 16384);
        match w.fit.as_str() {
            "fit" => if let Some(i) = load(f, w.size.0, w.size.1, false) { c.image_fit(&i, all, 0., 1.) },
            "center" => if let Some(i) = load(f, own, own, false) { c.image(&i, all.mid(i.width() as f32, i.height() as f32), 0., 1.) },
            "tile" => if let Some(i) = load(f, own, own, false) {
                let (iw, ih) = (i.width() as f32, i.height() as f32);
                for y in 0..(all.h / ih).ceil() as i32 {
                    for x in 0..(all.w / iw).ceil() as i32 {
                        c.image(&i, r(x as f32 * iw, y as f32 * ih, iw, ih), 0., 1.);
                    }
                }
            },
            _ => if let Some(i) = load(f, w.size.0, w.size.1, true) { c.image(&i, all, 0., 1.) },
        }
    }
    p
}
fn view(a: &mut App, ui: &mut Ui) {
    ui.input_only(vec![]);
    let (id, size) = (ui.win, (ui.c.px.width(), ui.c.px.height()));
    let out = ui.out.clone();
    if let Some(f) = a.s.wallpaper.ready.remove(&id).filter(|f| (f.new.width(), f.new.height()) == size) {
        let k = (f.fade.at(ui.now) * 256.) as i32;
        let to = ui.c.px.data_mut();
        match &f.old {
            Some(old) if k < 256 => {
                for ((t, o), n) in to.iter_mut().zip(old.data()).zip(f.new.data()) {
                    *t = (*o as i32 + (((*n as i32 - *o as i32) * k) >> 8)) as u8;
                }
                a.s.wallpaper.ready.insert(id, f);
                ui.again();
            }
            _ => to.copy_from_slice(f.new.data()),
        }
        return;
    }
    ui.c.rect(ui.all(), 0., Col::hex(0x1c1c1e));
    let w = want(a, &out, size);
    load_for(a, id, w, None);
}

// ---- pictures on disk
/// All pictures below a folder, one group for each folder that has some
pub fn pictures(root: &Path) -> Vec<(PathBuf, Vec<PathBuf>)> {
    fn walk(d: &Path, depth: u32, out: &mut Vec<(PathBuf, Vec<PathBuf>)>) {
        let Ok(l) = std::fs::read_dir(d) else { return };
        let (mut files, mut dirs) = (vec![], vec![]);
        for e in l.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')) {
            let p = e.path();
            if is_picture(&p) { files.push(p) } else if p.is_dir() { dirs.push(p) }
        }
        files.sort();
        dirs.sort_by_key(|d| d.to_string_lossy().to_lowercase());
        if !files.is_empty() {
            out.push((d.into(), files));
        }
        if depth < 6 {
            dirs.iter().for_each(|d| walk(d, depth + 1, out));
        }
    }
    let mut v = vec![];
    walk(root, 0, &mut v);
    v
}
pub fn is_picture(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["jpg", "jpeg", "png", "webp"].contains(&e.to_string_lossy().to_lowercase().as_str()))
}
pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Runs every minute: another picture when it is time
pub fn minute(a: &mut App) {
    let every = a.store.num("look", "rotate", 0.) as i64 * 60;
    let since = unix_now() - a.store.num("look", "rotatedAt", 0.) as i64;
    if every > 0 && since >= every - 30 {
        next(a);
    }
}
/// Another picture from the chosen folder, or else from where the current one is
pub fn next(a: &mut App) {
    a.set("look", "rotatedAt", unix_now().into());
    let now = PathBuf::from(path(a));
    let dir = match a.store.str("look", "rotateFolder", "") {
        // A solid colour has no folder.
        "" if !now.is_absolute() => a.store.str("look", "wallpaperFolder", &format!("{}/Pictures/Wallpapers", crate::sys::home())).into(),
        "" => now.parent().map(PathBuf::from).unwrap_or_default(),
        d => d.into(),
    };
    let shuffle = a.store.bool("look", "shuffle", true);
    a.bg(move || {
        let mut l: Vec<PathBuf> = pictures(&dir).into_iter().flat_map(|g| g.1).collect();
        let at = l.iter().position(|p| *p == now);
        if l.len() < 2 {
            return None;
        }
        if shuffle {
            at.map(|i| l.remove(i));
            let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.subsec_nanos() as usize / 1000;
            Some(l.swap_remove(n % l.len()))
        } else {
            let n = at.map_or(0, |i| i + 1) % l.len();
            Some(l.swap_remove(n))
        }
    }, |a, p| if let Some(p) = p {
        a.set("look", key(a), p.to_string_lossy().as_ref().into());
    });
}
