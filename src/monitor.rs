//! System Monitor: a window with graphs and the programs. Reads only while it is open.
use crate::{app::{App, Spec}, gfx::*, stats::{self, Raw, gb, speed}, ui::*};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym};
use std::collections::{HashMap, VecDeque};

const POINTS: usize = 60;
const ROW: f32 = 30.;

/// One program: all processes of one name
#[derive(Clone)]
struct Program {
    name: String,
    cpu: f32, // 0..1 of all cores
    mem: u64,
    pids: Vec<i32>,
}
#[derive(Default)]
pub struct State {
    win: Option<u32>,
    raw: Raw,
    cores: Vec<f32>,
    /// Processor, memory, bytes per second in and out
    past: [VecDeque<f32>; 4],
    list: Vec<Program>,
    /// By name; kept, as finding one takes a few reads
    icons: HashMap<String, String>,
    by_memory: bool,
    scroll: f32,
    /// The program whose end button was clicked once
    ask: Option<String>,
    timer: Option<RegistrationToken>,
    busy: bool,
}

pub fn open(a: &mut App) {
    if a.s.monitor.win.is_some() {
        if let Some(w) = a.s.niri.windows.iter().find(|w| w.app_id == "macshell" && w.title == "System Monitor").map(|w| w.id) {
            a.focus_window(w);
        }
        return;
    }
    let win = a.open(Spec { key: Some(key), ..Spec::window("monitor", "System Monitor", (760, 560), (560, 420), view) });
    a.s.monitor = State { win: Some(win), busy: a.s.monitor.busy, ..State::default() };
    update(a);
    // Shares of the processor need a second look.
    a.after(500, update);
}
pub fn closing(a: &mut App) {
    let mut t = a.s.monitor.timer.take();
    a.cancel(&mut t);
    a.s.monitor.win = None;
}
fn key(a: &mut App, win: u32, k: &Key) {
    if k.sym == Keysym::Escape || (k.ctrl && k.sym == Keysym::w) {
        closing(a);
        a.close(win);
    }
}
fn update(a: &mut App) {
    let mut t = a.s.monitor.timer.take();
    a.cancel(&mut t);
    if a.s.monitor.win.is_none() || a.s.monitor.busy {
        return;
    }
    a.s.monitor.busy = true;
    a.bg(|| stats::read(true), |a, new| {
        let m = &mut a.s.monitor;
        m.busy = false;
        let old = std::mem::replace(&mut m.raw, new);
        let (new, all) = (&m.raw, m.raw.cpu.1.saturating_sub(old.cpu.1));
        if let (Some(from), true) = (old.at, all > 0) {
            let part = |n: (u64, u64), o: (u64, u64)| n.0.saturating_sub(o.0) as f32 / n.1.saturating_sub(o.1).max(1) as f32;
            m.cores = new.cores.iter().zip(&old.cores).map(|(n, o)| part(*n, *o)).collect();
            let dt = from.elapsed().as_secs_f32();
            let values = [part(new.cpu, old.cpu), new.mem.0 as f32 / new.mem.1.max(1) as f32, new.net.0.saturating_sub(old.net.0) as f32 / dt, new.net.1.saturating_sub(old.net.1) as f32 / dt];
            for (l, v) in m.past.iter_mut().zip(values) {
                l.push_back(v);
                if l.len() > POINTS {
                    l.pop_front();
                }
            }
            let before: &HashMap<_, _> = &old.procs;
            m.list = new.procs.iter().map(|(n, p)| Program { name: n.clone(), cpu: before.get(n).map_or(0., |o| p.ticks.saturating_sub(o.ticks) as f32 / all as f32), mem: p.bytes, pids: p.pids.clone() }).collect();
            sort(m);
            find_icons(a);
        }
        a.redraw("monitor");
        if a.s.monitor.win.is_some() {
            let every = a.store.num("stats", "monitorEvery", 2.).max(1.) as u64;
            a.s.monitor.timer = Some(a.after(every * 1000, |a| {
                a.s.monitor.timer = None;
                update(a);
            }));
        }
    });
}
/// The icon of a program: that of its app, or else of the window it was started from
fn find_icons(a: &mut App) {
    let new: Vec<Program> = a.s.monitor.list.iter().filter(|p| !a.s.monitor.icons.contains_key(&p.name)).cloned().collect();
    for p in new {
        let mut pid = p.pids.first().copied().unwrap_or(0);
        let own = if p.name == "macshell" { Some(a.s.apps.icon("macshell")) } else { None };
        let own = own.or(a.s.apps.lookup(&p.name).map(|e| e.icon.clone()).filter(|i| !i.is_empty()));
        let icon = own.or_else(|| {
            for _ in 0..6 {
                if let Some(id) = a.s.niri.windows.iter().find(|w| w.pid == pid as i64).map(|w| w.app_id.clone()) {
                    return Some(a.s.apps.icon(&id));
                }
                pid = stats::parent(pid)?;
            }
            None
        });
        a.s.monitor.icons.insert(p.name, icon.unwrap_or_default());
    }
}
fn sort(m: &mut State) {
    let by_memory = m.by_memory;
    m.list.sort_by(|a, b| if by_memory { b.mem.cmp(&a.mem) } else { b.cpu.total_cmp(&a.cpu).then(b.mem.cmp(&a.mem)) });
}
/// The first click asks, the second one ends all processes of that name.
fn end(a: &mut App, name: &str) {
    if a.s.monitor.ask.as_deref() != Some(name) {
        a.s.monitor.ask = Some(name.into());
        return a.redraw("monitor");
    }
    a.s.monitor.ask = None;
    let Some(p) = a.s.monitor.list.iter().find(|p| p.name == name) else { return };
    // `kill` with 0 or less would reach whole groups.
    let failed = p.pids.iter().filter(|p| **p > 1).filter(|p| unsafe { libc::kill(**p, libc::SIGTERM) } != 0).count();
    if failed > 0 {
        crate::osd::toast(a, "Could not end it", "It belongs to the system or another user", true);
    }
    a.after(400, update);
}

pub fn graph(ui: &mut Ui, b: R, past: &VecDeque<f32>, most: f32, c: Col) {
    let step = b.w / POINTS as f32;
    let from = POINTS - past.len();
    for (i, v) in past.iter().enumerate() {
        let h = ((v / most).clamp(0., 1.) * b.h).max(1.);
        ui.c.rect(r(b.x + (from + i) as f32 * step, b.bottom() - h, (step - 1.).max(1.), h), 0., c);
    }
}
fn card(ui: &mut Ui, b: R) {
    let th = ui.th;
    let radius = if th.kit == Kit::Omarchy { 0. } else { 12. };
    ui.c.rect(b, radius, th.card);
    ui.c.border(b, radius, 1., th.ink.a(0.1));
}
fn view(a: &mut App, ui: &mut Ui) {
    let th = ui.th;
    let win = ui.win;
    ui.c.rect(ui.all(), 0., th.base);
    ui.press(r(0., 0., ui.w, 48.), move |a, n| if n == 1 { a.drag_window(win) });
    let mut x = 20.;
    if th.left {
        ui.window_buttons("monitor");
        x = 88.;
    } else {
        let k = r(ui.w - 44., 10., 30., 30.);
        if ui.window_button(k, "monitor", 0) {
            ui.c.rect(k, 6., th.red.a(0.25));
        }
        ui.glyph(k, "close", 18., th.ink);
    }
    ui.text(r(x, 0., 260., 48.), "System Monitor", font(16.).bold(), Al::Left);

    let m = &a.s.monitor;
    let now = |i: usize| m.past[i].back().copied().unwrap_or(0.);
    let w = (ui.w - 32. - 10.) / 2.;
    let most_net = m.past[2].iter().chain(&m.past[3]).fold(100_000f32, |m, v| m.max(*v));
    let heat = m.raw.temp.map_or(String::new(), |t| format!(", {t:.0}°C"));
    let disk = m.raw.disk;
    let cards = [
        ("Processor", format!("{:.0}%{heat}", now(0) * 100.)),
        ("Memory", format!("{} of {}", gb(m.raw.mem.0), gb(m.raw.mem.1))),
        ("Network", format!("↓ {}   ↑ {}", speed(now(2) as f64), speed(now(3) as f64))),
        ("Disk", format!("{} free of {}", gb(disk.1 - disk.0), gb(disk.1))),
    ];
    for (i, (title, value)) in cards.into_iter().enumerate() {
        let b = r(16. + (i % 2) as f32 * (w + 10.), 50. + (i / 2) as f32 * 96., w, 86.);
        card(ui, b);
        ui.text(r(b.x + 12., b.y + 8., 90., 18.), title, font(12.).bold(), Al::Left);
        ui.text(r(b.x + 100., b.y + 8., b.w - 112., 18.), &value, font(12.).color(th.dim()), Al::Right);
        let g = r(b.x + 12., b.y + 32., b.w - 24., 44.);
        match i {
            0 => graph(ui, g, &m.past[0], 1., th.primary),
            1 => graph(ui, g, &m.past[1], 1., th.green),
            2 => {
                graph(ui, g, &m.past[2], most_net, th.primary.a(0.8));
                graph(ui, g, &m.past[3], most_net, th.yellow.a(0.6));
            }
            _ => {
                let t = disk.0 as f32 / disk.1.max(1) as f32;
                ui.c.rect(r(g.x, g.cy() - 5., g.w, 10.), 5., th.ink.a(0.15));
                ui.c.rect(r(g.x, g.cy() - 5., g.w * t, 10.), 5., if t > 0.9 { th.red } else { th.primary });
            }
        }
    }
    // A bar for each core
    let mut y = 242.;
    if !m.cores.is_empty() {
        let step = (ui.w - 32.) / m.cores.len() as f32;
        for (i, v) in m.cores.iter().enumerate() {
            let k = r(16. + i as f32 * step, y, (step - 3.).max(2.), 28.);
            ui.c.rect(k, 2., th.ink.a(0.1));
            let h = 28. * v.clamp(0., 1.);
            ui.c.rect(r(k.x, k.bottom() - h, k.w, h), 2., if *v > 0.85 { th.red } else { th.primary });
        }
    }
    y += 40.;

    // Programs
    let (cpu_x, mem_x, end_x) = (ui.w - 270., ui.w - 180., ui.w - 80.);
    ui.text(r(28., y, 200., 22.), "Program", font(11.).bold().color(th.dim()), Al::Left);
    for (by_memory, label, x) in [(false, "CPU", cpu_x), (true, "Memory", mem_x)] {
        let k = r(x, y, 74., 22.);
        ui.click(k, move |a| {
            a.s.monitor.by_memory = by_memory;
            sort(&mut a.s.monitor);
            a.redraw("monitor");
        });
        let on = m.by_memory == by_memory;
        ui.text(k, &format!("{label}{}", if on { " ▾" } else { "" }), font(11.).bold().color(if on { th.primary } else { th.dim() }), Al::Right);
    }
    y += 26.;
    let area = r(16., y, ui.w - 32., (ui.h - y - 12.).max(0.));
    card(ui, area);
    let most = (m.list.len() as f32 * ROW - area.h).max(0.);
    let scroll = m.scroll.clamp(0., most);
    let (list, ask, icons) = (m.list.clone(), m.ask.clone(), m.icons.clone());
    a.s.monitor.scroll = scroll;
    ui.list(area, move |a, dy| {
        a.s.monitor.scroll += dy;
        a.redraw("monitor");
    });
    ui.set_clip(Some((area, 0.)));
    let first = (scroll / ROW) as usize;
    for (i, p) in list.iter().enumerate().skip(first).take((area.h / ROW) as usize + 2) {
        let k = r(area.x, area.y + i as f32 * ROW - scroll, area.w, ROW);
        if ui.hover(k) {
            ui.c.rect(k, 0., th.ink.a(0.06));
        }
        let at = r(k.x + 10., k.y + 5., 20., 20.);
        if !icons.get(&p.name).is_some_and(|i| !i.is_empty() && ui.icon(at, i, 1.)) {
            ui.glyph(at, "terminal", 17., th.dim());
        }
        ui.text(r(k.x + 38., k.y, cpu_x - k.x - 50., ROW), &p.name, font(12.), Al::Left);
        ui.text(r(cpu_x, k.y, 74., ROW), &format!("{:.1}%", p.cpu * 100.), font(12.), Al::Right);
        ui.text(r(mem_x, k.y, 74., ROW), &if p.mem < 1 << 30 { format!("{} MB", p.mem >> 20) } else { gb(p.mem) }, font(12.), Al::Right);
        // Ending these would end the session.
        if matches!(p.name.as_str(), "niri" | "macshell" | "systemd") {
            continue;
        }
        let asked = ask.as_deref() == Some(p.name.as_str());
        let b = r(end_x, k.y + 4., 52., ROW - 8.);
        let name = p.name.clone();
        let over = ui.click(b, move |a| end(a, &name));
        ui.c.rect(b, 6., if asked { th.red } else { th.ink.a(if over { 0.18 } else { 0.08 }) });
        ui.text(b, if asked { "Sure?" } else { "End" }, font(11.).color(if asked { Col::WHITE } else { th.ink }), Al::Center);
    }
    ui.set_clip(None);
}
