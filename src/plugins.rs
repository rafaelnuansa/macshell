//! Bar plugins, as for xbar and SwiftBar: programs called NAME.INTERVAL.EXT in the plugin folder.
//! Their output up to "---" goes in the bar, the rest is the menu. A plugin runs with the
//! user's rights, so only ones switched on in the settings ever run: those in `bar.items`.
use crate::{app::App, bar, gfx::*, menu::{self, At, Item, item, line}, ui::*};
use smithay_client_toolkit::reexports::calloop::RegistrationToken;
use std::{collections::HashMap, io::Read, os::unix::{fs::{MetadataExt, PermissionsExt}, process::CommandExt}, path::{Path, PathBuf}, process::{Command, Stdio}, time::Duration};

#[derive(Default)]
pub struct State {
    pub list: Vec<Plugin>,
    /// Counts up to change what plugins with several titles show
    turn: usize,
    turning: bool,
}
#[derive(Default, Clone)]
pub struct Plugin {
    pub name: String, // the file name
    pub path: PathBuf,
    /// Seconds between runs, 0: only at the start and on refresh
    pub every: u64,
    pub title: String,
    pub about: String,
    pub author: String,
    /// What it printed, and what went wrong
    titles: Vec<Line>,
    menu: Vec<Line>,
    pub error: String,
    pub running: bool,
    timer: Option<RegistrationToken>,
}
const TIMEOUT: Duration = Duration::from_secs(20);
const EXAMPLES: [(&str, &str); 2] = [("network.5s.sh", include_str!("../plugins/network.5s.sh")), ("uptime.1m.sh", include_str!("../plugins/uptime.1m.sh"))];

pub fn folder() -> PathBuf {
    std::env::var("MACSHELL_PLUGINS").map_or_else(|_| format!("{}/.config/macshell/plugins", crate::sys::home()).into(), PathBuf::from)
}
pub fn start(a: &mut App) {
    scan(a);
    for p in a.s.plugins.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>() {
        run(a, &p);
    }
}
pub fn is_on(a: &App, name: &str) -> bool {
    let id = format!("plugin:{name}");
    bar::items(a).contains(&id)
}
/// Id in the bar, name, glyph and what it does, of all plugins: those of the bar, built-in ones, the user's
pub fn all(a: &App) -> Vec<[String; 4]> {
    let of = |id: String, x: &(&str, &str, &str, &str)| [id, x.1.into(), x.2.into(), x.3.into()];
    let mut l: Vec<_> = bar::ITEMS.iter().map(|x| of(x.0.into(), x)).collect();
    l.extend(crate::extras::ALL.iter().map(|x| of(format!("sys:{}", x.0), x)));
    l.extend(a.s.plugins.list.iter().map(|p| [format!("plugin:{}", p.name), p.title.clone(), "extension".into(), p.about.clone()]));
    l
}
/// Puts any plugin in a zone of the bar, or takes it out
pub fn place(a: &mut App, id: &str, to: Option<&str>) {
    bar::put(a, id, to);
    if let Some(n) = id.strip_prefix("plugin:") {
        run(a, n);
    }
}
/// Where it goes when it is switched on
pub fn home(id: &str) -> &'static str {
    if matches!(id, "logo" | "menus" | "sys:title") { "left" } else { "items" }
}

/// "10s", "5m", "1h", "1d" as seconds
fn interval(s: &str) -> Option<u64> {
    let n = s.trim_end_matches(|c: char| c.is_alphabetic());
    let unit = match &s[n.len()..] { "s" => 1, "m" => 60, "h" => 3600, "d" => 86400, "ms" => return Some(1), _ => return None };
    n.parse::<u64>().ok().map(|n| (n * unit).max(1))
}
/// Reads the folder again; what plugins printed stays.
pub fn scan(a: &mut App) {
    let mut old: HashMap<String, Plugin> = std::mem::take(&mut a.s.plugins.list).into_iter().map(|p| (p.name.clone(), p)).collect();
    let mut l = vec![];
    for e in std::fs::read_dir(folder()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(m) = std::fs::metadata(e.path()) else { continue };
        if name.starts_with('.') || !m.is_file() || m.mode() & 0o111 == 0 {
            continue;
        }
        let text = std::fs::File::open(e.path()).ok().map(|f| {
            let mut b = vec![];
            let _ = f.take(8 << 10).read_to_end(&mut b);
            String::from_utf8_lossy(&b).to_string()
        }).unwrap_or_default();
        let tag = |k: &str| ["xbar", "bitbar", "swiftbar"].iter().find_map(|f| text.split_once(&format!("<{f}.{k}>"))?.1.split_once("</").map(|t| t.0.trim().to_string())).unwrap_or_default();
        let mut parts = name.split('.');
        let short = parts.next().unwrap_or(&name).to_string();
        let every = parts.next().and_then(interval).unwrap_or(0);
        let title = Some(tag("title")).filter(|t| !t.is_empty()).unwrap_or(short);
        l.push(Plugin { path: e.path(), every, title, about: tag("desc"), author: tag("author"), name: name.clone(), ..old.remove(&name).unwrap_or_default() });
    }
    l.sort_by_key(|p| p.title.to_lowercase());
    // Those left are gone from the folder.
    for (_, mut p) in old {
        a.cancel(&mut p.timer);
    }
    a.s.plugins.list = l;
}
fn get<'a>(a: &'a mut App, name: &str) -> Option<&'a mut Plugin> {
    a.s.plugins.list.iter_mut().find(|p| p.name == name)
}
/// Runs it now if it is on, and again when it is due
pub fn run(a: &mut App, name: &str) {
    let on = is_on(a, name);
    let light = a.theme.light;
    let Some(p) = get(a, name) else { return };
    let mut t = p.timer.take();
    let busy = p.running;
    let path = p.path.clone();
    p.running = on;
    a.cancel(&mut t);
    if !on || busy {
        return;
    }
    let n = name.to_string();
    a.bg(move || trusted(&path).and_then(|_| execute(Command::new(&path).current_dir(path.parent().unwrap()).env("XBARDarkMode", (!light).to_string()).env("OS_APPEARANCE", if light { "Light" } else { "Dark" }))), move |a, r| {
        let Some(p) = get(a, &n) else { return };
        p.running = false;
        match r {
            Ok(t) => {
                (p.titles, p.menu) = parse(&t);
                p.error.clear();
            }
            Err(e) => p.error = e,
        }
        let (every, several) = (p.every, p.titles.len() > 1);
        if every > 0 && is_on(a, &n) {
            let m = n.clone();
            let t = a.after(every * 1000, move |a| {
                if let Some(p) = get(a, &m) {
                    p.timer = None;
                }
                run(a, &m);
            });
            if let Some(p) = get(a, &n) {
                p.timer = Some(t);
            }
        }
        if several && !a.s.plugins.turning {
            a.s.plugins.turning = true;
            a.after(5000, turn);
        }
        a.redraw("bar");
        a.redraw("settings");
    });
}
fn turn(a: &mut App) {
    a.s.plugins.turn += 1;
    let more = a.s.plugins.list.iter().any(|p| p.titles.len() > 1 && is_on(a, &p.name));
    a.s.plugins.turning = more;
    if more {
        a.after(5000, turn);
    }
    a.redraw("bar");
}
/// Only files of this user or root that nobody else can change
fn trusted(p: &Path) -> Result<(), String> {
    let m = std::fs::metadata(p).map_err(|e| e.to_string())?;
    let me = unsafe { libc::getuid() };
    if m.uid() != me && m.uid() != 0 {
        return Err("Not run: the file belongs to another user".into());
    }
    if m.mode() & 0o002 != 0 {
        return Err("Not run: every user can change this file (chmod o-w)".into());
    }
    Ok(())
}
/// The output of a program, which is stopped when it takes too long
fn execute(c: &mut Command) -> Result<String, String> {
    let mut c = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0).spawn().map_err(|e| e.to_string())?;
    let group = -(c.id() as i32);
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let guard = std::thread::spawn(move || {
        let late = wait.recv_timeout(TIMEOUT) == Err(std::sync::mpsc::RecvTimeoutError::Timeout);
        if late {
            unsafe { libc::kill(group, libc::SIGKILL) };
        }
        late
    });
    let read = |s: Option<Box<dyn Read + Send>>| std::thread::spawn(move || {
        let mut b = vec![];
        let _ = s.unwrap().take(256 << 10).read_to_end(&mut b);
        String::from_utf8_lossy(&b).to_string()
    });
    let (o, e) = (read(c.stdout.take().map(|s| Box::new(s) as _)), read(c.stderr.take().map(|s| Box::new(s) as _)));
    let (o, e) = (o.join().unwrap_or_default(), e.join().unwrap_or_default());
    let status = c.wait().map_err(|e| e.to_string())?;
    drop(done);
    if guard.join().unwrap_or(false) {
        return Err(format!("Stopped after {} seconds", TIMEOUT.as_secs()));
    }
    if status.success() { Ok(o) } else { Err(if e.trim().is_empty() { status.to_string() } else { e.trim().chars().take(600).collect() }) }
}

// ---- output
#[derive(Default, Clone, Debug, PartialEq)]
struct Line {
    depth: usize,
    text: String,
    rule: bool,
    with: HashMap<String, String>,
}
/// Titles for the bar, and the menu
fn parse(t: &str) -> (Vec<Line>, Vec<Line>) {
    let mut out = (vec![], vec![]);
    let mut menu = false;
    for l in t.lines().filter(|l| !l.trim().is_empty()) {
        if !menu {
            menu = l.trim() == "---";
            if !menu {
                out.0.push(parse_line(l));
            }
        } else {
            out.1.push(parse_line(l));
        }
    }
    out
}
fn parse_line(l: &str) -> Line {
    let mut rest = l;
    let mut depth = 0;
    while rest.starts_with("--") && rest.trim() != "---" {
        rest = &rest[2..];
        depth += 1;
    }
    if rest.trim() == "---" {
        return Line { depth, rule: true, ..Line::default() };
    }
    let (text, attrs) = rest.split_once('|').unwrap_or((rest, ""));
    let mut with = HashMap::new();
    let mut c = attrs.trim().chars().peekable();
    while c.peek().is_some() {
        let key: String = c.by_ref().take_while(|c| *c != '=').collect();
        let quote = c.next_if(|c| matches!(c, '"' | '\''));
        let v: String = c.by_ref().take_while(|c| quote.map_or(!c.is_whitespace(), |q| *c != q)).collect();
        with.insert(key.trim().to_lowercase(), v);
        while c.next_if(|c| c.is_whitespace()).is_some() {}
    }
    Line { depth, text: plain(text.trim()), rule: false, with }
}
/// Without terminal colour codes
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars();
    while let Some(x) = c.next() {
        if x == '\x1b' { c.by_ref().find(|c| c.is_ascii_alphabetic()); } else { out.push(x) }
    }
    out
}
impl Line {
    /// "red", "#f80", "#ff8800"; "light,dark" pairs as in SwiftBar
    fn color(&self, light: bool) -> Option<Col> {
        let mut l = self.with.get("color")?.split(',');
        let first = l.next()?;
        let c = if light { first } else { l.next().unwrap_or(first) };
        let named = [("red", 0xff453a), ("green", 0x30d158), ("blue", 0x0a84ff), ("yellow", 0xffd60a), ("orange", 0xff9f0a), ("purple", 0xbf5af2), ("pink", 0xff375f), ("gray", 0x8e8e93), ("grey", 0x8e8e93), ("white", 0xffffff), ("black", 0)];
        if let Some(n) = named.iter().find(|n| n.0 == c) {
            return Some(Col::hex(n.1));
        }
        let h = c.strip_prefix('#')?;
        let h: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.into() };
        u32::from_str_radix(h.get(..6)?, 16).ok().map(Col::hex)
    }
    fn size(&self) -> f32 {
        self.with.get("size").and_then(|s| s.parse().ok()).unwrap_or(0f32).clamp(0., 20.)
    }
    fn yes(&self, k: &str) -> bool {
        self.with.get(k).is_some_and(|v| v == "true")
    }
    fn acts(&self) -> bool {
        ["href", "shell", "bash"].iter().any(|k| self.with.contains_key(*k)) || self.yes("refresh")
    }
    fn act(&self, a: &mut App, name: &str) {
        let refresh = self.yes("refresh");
        if let Some(u) = self.with.get("href") {
            a.niri_spawn(&["xdg-open", u]);
        }
        let Some(sh) = self.with.get("shell").or(self.with.get("bash")) else {
            return if refresh { run(a, name) };
        };
        let mut cmd = vec![sh.replacen("~/", &format!("{}/", crate::sys::home()), 1)];
        cmd.extend((0..30).filter_map(|i| self.with.get(&format!("param{i}")).cloned()));
        if self.with.get("terminal").is_none_or(|t| t == "true") {
            cmd.splice(0..0, ["alacritty".to_string(), "-e".into()]);
            a.niri_spawn(&cmd);
            return if refresh { run(a, name) };
        }
        let n = name.to_string();
        a.bg(move || execute(Command::new(&cmd[0]).args(&cmd[1..])), move |a, r| {
            if let (Err(e), Some(p)) = (r, get(a, &n)) {
                p.error = e;
            }
            if refresh {
                run(a, &n);
            }
        });
    }
}
/// The lines right below `at`, as a menu; deeper ones open in its place
fn items(name: &str, l: &[Line], depth: usize, light: bool, up: Option<Vec<Item>>) -> Vec<Item> {
    let mut v = vec![];
    if let Some(u) = up {
        v.extend([Item { stay: true, ..item("‹ Back", move |a| menu::replace(a, u.clone())) }, line()]);
    }
    let mut i = 0;
    while i < l.len() {
        let x = l[i].clone();
        let end = (i + 1..l.len()).find(|n| l[*n].depth <= depth).unwrap_or(l.len());
        let kids: Vec<Line> = l[i + 1..end].to_vec();
        i = end;
        if x.rule {
            v.push(line());
            continue;
        }
        let (n, acts) = (name.to_string(), x.acts());
        let mut it = if kids.is_empty() {
            let y = x.clone();
            item(&x.text, move |a| y.act(a, &n))
        } else {
            Item { stay: true, ..item(&x.text, move |a| {
                let back = a.s.menu.items.clone();
                menu::replace(a, items(&n, &kids, depth + 1, light, Some(back)));
            }).hint("›") }
        };
        if !acts && it.hint.is_empty() {
            it.run = None;
        }
        v.push(Item { color: x.color(light), size: x.size(), disabled: x.yes("disabled"), ..it });
    }
    v
}

/// One plugin in the bar, ending at `right`; returns where it starts.
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32, name: &str) -> f32 {
    let turn = a.s.plugins.turn;
    let Some(p) = a.s.plugins.list.iter().find(|p| p.name == name) else { return right };
    let l = match p.titles.len() {
        0 if p.error.is_empty() => return right,
        0 => Line { text: "⚠".into(), ..Line::default() },
        n => p.titles[turn % n].clone(),
    };
    let size = if l.size() > 0. { l.size() } else { 13. };
    let f = font(size).medium().color(l.color(ui.th.light).unwrap_or(ui.th.ink));
    let tw = ui.width(&l.text, f).min(260.);
    let (w, owner, out) = (tw + 14., format!("plugin:{name}"), ui.out.clone());
    let x = right - w;
    let on = menu::is_open(a, &owner);
    let (n, text) = (name.to_string(), l.text.clone());
    bar::button(ui, x, w, on, move |a, _| {
        if menu::is_open(a, &owner) {
            return a.close_popup();
        }
        let Some(p) = a.s.plugins.list.iter().find(|p| p.name == n).cloned() else { return };
        if p.menu.is_empty() && l.acts() {
            return l.act(a, &n);
        }
        let mut v = items(&n, &p.menu, 0, a.theme.light, None);
        if !v.is_empty() {
            v.push(line());
        }
        if !p.error.is_empty() {
            v.push(menu::info(p.error.lines().last().unwrap_or("")).off(true));
        }
        let m = n.clone();
        v.push(item("Refresh", move |a| run(a, &m)));
        v.push(item("Plugin Settings…", |a| crate::ipc::shell(a, &["settings", "open", "plugins"])));
        menu::open(a, &owner, &out, At::Below(x), v);
    });
    ui.text(r(x + 7., 0., tw + 2., bar::height()), &text, f, Al::Left);
    x
}

/// Puts the examples in the folder, switched off
pub fn add_examples(a: &mut App) {
    let d = folder();
    let _ = std::fs::create_dir_all(&d);
    for (name, text) in EXAMPLES {
        let p = d.join(name);
        if !p.exists() && std::fs::write(&p, text).is_ok() {
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
        }
    }
    scan(a);
    a.redraw("settings");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output() {
        let (t, m) = parse("CPU 5% | color=#f80 size=11\nsecond\n---\nOpen | href=https://a.b/?q=1\n--Sub | shell=\"/bin/echo\" param1='a b' terminal=false\n-----\n---\nend");
        assert_eq!((t.len(), t[0].text.as_str(), t[0].size()), (2, "CPU 5%", 11.));
        assert_eq!(t[0].color(false), Some(Col::hex(0xff8800)));
        assert_eq!(m[0].with["href"], "https://a.b/?q=1");
        assert_eq!((m[1].depth, m[1].with["param1"].as_str()), (1, "a b"));
        assert_eq!((m[2].depth, m[2].rule, m[3].depth, m[3].rule), (1, true, 0, true));
        assert_eq!(items("x", &m, 0, false, None).len(), 3);
        assert_eq!((interval("10s"), interval("5m"), interval("sh")), (Some(10), Some(300), None));
    }
}
