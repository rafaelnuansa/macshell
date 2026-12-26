//! System monitor: processor, memory and more in the bar, and a menu with details.
//! Reads the kernel's files, and only while the bar, the menu or the settings page shows them.
use crate::{app::App, bar, battery::arc, gfx::*, menu::{self, At, Item, info, item, line}, ui::*};
use smithay_client_toolkit::reexports::calloop::RegistrationToken;
use std::{collections::{HashMap, VecDeque}, fs, time::Instant};

/// Id, name, glyph, short label
pub const METRICS: [(&str, &str, &str, &str); 7] = [
    ("cpu", "Processor", "memory", "CPU"), ("ram", "Memory", "memory_alt", "RAM"), ("temp", "Temperature", "thermostat", "TEMP"), ("fan", "Fan", "mode_fan", "FAN"),
    ("disk", "Disk", "hard_drive", "DISK"), ("swap", "Swap", "swap_horiz", "SWAP"), ("net", "Network", "swap_vert", "NET"),
];
pub const STYLES: [(&str, &str); 5] = [("icon", "Icon"), ("ring", "Ring"), ("graph", "Graph"), ("text", "Label"), ("stack", "Stacked")];
const POINTS: usize = 60;

#[derive(Default, Clone)]
pub struct Raw {
    pub at: Option<Instant>,
    /// Ticks: busy, all
    pub cpu: (u64, u64),
    /// The same for each core
    pub cores: Vec<(u64, u64)>,
    /// Bytes: in, out
    pub net: (u64, u64),
    /// Bytes: used, total
    pub mem: (u64, u64),
    swap: (u64, u64),
    pub disk: (u64, u64),
    pub temp: Option<f32>,
    fan: Option<u32>,
    load: String,
    /// Name -> all its processes; only read for the menu and the monitor
    pub procs: HashMap<String, Procs>,
}
#[derive(Default, Clone)]
pub struct Procs {
    pub ticks: u64,
    pub bytes: u64,
    pub pids: Vec<i32>,
}
#[derive(Default)]
pub struct State {
    raw: Raw,
    cpu: f32, // 0..1
    down: f64,
    up: f64,
    /// Name, share of the processor, bytes
    top: Vec<(String, f32, u64)>,
    past: HashMap<&'static str, VecDeque<f32>>,
    timer: Option<RegistrationToken>,
    busy: bool,
}

// ---- reading
/// The first line of /proc/stat: ticks busy, and all
fn ticks(t: &str) -> (u64, u64) {
    // user nice system idle iowait irq softirq steal; guests are in user already
    let n: Vec<u64> = t.lines().next().unwrap_or("").split_whitespace().skip(1).take(8).filter_map(|n| n.parse().ok()).collect();
    let all: u64 = n.iter().sum();
    (all - n.iter().skip(3).take(2).sum::<u64>(), all)
}
/// Name, ticks and pages of a /proc/PID/stat; the name may hold spaces and brackets
fn process(t: &str) -> Option<(&str, u64, u64)> {
    let (from, to) = (t.find('(')?, t.rfind(')')?);
    let f: Vec<&str> = t[to + 1..].split_whitespace().collect();
    let n = |i: usize| f.get(i)?.parse::<u64>().ok();
    Some((t.get(from + 1..to)?, n(11)? + n(12)?, n(21)?))
}
/// The process that started this one
pub fn parent(pid: i32) -> Option<i32> {
    let t = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    t[t.rfind(')')? + 1..].split_whitespace().nth(1)?.parse().ok().filter(|p| *p > 1)
}
pub fn read(procs: bool) -> Raw {
    let text = |p: &str| fs::read_to_string(p).unwrap_or_default();
    let list = |d: &str| fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path());
    let mut r = Raw { at: Some(Instant::now()), cpu: ticks(&text("/proc/stat")), load: text("/proc/loadavg").split(' ').take(3).collect::<Vec<_>>().join("  "), ..Raw::default() };
    r.cores = text("/proc/stat").lines().skip(1).take_while(|l| l.starts_with("cpu")).map(ticks).collect();
    let mem = text("/proc/meminfo");
    let kb = |k: &str| mem.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix(':')?.split_whitespace().next()?.parse::<u64>().ok()).unwrap_or(0) * 1024;
    r.mem = (kb("MemTotal").saturating_sub(kb("MemAvailable")), kb("MemTotal"));
    r.swap = (kb("SwapTotal").saturating_sub(kb("SwapFree")), kb("SwapTotal"));
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c"/".as_ptr(), &mut s) == 0 {
            let used = (s.f_blocks - s.f_bfree) * s.f_frsize;
            // As df does: what only root may fill is no room.
            r.disk = (used, used + s.f_bavail * s.f_frsize);
        }
    }
    let num = |p: std::path::PathBuf| fs::read_to_string(p).ok()?.trim().parse::<u64>().ok();
    for d in list("/sys/class/net").filter(|d| d.join("device").exists()) {
        r.net.0 += num(d.join("statistics/rx_bytes")).unwrap_or(0);
        r.net.1 += num(d.join("statistics/tx_bytes")).unwrap_or(0);
    }
    for d in list("/sys/class/hwmon") {
        if matches!(fs::read_to_string(d.join("name")).unwrap_or_default().trim(), "coretemp" | "k10temp" | "zenpower" | "cpu_thermal") {
            r.temp = r.temp.or(num(d.join("temp1_input")).map(|t| t as f32 / 1000.));
        }
        r.fan = r.fan.or(num(d.join("fan1_input")).map(|n| n as u32));
    }
    if procs {
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
        for d in list("/proc").filter(|d| d.file_name().is_some_and(|n| n.as_encoded_bytes()[0].is_ascii_digit())) {
            if let Some((name, t, m)) = fs::read_to_string(d.join("stat")).ok().as_deref().and_then(process) {
                let e = r.procs.entry(name.into()).or_default();
                e.ticks += t;
                e.bytes += m * page;
                e.pids.extend(d.file_name().and_then(|n| n.to_str()?.parse::<i32>().ok()));
            }
        }
    }
    r
}

// ---- when
pub fn start(a: &mut App) {
    // The plugin this replaces
    let mut l = bar::zone(a, "items");
    if let Some(i) = l.iter().position(|i| i == "plugin:cpu.5s.sh") {
        l.retain(|i| i != "stats");
        l.insert(i.min(l.len()), "stats".into());
        l.retain(|i| i != "plugin:cpu.5s.sh");
        a.set("bar", "items", l.into());
    }
    update(a);
}
fn wanted(a: &App) -> bool {
    bar::items(a).iter().any(|i| i == "stats") || menu::is_open(a, "stats") || crate::settings::shows(a, "stats") || crate::desktop::seen(a, "monitor")
}
/// Reads now if someone looks, and again and again until nobody does
pub fn update(a: &mut App) {
    let mut t = a.s.stats.timer.take();
    a.cancel(&mut t);
    if a.s.stats.busy || !wanted(a) {
        return;
    }
    a.s.stats.busy = true;
    let procs = menu::is_open(a, "stats");
    a.bg(move || read(procs), |a, new| {
        let s = &mut a.s.stats;
        s.busy = false;
        let old = std::mem::replace(&mut s.raw, new);
        let (new, all) = (&s.raw, s.raw.cpu.1.saturating_sub(old.cpu.1));
        if let (Some(from), true) = (old.at, all > 0) {
            s.cpu = new.cpu.0.saturating_sub(old.cpu.0) as f32 / all as f32;
            let dt = from.elapsed().as_secs_f64();
            (s.down, s.up) = (new.net.0.saturating_sub(old.net.0) as f64 / dt, new.net.1.saturating_sub(old.net.1) as f64 / dt);
            s.top = if old.procs.is_empty() { vec![] } else {
                new.procs.iter().map(|(n, p)| (n.clone(), old.procs.get(n).map_or(0., |o| p.ticks.saturating_sub(o.ticks) as f32 / all as f32), p.bytes)).collect()
            };
            for (id, ..) in METRICS {
                let v = if id == "net" { Some((s.down + s.up) as f32) } else { share(s, id) };
                let l = s.past.entry(id).or_default();
                l.push_back(v.unwrap_or(0.));
                if l.len() > POINTS {
                    l.pop_front();
                }
            }
        }
        if menu::is_open(a, "stats") {
            a.s.menu.items = items(a);
            a.redraw("GlobalMenu");
        }
        a.redraw("bar");
        crate::desktop::redraw(a, &["monitor"]);
        if crate::settings::shows(a, "stats") {
            a.redraw("settings");
        }
        let every = a.store.num("stats", "every", 3.).max(1.) as u64;
        a.s.stats.timer = Some(a.after(every * 1000, |a| {
            a.s.stats.timer = None;
            update(a);
        }));
    });
}

// ---- values
/// Its last values, oldest first
pub fn past<'a>(s: &'a State, id: &str) -> &'a VecDeque<f32> {
    static NONE: VecDeque<f32> = VecDeque::new();
    s.past.get(id).unwrap_or(&NONE)
}
pub fn share(s: &State, id: &str) -> Option<f32> {
    let of = |x: (u64, u64)| (x.1 > 0).then(|| x.0 as f32 / x.1 as f32);
    match id {
        "cpu" => Some(s.cpu),
        "ram" => of(s.raw.mem),
        "swap" => of(s.raw.swap),
        "disk" => of(s.raw.disk),
        "temp" => s.raw.temp.map(|t| t / 100.),
        _ => None,
    }
}
/// Whether this computer has it
pub fn there(a: &App, id: &str) -> bool {
    let r = &a.s.stats.raw;
    match id { "temp" => r.temp.is_some(), "fan" => r.fan.is_some(), "swap" => r.swap.1 > 0, _ => true }
}
pub fn gb(n: u64) -> String {
    format!("{:.1} GB", n as f64 / 1073741824.)
}
pub fn speed(n: f64) -> String {
    if n >= 999_500. { format!("{:.1} MB/s", n / 1e6) } else { format!("{:.0} KB/s", n / 1e3) }
}
fn degrees(a: &App, t: f32) -> String {
    if a.store.bool("weather", "fahrenheit", false) { format!("{:.0}°F", t * 1.8 + 32.) } else { format!("{t:.0}°C") }
}
/// Ids to show, in order: `stats.show`
pub fn shown(a: &App) -> Vec<String> {
    match a.store.get("stats", "show").as_array() {
        Some(l) => l.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        None => vec!["cpu".into(), "ram".into()],
    }
}
struct Shown {
    icon: &'static str,
    label: &'static str,
    text: String,
    share: Option<f32>,
    past: Vec<f32>, // 0..1
}
fn values(a: &App) -> Vec<Shown> {
    let s = &a.s.stats;
    shown(a).iter().filter(|id| there(a, id)).filter_map(|id| METRICS.iter().find(|m| m.0 == id)).map(|&(id, _, icon, label)| {
        let share = share(s, id);
        let text = match id {
            "ram" if a.store.str("stats", "memory", "percent") == "used" => gb(s.raw.mem.0),
            "temp" => degrees(a, s.raw.temp.unwrap_or(0.)).trim_end_matches(['C', 'F']).into(),
            "fan" => s.raw.fan.unwrap_or(0).to_string(),
            "net" => format!("↓{} ↑{}", speed(s.down), speed(s.up)),
            _ => format!("{:.0}%", share.unwrap_or(0.) * 100.),
        };
        let mut past: Vec<f32> = s.past.get(id).into_iter().flatten().copied().collect();
        if id == "net" {
            let most = past.iter().fold(100_000f32, |m, v| m.max(*v));
            past.iter_mut().for_each(|v| *v /= most);
        }
        Shown { icon, label, text, share, past }
    }).collect()
}

// ---- drawing
/// Whether names stand beside the values; the two styles made of text have them by themselves
pub fn labels(a: &App, style: &str) -> bool {
    a.store.bool("stats", "labels", matches!(style, "text" | "stack"))
}
/// Draws the values with their left edge at `x` around the line `cy`; without `paint` only measures. Returns the width.
pub fn draw(a: &App, ui: &mut Ui, style: &str, x: f32, cy: f32, paint: bool) -> f32 {
    let th = ui.th;
    let warn = a.store.num("stats", "warn", 85.) as f32 / 100.;
    let color = a.store.str("stats", "color", "theme");
    let named = labels(a, style);
    // Something must be left to see
    let number = a.store.bool("stats", "values", true) || (matches!(style, "text" | "stack") && !named);
    let small = a.store.bool("stats", "compact", false);
    let (gap, near, icon, size) = if small { (6., 2., 13., 11.) } else { (10., 4., 16., 13.) };
    let points = if small { POINTS / 2 } else { POINTS };
    let mut at = x;
    // A bar at the side has room for one.
    let room = if bar::side().is_some() { 1 } else { METRICS.len() };
    for mut v in values(a).into_iter().take(room) {
        if at > x {
            at += gap;
        }
        if !a.store.bool("stats", "sign", true) && v.text.ends_with('%') {
            v.text.pop();
        }
        let hot = v.share.is_some_and(|s| s >= warn);
        let tint = match color {
            _ if hot => th.red,
            "accent" => th.primary,
            "level" => if v.share.is_some_and(|s| s >= warn * 0.7) { th.yellow } else { th.green },
            _ => th.ink,
        };
        let ink = if hot { th.red } else { th.ink };
        // Room for two digits at least, so the bar does not move with each change
        let f = font(if style == "stack" { 11. } else { size }).medium().color(ink);
        let wide: String = v.text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
        let tw = ui.width(&wide, f).max(if v.share.is_some() { ui.width("00", f) } else { 0. });
        if style == "stack" {
            let l = font(8.).bold().color(tint.a(0.65));
            let w = (if named { ui.width(v.label, l) } else { 0. }).max(if number { tw } else { 0. });
            // Each alone stands in the middle.
            if paint && named {
                ui.text(r(at, if number { cy - 12. } else { cy - 5. }, w + 2., 10.), v.label, l, Al::Left);
            }
            if paint && number {
                ui.text(r(at, if named { cy - 3. } else { cy - 7.5 }, w + 2., 15.), &v.text, f, Al::Left);
            }
            at += w;
            continue;
        }
        match style {
            "text" => {}
            "ring" if v.share.is_some() => {
                if paint {
                    let t = v.share.unwrap().clamp(0.02, 1.);
                    if let Some(p) = arc(at + 10., cy, 9., 1.) { ui.c.stroke(&p, 2., tint.a(0.25)) }
                    if let Some(p) = arc(at + 10., cy, 9., t) { ui.c.stroke(&p, 2., tint) }
                    ui.glyph(r(at, cy - 10., 20., 20.), v.icon, 11., tint);
                }
                at += 20.;
            }
            _ => {
                if paint {
                    ui.glyph(r(at, cy - 8., icon, 16.), v.icon, icon, tint);
                }
                at += icon;
                if style == "graph" {
                    at += near;
                    if paint {
                        ui.c.rect(r(at - 1., cy - 8., points as f32 * 3. + 1., 16.), 3., th.ink.a(0.1));
                        let skip = v.past.len().saturating_sub(points);
                        let from = points - (v.past.len() - skip);
                        for (i, p) in v.past.iter().skip(skip).enumerate() {
                            let h = (p.clamp(0., 1.) * 14.).max(1.);
                            ui.c.rect(r(at + (from + i) as f32 * 3., cy + 7. - h, 2., h), 0.5, tint);
                        }
                    }
                    at += points as f32 * 3.;
                }
            }
        }
        if named {
            let l = font(size - 2.).semi().color(tint.a(0.65));
            let w = ui.width(v.label, l);
            at += if style == "text" { 0. } else { near };
            if paint {
                ui.text(r(at, cy - 10., w + 2., 20.), v.label, l, Al::Left);
            }
            at += w;
        }
        if number {
            at += if style == "text" && !named { 0. } else { near };
            if paint {
                ui.text(r(at, cy - 10., tw + 2., 20.), &v.text, f, Al::Left);
            }
            at += tw;
        }
    }
    at - x
}
/// Draws itself in the bar, ending at `right`; returns where it starts.
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let style = a.store.str("stats", "style", "icon").to_string();
    let w = draw(a, ui, &style, 0., 0., false);
    if a.s.stats.raw.at.is_none() || w == 0. {
        return right;
    }
    let (x, out) = (right - w - 14., ui.out.clone());
    bar::button(ui, x, w + 14., menu::is_open(a, "stats"), move |a, _| {
        if menu::is_open(a, "stats") {
            return a.close_popup();
        }
        let v = items(a);
        menu::open(a, "stats", &out, At::Below(x), v);
        // What a program uses is the difference between two looks.
        a.s.stats.top.clear();
        update(a);
        a.after(600, update);
    });
    draw(a, ui, &style, x + 7., bar::height() / 2., true);
    x
}

// ---- menu
fn items(a: &App) -> Vec<Item> {
    let (s, r) = (&a.s.stats, &a.s.stats.raw);
    let icon = |id: &str| METRICS.iter().find(|m| m.0 == id).map_or("", |m| m.2);
    let mut v = vec![info("Processor").icon(icon("cpu")).hint(format!("{:.0}%", s.cpu * 100.)), info("Load").icon("speed").hint(&r.load)];
    if let Some(t) = r.temp {
        v.push(info("Temperature").icon(icon("temp")).hint(degrees(a, t)));
    }
    if let Some(n) = r.fan {
        v.push(info("Fan").icon(icon("fan")).hint(format!("{n} rpm")));
    }
    let of = |x: (u64, u64)| format!("{} of {}", gb(x.0), gb(x.1));
    v.push(line());
    v.push(info("Memory").icon(icon("ram")).hint(of(r.mem)));
    if r.swap.1 > 0 {
        v.push(info("Swap").icon(icon("swap")).hint(of(r.swap)));
    }
    v.push(info("Disk").icon(icon("disk")).hint(format!("{} free", gb(r.disk.1 - r.disk.0))));
    v.push(info("Network").icon(icon("net")).hint(format!("↓ {}   ↑ {}", speed(s.down), speed(s.up))));
    let memory = a.store.str("stats", "top", "cpu") == "ram";
    v.extend([line(), info("Most Active").off(true)]);
    let mut top: Vec<_> = s.top.iter().collect();
    top.sort_by(|a, b| if memory { b.2.cmp(&a.2) } else { b.1.total_cmp(&a.1) });
    // Always as many lines, or the menu would jump
    for i in 0..5 {
        v.push(match top.get(i) {
            Some(p) => info(&p.0).hint(if memory { gb(p.2) } else { format!("{:.1}%", p.1 * 100.) }),
            None => info("…"),
        });
    }
    for (id, name) in [("cpu", "Sort by Processor"), ("ram", "Sort by Memory")] {
        v.push(Item { stay: true, ..item(name, move |a| {
            a.set("stats", "top", id.into());
            a.s.menu.items = items(a);
            a.redraw("GlobalMenu");
        }).check(memory == (id == "ram")) });
    }
    v.extend([line(), item("Activity Monitor", |a| crate::sys::ipc(a, &["apps", "monitor"]).map_or((), drop)), item("System Monitor Settings…", |a| crate::ipc::shell(a, &["settings", "open", "stats"]))]);
    v
}

#[cfg(test)]
mod tests {
    #[test]
    fn kernel_files() {
        assert_eq!(super::ticks("cpu  10 1 5 80 4 0 0 0 9 0\ncpu0 1"), (16, 100));
        let t = "42 (a b) c) S 1 42 42 0 -1 4194304 1 0 0 0 7 3 0 0 20 0 1 0 5 1000 25 18446744073709551615";
        assert_eq!(super::process(t), Some(("a b) c", 10, 25)));
    }
}
