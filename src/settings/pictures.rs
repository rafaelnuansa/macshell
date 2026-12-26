//! The wallpaper page: folders of pictures as small copies, which are kept on disk
use super::Page;
use crate::{app::{App, output}, gfx::*, ui::*, wallpaper};
use serde_json::json;
use smithay_client_toolkit::seat::keyboard::Keysym as K;
use std::{collections::{HashMap, HashSet}, hash::{Hash, Hasher}, path::{Path, PathBuf}, rc::Rc, sync::{Arc, Condvar, Mutex}};
use tiny_skia::Pixmap;

/// Lives while the page is open
#[derive(Default)]
pub struct Library {
    /// Folders with pictures, and the folder they were found from
    groups: Vec<(PathBuf, Vec<PathBuf>)>,
    /// Folders in ~/Pictures that could be added
    more: Vec<PathBuf>,
    thumbs: HashMap<PathBuf, Option<Img>>,
    asked: HashSet<PathBuf>,
    queue: Option<Arc<Queue>>,
    /// Screen to choose for; empty is all
    screen: String,
    loaded: bool,
    /// Folder whose pictures are shown; None is the one with the current picture
    open: Option<PathBuf>,
    /// Everything instead of the first lines: of the folders, of the pictures
    all: (bool, bool),
}
#[derive(Default)]
struct Queue {
    jobs: Mutex<(Vec<PathBuf>, bool)>, // and whether it is over
    wake: Condvar,
}
pub const TW: f32 = 146.;
pub const TH: f32 = 91.;
const KEEP: usize = 60; // small copies in memory, 200 KB each
const LINES: usize = 4;
const FOLDER: (f32, f32) = (104., 66.);

fn folders(a: &App) -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from(a.store.str("look", "wallpaperFolder", &format!("{}/Pictures/Wallpapers", crate::sys::home())))];
    v.extend(a.store.get("look", "wallpaperFolders").as_array().into_iter().flatten().filter_map(|f| f.as_str().map(PathBuf::from)));
    v
}
pub fn load(a: &mut App, on: bool) {
    let screen = std::mem::take(&mut a.s.settings.lib.screen);
    if let Some(q) = a.s.settings.lib.queue.take() {
        q.jobs.lock().unwrap().1 = true;
        q.wake.notify_all();
    }
    a.s.settings.lib = Library { screen, ..Library::default() };
    if !on {
        return;
    }
    let (dirs, q) = (folders(a), Arc::new(Queue::default()));
    a.s.settings.lib.queue = Some(q.clone());
    let cache = a.store.dir.join("thumbs");
    let _ = std::fs::create_dir_all(&cache);
    for _ in 0..2 {
        let (q, tx, cache) = (q.clone(), a.tx.clone(), cache.clone());
        std::thread::spawn(move || loop {
            let mut j = q.jobs.lock().unwrap();
            let p = loop {
                if j.1 { return }
                match (!j.0.is_empty()).then(|| j.0.remove(0)) { Some(p) => break p, None => j = q.wake.wait(j).unwrap() }
            };
            drop(j);
            let t = thumb(&p, &cache);
            tx.send(move |a| {
                let l = &mut a.s.settings.lib;
                l.asked.remove(&p);
                l.thumbs.insert(p, t.map(Rc::new));
                a.redraw("settings");
            });
        });
    }
    a.bg(move || {
        let groups: Vec<_> = dirs.iter().flat_map(|d| wallpaper::pictures(d)).collect();
        // Any other folder in ~/Pictures with pictures in it
        let mut more: Vec<PathBuf> = std::fs::read_dir(format!("{}/Pictures", crate::sys::home())).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.is_dir() && !dirs.contains(p) && !p.ends_with("Screenshots") && !p.file_name().unwrap().to_string_lossy().starts_with('.') && !wallpaper::pictures(p).is_empty()).collect();
        more.sort();
        (groups, more)
    }, |a, (groups, more)| {
        let l = &mut a.s.settings.lib;
        (l.groups, l.more, l.loaded) = (groups, more, true);
        a.redraw("settings");
    });
}
/// A small copy, from the disk when it was made before
fn thumb(p: &Path, cache: &Path) -> Option<Pixmap> {
    let m = std::fs::metadata(p).ok()?;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (p, m.len(), m.modified().ok()).hash(&mut h);
    let file = cache.join(format!("{:016x}.jpg", h.finish()));
    let (w, h) = (TW as u32 * 2, TH as u32 * 2);
    if let Some(t) = crate::gfx::load(&file, w, h, false) {
        return Some(t);
    }
    let t = crate::gfx::load(p, w, h, true)?;
    let rgb: Vec<u8> = t.data().chunks_exact(4).flat_map(|c| [c[2], c[1], c[0]]).collect();
    let mut out = vec![];
    let e = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    if image::ImageEncoder::write_image(e, &rgb, w, h, image::ExtendedColorType::Rgb8).is_ok() {
        let _ = std::fs::write(&file, out);
    }
    Some(t)
}
/// Draws the small copy, or asks for it
pub fn draw_thumb(a: &mut App, ui: &mut Ui, b: R, p: &Path) {
    let ink = ui.th.ink;
    if let Some(c) = wallpaper::color(&p.to_string_lossy()) {
        return ui.c.rect(b, 8., c);
    }
    let l = &mut a.s.settings.lib;
    match l.thumbs.get(p) {
        Some(Some(t)) => ui.c.image(t, b, 8., 1.),
        Some(None) => {
            ui.c.rect(b, 8., ink.a(0.07));
            ui.glyph(b, "image", 22., ink.a(0.3));
        }
        None => {
            ui.c.rect(b, 8., ink.a(0.07));
            if let (true, Some(q)) = (l.asked.insert(p.into()), &l.queue) {
                q.jobs.lock().unwrap().0.push(p.into());
                q.wake.notify_one();
            }
        }
    }
}

/// Asks for a file or folder with zenity; nothing happens on Cancel.
pub fn ask(a: &mut App, folder: bool, done: impl FnOnce(&mut App, String) + Send + 'static) {
    a.bg(move || {
        let mut c = vec!["zenity", "--file-selection"];
        c.extend(if folder { ["--directory", "--title=Choose a Folder"] } else { ["--file-filter=Pictures | *.jpg *.jpeg *.png *.webp *.gif *.JPG *.PNG", "--title=Choose a Picture"] });
        output(&c)
    }, move |a, (t, ok)| if ok && !t.trim().is_empty() {
        done(a, t.trim().into());
    });
}
fn set(a: &mut App, src: &str) {
    let s = a.s.settings.lib.screen.clone();
    wallpaper::pick(a, &s, src);
}
fn current(a: &App) -> String {
    wallpaper::path_for(a, &a.s.settings.lib.screen)
}

pub fn build(p: &mut Page) {
    let now = current(p.a);
    let outs: Vec<String> = p.a.outs.iter().map(|o| o.name.clone()).collect();
    p.group("");
    p.custom("Current wallpaper", |_, _| 118., move |a, ui, b| {
        let t = r(b.x + 14., b.y + 14., 144., 90.);
        let src = current(a);
        draw_thumb(a, ui, t, Path::new(&src));
        let x = t.right() + 16.;
        let w = b.right() - x - 14.;
        let name = Path::new(&src).file_stem().map_or(String::new(), |s| s.to_string_lossy().replace(['_', '-'], " "));
        ui.text(r(x, b.y + 14., w, 20.), if name.is_empty() { "No picture" } else if src.starts_with('#') { "Solid colour" } else { &name }, font(14.).semi(), Al::Left);
        let dir = Path::new(&src).parent().map_or(String::new(), |d| d.to_string_lossy().replacen(&crate::sys::home(), "~", 1));
        let dim = ui.th.dim();
        ui.text(r(x, b.y + 35., w, 16.), &dir, font(11.5).color(dim), Al::Left);
        let k = ((w - 8.) / 2.).min(124.);
        ui.button(r(x, b.y + 74., k, 28.), "Choose File…", false, true, |a| ask(a, false, |a, f| set(a, &f)));
        ui.button(r(x + k + 8., b.y + 74., k, 28.), "Next Picture", false, true, wallpaper::next);
    });
    if outs.len() > 1 {
        let s = &p.a.s.settings.lib.screen;
        let at = if s.is_empty() { Some(0) } else { outs.iter().position(|o| o == s).map(|i| i + 1) };
        let mut names = vec!["All".to_string()];
        names.extend(outs.iter().cloned());
        p.choice_by("Display", names, at, move |a, i| a.s.settings.lib.screen = i.checked_sub(1).map_or(String::new(), |i| outs[i].clone())).words("monitor screen").note("Which one the next picture is for");
    }
    p.choice("Picture fit", "look.wallpaperFit", "fill", &wallpaper::FITS).words("scale stretch tile center");
    let pair = p.a.store.bool("look", "wallpaperPair", false);
    let light = p.a.theme.light;
    p.switch("Another picture in light mode", "look.wallpaperPair", false).words("dark appearance").note(if !pair { "" } else if light { "You are choosing the one for light mode" } else { "You are choosing the one for dark mode" });

    browse(p);
    p.group("Change by itself");
    p.pick("Change picture", "look.rotate", 0., &[(0., "Never"), (5., "Every 5 minutes"), (15., "Every 15 minutes"), (30., "Every 30 minutes"), (60., "Every hour"), (1440., "Every day")]).words("rotate slideshow automatic").then(|a| a.set("look", "rotatedAt", wallpaper::unix_now().into()));
    if p.a.store.num("look", "rotate", 0.) > 0. {
        p.switch("Shuffle", "look.shuffle", true).words("random");
        let dirs: Vec<PathBuf> = p.a.s.settings.lib.groups.iter().map(|g| g.0.clone()).collect();
        let now = p.a.store.str("look", "rotateFolder", "");
        let at = if now.is_empty() { Some(0) } else { dirs.iter().position(|d| d.to_string_lossy() == now).map(|i| i + 1) };
        let mut names = vec!["Folder of the picture".to_string()];
        names.extend(dirs.iter().map(|d| title(d)));
        p.choice_by("Pictures from", names, at, move |a, i| a.set("look", "rotateFolder", i.checked_sub(1).map_or(String::new(), |i| dirs[i].to_string_lossy().into()).into())).reset("look.rotateFolder");
    }

    p.group("Colours");
    const SOLID: [u32; 12] = [0x1c1c1e, 0x3a3a3c, 0x8e8e93, 0xe5e5ea, 0x1f3a5f, 0x3478c6, 0x5e9eff, 0x2f6b5e, 0x7fb685, 0x7d5ba6, 0xc65b7c, 0xe0a458];
    let hex = |c: u32| format!("#{c:06x}");
    p.dots("Solid colour", SOLID.iter().map(|c| Col::hex(*c)).collect(), SOLID.iter().position(|c| hex(*c) == now), move |a, i| set(a, &hex(SOLID[i]))).words("color plain background");
    let edge = p.a.store.str("look", "wallpaperColor", "#1c1c1e").to_string();
    if p.a.store.str("look", "wallpaperFit", "fill") != "fill" {
        p.dots("Around the picture", SOLID.iter().map(|c| Col::hex(*c)).collect(), SOLID.iter().position(|c| hex(*c) == edge), move |a, i| a.set("look", "wallpaperColor", hex(SOLID[i]).into())).or("look.wallpaperColor", "#1c1c1e".into()).words("color border");
    }

    p.group("Folders");
    let own: Vec<String> = p.a.store.get("look", "wallpaperFolders").as_array().into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).collect();
    let save = |a: &mut App, l: Vec<String>| {
        a.set("look", "wallpaperFolders", json!(l));
        load(a, true);
    };
    for f in &own {
        let l: Vec<String> = own.iter().filter(|x| *x != f).cloned().collect();
        p.button(f.replacen(&crate::sys::home(), "~", 1), "Remove", move |a| save(a, l.clone()));
    }
    for d in p.a.s.settings.lib.more.clone() {
        let mut l = own.clone();
        l.push(d.to_string_lossy().into());
        p.button(d.to_string_lossy().replacen(&crate::sys::home(), "~", 1), "Add", move |a| save(a, l.clone()));
    }
    p.button("Another folder", "Add Folder…", |a| ask(a, true, |a, f| {
        let mut l = a.store.get("look", "wallpaperFolders").as_array().cloned().unwrap_or_default();
        l.push(f.into());
        a.set("look", "wallpaperFolders", l.into());
        load(a, true);
    })).words("wallpaper pictures");
}
/// "Wallpapers › mountain"
fn title(d: &Path) -> String {
    let name = |p: &Path| p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
    match d.parent() {
        Some(p) if name(p) != "Pictures" => format!("{} › {}", name(p), name(d)),
        _ => name(d),
    }
}
fn columns(w: f32) -> usize {
    ((w - 12.) / (TW + 12.)).floor().max(1.) as usize
}
/// The folder whose pictures are shown
fn opened(a: &App) -> Option<usize> {
    let l = &a.s.settings.lib;
    let now = current(a);
    let of = |d: &Path| l.groups.iter().position(|g| g.0 == d);
    l.open.as_deref().and_then(of).or_else(|| of(Path::new(&now).parent()?)).or((!l.groups.is_empty()).then_some(0))
}
/// How many folders are shown: full lines, and always the open one
fn tiles(a: &mut App) -> usize {
    let n = a.s.settings.lib.groups.len();
    if a.s.settings.lib.all.0 {
        return n;
    }
    let c = super::tile_grid(n, FOLDER.0, super::row_width(a)).0;
    let few = c * if c < 5 { 3 } else { 2 };
    n.min(few.max((opened(a).unwrap_or(0) + 1).div_ceil(c) * c))
}
/// Folders as tiles, and below them the pictures of the open one
fn browse(p: &mut Page) {
    p.group("Pictures");
    let Some(open) = opened(p.a) else {
        let s = if p.a.s.settings.lib.loaded { "Put pictures in ~/Pictures/Wallpapers to see them here" } else { "Looking for pictures…" };
        p.text(s, "");
        return;
    };
    let (shown, wide) = (tiles(p.a), super::row_width(p.a));
    let l = &p.a.s.settings.lib;
    let (all, n) = (l.all, l.groups.len());
    let names: Vec<String> = l.groups[..shown].iter().map(|g| g.0.file_name().map_or(String::new(), |n| n.to_string_lossy().into())).collect();
    let (count, dir) = (l.groups[open].1.len(), title(&l.groups[open].0));
    if n > 1 {
        p.tiles("Folders", names, Some(open), FOLDER, draw_folder, |a, i| {
            let l = &mut a.s.settings.lib;
            l.open = l.groups.get(i).map(|g| g.0.clone());
            l.all.1 = false;
        }).words("wallpaper album");
        if n > shown || all.0 {
            p.button(format!("{n} folders"), if all.0 { "Show Less" } else { "Show More" }, |a| a.s.settings.lib.all.0 ^= true);
        }
    }
    p.group(&dir);
    p.custom("", grid_height, grid).keys(arrows);
    if count > LINES * columns(wide) {
        p.button(format!("{count} pictures"), if all.1 { "Show Less" } else { "Show More" }, |a| a.s.settings.lib.all.1 ^= true);
    }
}
fn draw_folder(a: &mut App, ui: &mut Ui, b: R, i: usize) {
    let Some((first, n)) = a.s.settings.lib.groups.get(i).map(|g| (g.1[0].clone(), g.1.len())) else { return };
    // The tab of a folder looks out behind its picture.
    let c = ui.th.primary.a(0.55);
    ui.c.rect(r(b.x + 6., b.y - 5., 38., 14.), 5., c);
    draw_thumb(a, ui, b, &first);
    let t = n.to_string();
    let w = ui.width(&t, font(10.5).semi()) + 12.;
    let k = r(b.right() - w - 5., b.bottom() - 21., w, 16.);
    ui.c.rect(k, 8., Col::BLACK.a(0.55));
    ui.text(k, &t, font(10.5).semi().color(Col::WHITE), Al::Center);
}
fn grid_height(a: &App, w: f32) -> f32 {
    let Some(i) = opened(a) else { return 0. };
    let lines = a.s.settings.lib.groups[i].1.len().div_ceil(columns(w));
    let lines = if a.s.settings.lib.all.1 { lines } else { lines.min(LINES) };
    lines as f32 * (TH + 12.) + 12.
}
fn grid(a: &mut App, ui: &mut Ui, b: R) {
    let Some(open) = opened(a) else { return };
    let th = ui.th;
    let shown = tiles(a);
    let groups = std::mem::take(&mut a.s.settings.lib.groups);
    let files = &groups[open].1;
    let view = ui.clip.unwrap_or(ui.all());
    let c = columns(b.w);
    let step = (b.w - 12.) / c as f32;
    let now = current(a);
    let mut drawn = HashSet::new();
    // Only the lines on screen
    let line = |y: f32| (y - b.y - 12.) / (TH + 12.);
    let lines = if a.s.settings.lib.all.1 { usize::MAX } else { LINES };
    let first = line(view.y).floor().max(0.) as usize;
    let last = (line(view.bottom()).ceil().max(0.) as usize).min(lines);
    for (i, f) in files.iter().enumerate().take(last * c).skip(first * c) {
        let m = r(b.x + 6. + (i % c) as f32 * step + (step - TW) / 2., b.y + 12. + (i / c) as f32 * (TH + 12.), TW, TH);
        draw_thumb(a, ui, m, f);
        drawn.insert(f.clone());
        let src = f.to_string_lossy().to_string();
        let on = src == now;
        let over = ui.click(m, move |a| { super::click_away(a); set(a, &src) });
        if on {
            ui.c.border(m.inset(-3.), 11., 3., th.primary);
        } else if over {
            ui.c.border(m.inset(-2.), 10., 2., th.ink.a(0.3));
        }
    }
    // The tiles of the folders stay wanted too.
    drawn.extend(groups.iter().take(shown).map(|g| g.1[0].clone()));
    let l = &mut a.s.settings.lib;
    l.groups = groups;
    // What was scrolled away needs neither work nor memory.
    if let Some(q) = &l.queue {
        let asked = &mut l.asked;
        q.jobs.lock().unwrap().0.retain(|p| drawn.contains(p) || !asked.remove(p) || p.to_string_lossy() == now);
    }
    if l.thumbs.len() > KEEP {
        l.thumbs.retain(|p, _| drawn.contains(p) || p.to_string_lossy() == now);
    }
}
/// Arrow keys choose the neighbour picture.
fn arrows(a: &mut App, k: &Key) -> bool {
    let d = match k.sym { K::Left => -1, K::Right => 1, _ => return false };
    let now = PathBuf::from(current(a));
    let Some(i) = opened(a) else { return true };
    let l = &a.s.settings.lib.groups[i].1;
    let at = l.iter().position(|p| **p == now).map_or(0, |i| (i as i32 + d).rem_euclid(l.len() as i32) as usize);
    let src = l[at].to_string_lossy().to_string();
    set(a, &src);
    true
}
