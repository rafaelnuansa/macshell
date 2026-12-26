//! Desktop entries: reading, finding and starting apps
use crate::app::App;
use std::{collections::{HashMap, HashSet}, fs, path::{Path, PathBuf}, rc::Rc, time::SystemTime};

/// Kinds of apps, and a glyph for each
pub const GROUPS: [(&str, &str); 9] = [
    ("Internet", "language"), ("Office", "description"), ("Graphics", "palette"), ("Media", "movie"), ("Games", "sports_esports"),
    ("Development", "code"), ("Education", "star"), ("System", "settings"), ("Utilities", "widgets"),
];
/// By the freedesktop categories. Order matters: a game for learning is a game.
fn group_of(categories: &str) -> &'static str {
    let has = |l: &[&str]| categories.split(';').any(|c| l.contains(&c));
    match () {
        _ if has(&["Game"]) => "Games",
        _ if has(&["Network"]) => "Internet",
        _ if has(&["Office"]) => "Office",
        _ if has(&["Graphics"]) => "Graphics",
        _ if has(&["AudioVideo", "Audio", "Video"]) => "Media",
        _ if has(&["Development"]) => "Development",
        _ if has(&["Education", "Science"]) => "Education",
        _ if has(&["System", "Settings", "PackageManager"]) => "System",
        _ => "Utilities",
    }
}
#[derive(Default, Debug)]
pub struct Entry {
    pub id: String, // without .desktop
    pub path: PathBuf,
    pub name: String,
    pub generic: String,
    pub comment: String,
    pub icon: String,
    pub exec: Vec<String>,
    pub dir: String,
    pub wm_class: String,
    pub keywords: Vec<String>,
    /// One of `GROUPS`
    pub group: &'static str,
    pub terminal: bool,
    pub hidden: bool,
    pub actions: Vec<Action>,
}
#[derive(Default, Debug, Clone)]
pub struct Action {
    pub name: String,
    pub icon: String,
    pub exec: Vec<String>,
}
#[derive(Default)]
pub struct Apps {
    pub list: Vec<Rc<Entry>>,
    found: HashMap<String, Option<Rc<Entry>>>,
    stamp: Vec<Option<SystemTime>>,
}

fn dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut v = vec![PathBuf::from(std::env::var("XDG_DATA_HOME").unwrap_or(format!("{home}/.local/share")))];
    let all = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    v.extend(all.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    for d in ["/usr/local/share", "/usr/share", "/var/lib/flatpak/exports/share"] {
        v.push(d.into());
    }
    v.push(format!("{home}/.local/share/flatpak/exports/share").into());
    let mut seen = HashSet::new();
    v.retain(|d| seen.insert(d.clone()));
    v.into_iter().map(|d| d.join("applications")).collect()
}

impl Apps {
    /// Reads the entries again when a folder changed. True when it did.
    pub fn refresh(&mut self) -> bool {
        let stamp: Vec<_> = dirs().iter().map(|d| fs::metadata(d).and_then(|m| m.modified()).ok()).collect();
        if stamp == self.stamp {
            return false;
        }
        self.stamp = stamp;
        self.found.clear();
        self.list.clear();
        let mut seen = HashSet::new();
        for d in dirs() {
            scan(&d, &d, &mut |id, path| {
                if seen.insert(id.clone()) {
                    if let Some(e) = parse(id, path) {
                        self.list.push(Rc::new(e));
                    }
                }
            });
        }
        self.list.sort_by_key(|e| e.name.to_lowercase());
        true
    }
    pub fn by_id(&self, id: &str) -> Option<Rc<Entry>> {
        self.list.iter().find(|e| e.id.eq_ignore_ascii_case(id)).cloned()
    }
    /// The entry of a window's app id, even when they don't quite match
    pub fn lookup(&mut self, app_id: &str) -> Option<Rc<Entry>> {
        if app_id.is_empty() {
            return None;
        }
        if let Some(e) = self.found.get(app_id) {
            return e.clone();
        }
        let steam = app_id.strip_prefix("steam_app_").map(|n| format!("steam_icon_{n}"));
        let id = steam.as_deref().unwrap_or(app_id).to_lowercase();
        let tail = |s: &str| s.rsplit('.').next().unwrap_or(s).to_lowercase();
        let e = self.by_id(&id).or_else(|| {
            let l = &self.list;
            l.iter().find(|e| e.wm_class.to_lowercase() == id)
                .or_else(|| l.iter().find(|e| tail(&e.id) == tail(&id)))
                .or_else(|| l.iter().find(|e| e.name.to_lowercase() == id))
                .or_else(|| l.iter().find(|e| !e.hidden && e.exec.first().is_some_and(|x| x.rsplit('/').next() == Some(&id))))
                .cloned()
        });
        self.found.insert(app_id.into(), e.clone());
        e
    }
    pub fn icon(&mut self, app_id: &str) -> String {
        match app_id {
            "macshell" | "org.quickshell" => "preferences-system".into(),
            _ => self.lookup(app_id).map(|e| e.icon.clone()).filter(|i| !i.is_empty()).unwrap_or(app_id.to_string()),
        }
    }
}

fn scan(root: &Path, dir: &Path, f: &mut dyn FnMut(String, &Path)) {
    let Ok(l) = fs::read_dir(dir) else { return };
    for e in l.flatten() {
        let p = e.path();
        if p.is_dir() {
            scan(root, &p, f);
        } else if p.extension().is_some_and(|x| x == "desktop") {
            let id = p.strip_prefix(root).unwrap().with_extension("").to_string_lossy().replace('/', "-");
            f(id, &p);
        }
    }
}

fn parse(id: String, path: &Path) -> Option<Entry> {
    let text = fs::read_to_string(path).ok()?;
    let mut e = Entry { id, path: path.into(), group: "Utilities", ..Entry::default() };
    let (mut group, mut order, mut actions) = (String::new(), vec![], HashMap::<String, Action>::new());
    let list = |v: &str| v.split(';').filter(|s| !s.is_empty()).map(String::from).collect::<Vec<_>>();
    let icon = |v: &str| v.to_string();
    let (mut exec, mut try_exec, mut kind) = (String::new(), String::new(), String::new());
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            group = l.trim_matches(['[', ']']).into();
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim().replace("\\s", " "));
        if group == "Desktop Entry" {
            match k {
                "Name" => e.name = v,
                "GenericName" => e.generic = v,
                "Comment" => e.comment = v,
                "Icon" => e.icon = icon(&v),
                "Exec" => exec = v,
                "TryExec" => try_exec = v,
                "Type" => kind = v,
                "Path" => e.dir = v,
                "StartupWMClass" => e.wm_class = v,
                "Categories" => e.group = group_of(&v),
                "Keywords" => e.keywords = list(&v),
                "Terminal" => e.terminal = v == "true",
                "NoDisplay" => e.hidden |= v == "true",
                "Hidden" if v == "true" => return None,
                "OnlyShowIn" => e.hidden |= !list(&v).iter().any(|d| d == "niri"),
                "Actions" => order = list(&v),
                _ => {}
            }
        } else if let Some(a) = group.strip_prefix("Desktop Action ") {
            let a = actions.entry(a.into()).or_default();
            match k {
                "Name" => a.name = v,
                "Icon" => a.icon = icon(&v),
                "Exec" => a.exec = split(&v, "", "", path),
                _ => {}
            }
        }
    }
    if kind != "Application" || e.name.is_empty() {
        return None;
    }
    if !try_exec.is_empty() && !on_path(&try_exec) {
        return None;
    }
    e.exec = split(&exec, &e.name, &e.icon, path);
    e.actions = order.iter().filter_map(|o| actions.remove(o)).filter(|a| !a.name.is_empty() && !a.exec.is_empty()).collect();
    Some(e)
}
pub fn on_path(cmd: &str) -> bool {
    if cmd.contains('/') {
        return Path::new(cmd).exists();
    }
    std::env::var("PATH").unwrap_or_default().split(':').any(|d| Path::new(d).join(cmd).exists())
}
/// Exec= into arguments, without the %u style codes
fn split(s: &str, name: &str, icon: &str, path: &Path) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '\\' => cur.extend(it.next()),
            '"' => (quoted, any) = (!quoted, true),
            ' ' if !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            '%' => match it.next() {
                Some('%') => cur.push('%'),
                Some('c') => cur.push_str(name),
                Some('k') => cur.push_str(&path.to_string_lossy()),
                Some('i') if !icon.is_empty() => {
                    out.push("--icon".into());
                    cur.push_str(icon);
                }
                _ => {}
            },
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

impl App {
    /// Starts an app or one of its actions. niri runs it, so it outlives this shell.
    pub fn launch(&mut self, e: &Entry, action: Option<usize>) {
        let mut cmd = match action {
            Some(i) => e.actions[i].exec.clone(),
            None => e.exec.clone(),
        };
        if e.terminal {
            cmd.splice(0..0, ["alacritty".into(), "-e".into()]);
        }
        if !e.dir.is_empty() {
            cmd.splice(0..0, ["env".into(), "-C".into(), e.dir.clone()]);
        }
        let n = self.store.num("usage", &e.id, 0.) as i64 + 1;
        self.set("usage", &e.id, n.into());
        self.niri_spawn(&cmd);
    }
}
