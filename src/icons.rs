//! Icon theme lookup and a cache of drawn icons
use crate::gfx::{Img, load};
use std::{collections::HashMap, fs, path::{Path, PathBuf}, rc::Rc};

#[derive(Default)]
pub struct Icons {
    cache: HashMap<(String, u32, bool), Option<Img>>,
    // Per theme (dark, light): icon name -> best file. Read once; themes have thousands of files.
    /// Chosen in the settings, for both looks
    pub theme: Option<String>,
    index: [Option<Index>; 2],
}
/// Best file of each name. Folders are kept once: a full path for each of 15,000 icons takes megabytes.
#[derive(Default)]
struct Index {
    dirs: Vec<PathBuf>,
    /// Folder, score, whether it is an SVG
    files: HashMap<Box<str>, (u16, u16, bool)>,
}
pub const DARK: &str = "MacTahoe-SF-dark";
pub const LIGHT: &str = "MacTahoe-light";

pub fn dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or("/".into());
    vec![format!("{home}/.local/share/icons").into(), format!("{home}/.icons").into(), "/usr/share/icons".into(), "/var/lib/flatpak/exports/share/icons".into(), format!("{home}/.local/share/flatpak/exports/share/icons").into()]
}

impl Icons {
    /// `px`: real pixels. `name`: icon name, file path, or file:// address
    pub fn get(&mut self, name: &str, px: u32, light: bool) -> Option<Img> {
        if name.is_empty() || px == 0 {
            return None;
        }
        let key = (name.to_string(), px, light);
        if let Some(i) = self.cache.get(&key) {
            return i.clone();
        }
        if self.cache.len() > 400 {
            self.cache.clear();
        }
        let img = self.find(name, light).and_then(|p| load(&p, px, px, false)).map(Rc::new);
        self.cache.insert(key, img.clone());
        img
    }
    /// The first of these that exists
    pub fn first<'a>(&mut self, names: &[&'a str], light: bool) -> Option<&'a str> {
        names.iter().find(|n| self.find(n, light).is_some()).copied()
    }
    /// After new apps were installed
    pub fn forget(&mut self) {
        *self = Icons { theme: self.theme.take(), ..Icons::default() };
    }
    pub fn find(&mut self, name: &str, light: bool) -> Option<PathBuf> {
        let name = name.strip_prefix("file://").unwrap_or(name);
        if name.starts_with('/') {
            let p = PathBuf::from(name);
            return p.exists().then_some(p);
        }
        let own = self.theme.as_deref();
        let ix = self.index[light as usize].get_or_insert_with(|| index(own.unwrap_or(if light { LIGHT } else { DARK })));
        // Some apps ask for a file name
        let stem = name.trim_end_matches(".png").trim_end_matches(".svg");
        if let Some((dir, _, svg)) = ix.files.get(stem) {
            return Some(ix.dirs[*dir as usize].join(format!("{stem}.{}", if *svg { "svg" } else { "png" })));
        }
        ["svg", "png"].iter().map(|e| PathBuf::from(format!("/usr/share/pixmaps/{stem}.{e}"))).find(|p| p.exists())
    }
}

/// Theme, then what it inherits, then hicolor; larger and scalable files win inside a theme.
fn index(theme: &str) -> Index {
    let mut order = vec![];
    fn add(name: &str, order: &mut Vec<String>) {
        if order.iter().any(|o| o == name) || order.len() > 8 {
            return;
        }
        order.push(name.into());
        for d in dirs() {
            if let Ok(t) = fs::read_to_string(d.join(name).join("index.theme")) {
                if let Some(l) = t.lines().find_map(|l| l.strip_prefix("Inherits=")) {
                    l.split(',').for_each(|n| add(n.trim(), order));
                }
                break;
            }
        }
    }
    add(theme, &mut order);
    order.retain(|o| o != "hicolor");
    order.push("hicolor".into());
    order.push("Adwaita".into());
    let mut map = Index::default();
    for (rank, t) in order.iter().enumerate() {
        for d in dirs() {
            walk(&d.join(t), 0, 0, 1000 * (order.len() - rank) as u16, &mut map);
        }
    }
    map.files.shrink_to_fit();
    map
}
fn walk(dir: &Path, depth: u32, size: u16, base: u16, map: &mut Index) {
    let Ok(list) = fs::read_dir(dir) else { return };
    let Ok(at) = u16::try_from(map.dirs.len()) else { return };
    map.dirs.push(dir.into());
    for e in list.flatten() {
        let n = e.file_name();
        let Some(n) = n.to_str() else { continue };
        let p = e.path();
        if let Some((stem, ext)) = n.rsplit_once('.').filter(|x| x.1 == "svg" || x.1 == "png") {
            // Symbolic icons are flat shapes, never what a dock wants.
            let score = base + size + (ext == "svg") as u16;
            if map.files.get(stem).is_none_or(|o| o.1 < score) {
                map.files.insert(stem.into(), (at, score, ext == "svg"));
            }
        } else if depth < 4 && !n.contains("symbolic") && !n.ends_with("@2x") && p.is_dir() {
            let s = if n == "scalable" { 512 } else { n.split('x').next().and_then(|v| v.parse::<u16>().ok()).map_or(size, |v| v.min(511)) };
            walk(&p, depth + 1, s, base, map);
        }
    }
}
