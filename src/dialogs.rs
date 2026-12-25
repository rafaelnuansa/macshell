//! About, Force Quit and the "are you sure" questions, one at a time
use crate::{app::{App, Spec, output, run}, gfx::*, ipc::Answer, menu, menus, sys, ui::*};
use serde_json::Value;
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym as K, shell::wlr_layer::Anchor};

#[derive(Default)]
pub struct State {
    kind: &'static str,
    facts: Vec<(&'static str, String)>,
    model: String,
    chosen: String, // app id
    offset: f32,    // of the list
    left: u32,      // seconds
    timer: Option<RegistrationToken>,
}
struct Question {
    kind: &'static str,
    title: &'static str,
    action: &'static str,
    /// What happens by itself when nobody answers
    soon: &'static str,
}
const QUESTIONS: [Question; 4] = [
    Question { kind: "restart", title: "Are you sure you want to restart your computer now?", action: "Restart", soon: "the computer will restart" },
    Question { kind: "shutdown", title: "Are you sure you want to shut down your computer now?", action: "Shut Down", soon: "the computer will shut down" },
    Question { kind: "logout", title: "Are you sure you want to log out now?", action: "Log Out", soon: "you will be logged out" },
    Question { kind: "trash", title: "Are you sure you want to permanently erase the items in the Trash?", action: "Empty Trash", soon: "" },
];
const WAIT: u32 = 60;
const PAD: f32 = 30.;

pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["toggle"] if menu::is_open(a, "logo") => a.close_popup(),
        ["toggle"] => {
            let o = a.focused_output();
            menus::open_logo(a, &o);
        }
        ["ask", what] if QUESTIONS.iter().any(|q| q.kind == *what) => show(a, what),
        [what @ ("about" | "forcequit")] => show(a, what),
        ["close"] => if menu::is_open(a, "logo") || a.popup() == "LogoDialog" { a.close_popup() },
        _ => return None,
    }
    Some(String::new())
}
/// One of "about", "forcequit", "restart", "shutdown", "logout", "trash"
pub fn show(a: &mut App, what: &str) {
    let Some(kind) = ["about", "forcequit"].into_iter().chain(QUESTIONS.iter().map(|q| q.kind)).find(|k| *k == what) else { return };
    a.open_popup(Spec { anchor: Anchor::empty(), fade: 110, ..Spec::layer("LogoDialog", "", view).keys(key) }, 0., Some(|a| {
        let mut t = std::mem::take(&mut a.s.dialogs).timer;
        a.cancel(&mut t);
    }));
    a.s.dialogs = State { kind, left: WAIT, ..State::default() };
    if kind == "about" {
        a.bg(facts, |a, (model, facts)| {
            (a.s.dialogs.model, a.s.dialogs.facts) = (model, facts);
            a.redraw("LogoDialog");
        });
    } else if question(kind).is_some_and(|q| !q.soon.is_empty()) {
        a.s.dialogs.timer = Some(a.after(1000, second));
    }
}
fn question(kind: &str) -> Option<&'static Question> {
    QUESTIONS.iter().find(|q| q.kind == kind)
}
fn second(a: &mut App) {
    a.s.dialogs.timer = None;
    a.s.dialogs.left -= 1;
    if a.s.dialogs.left == 0 {
        return perform(a);
    }
    a.redraw("LogoDialog");
    a.s.dialogs.timer = Some(a.after(1000, second));
}
fn perform(a: &mut App) {
    let kind = a.s.dialogs.kind;
    a.close_popup();
    match kind {
        "trash" => run(&["gio", "trash", "--empty"]),
        _ => sys::power(a, kind),
    }
}

fn facts() -> (String, Vec<(&'static str, String)>) {
    let v: Value = serde_json::from_str(&output(&["fastfetch", "--format", "json", "-s", "host:cpu:gpu:memory:disk:os:kernel"]).0).unwrap_or_default();
    let get = |t: &str| v.as_array().into_iter().flatten().find(|x| x["type"] == t).map_or(&Value::Null, |x| &x["result"]);
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let gib = |v: &Value| v.as_f64().map(|b| format!("{:.0} GB", b / 1073741824.));
    // "VivoBook_ASUSLaptop X421EA_K413EA" is what the maker wrote.
    let host = s(&get("Host")["name"]).replace("_ASUSLaptop", "");
    let model = match host.rsplit_once('_') {
        Some((n, code)) if !code.is_empty() && code.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()) => n.into(),
        _ => host,
    }.replace('_', " ");
    let cards: Vec<String> = get("GPU").as_array().into_iter().flatten().map(|g| format!("{} {}", s(&g["vendor"]), if g["type"] == "Integrated" { "Graphics".into() } else { s(&g["name"]) })).collect();
    let disk = get("Disk").as_array().into_iter().flatten().find(|d| d["mountpoint"] == "/").map_or(&Value::Null, |d| &d["bytes"]);
    let mut out = vec![
        ("Processor", s(&get("CPU")["cpu"]).replace("(R)", "").replace("(TM)", "")),
        ("Graphics", cards.join("\n")),
        ("Memory", gib(&get("Memory")["total"]).unwrap_or_default()),
        ("Storage", gib(&disk["free"]).zip(gib(&disk["total"])).map_or(String::new(), |(f, t)| format!("{f} free of {t}"))),
        ("System", s(&get("OS")["prettyName"])),
        ("Kernel", s(&get("Kernel")["release"])),
    ];
    out.retain(|f| !f.1.is_empty());
    (model, out)
}

/// One row per app, with every process that owns one of its windows
fn apps(a: &mut App) -> Vec<(String, String, Vec<i32>)> {
    let mut v: Vec<(String, String, Vec<i32>)> = vec![];
    for w in a.s.niri.windows.clone() {
        let pid = w.pid as i32;
        if w.app_id.is_empty() || pid <= 1 || pid == std::process::id() as i32 {
            continue;
        }
        match v.iter_mut().find(|x| x.0 == w.app_id) {
            Some(x) => if !x.2.contains(&pid) { x.2.push(pid) },
            None => {
                let name = a.s.apps.lookup(&w.app_id).map_or(w.app_id.clone(), |e| e.name.clone());
                v.push((w.app_id, name, vec![pid]));
            }
        }
    }
    v.sort_by_key(|x| x.1.to_lowercase());
    v
}
fn force_quit(a: &mut App) {
    let id = std::mem::take(&mut a.s.dialogs.chosen);
    for p in apps(a).into_iter().filter(|x| x.0 == id).flat_map(|x| x.2) {
        unsafe { libc::kill(p, libc::SIGKILL) };
    }
    a.redraw("LogoDialog");
}

fn key(a: &mut App, _: u32, k: &Key) {
    if k.sym == K::Escape {
        return a.close_popup();
    }
    // The questions deliberately have no Enter.
    let step = match k.sym {
        _ if a.s.dialogs.kind != "forcequit" => return,
        K::Down => 1,
        K::Up => -1,
        K::Return | K::KP_Enter if !k.repeat => return force_quit(a),
        _ => return,
    };
    let l = apps(a);
    if l.is_empty() {
        return;
    }
    let n = l.len() as i32;
    let at = l.iter().position(|x| x.0 == a.s.dialogs.chosen).map_or(if step > 0 { 0 } else { n - 1 }, |i| (i as i32 + step).rem_euclid(n));
    a.s.dialogs.chosen = l[at as usize].0.clone();
    let y = at as f32 * 34.;
    a.s.dialogs.offset = a.s.dialogs.offset.clamp((y + 34. - LIST).max(0.), y);
}

/// The solid sheet of dialogs
pub fn sheet(ui: &mut Ui, b: R) {
    let light = ui.th.light;
    ui.input_only(vec![b]);
    ui.c.shadow(b, 18., 24., 8., if light { 0.25 } else { 0.45 });
    ui.c.rect(b, 18., Col::hex(if light { 0xf6f6f8 } else { 0x242427 }));
    let e = ui.th.edge;
    ui.c.border(b, 18., 1., e);
}
const LIST: f32 = 200.;
fn view(a: &mut App, ui: &mut Ui) {
    let kind = a.s.dialogs.kind;
    let w = match kind { "about" => 320., "forcequit" => 380., "" => return, _ => 280. };
    let (x, iw) = (PAD + 22., w - 44.);
    // The height comes from the frame before; it is drawn again when it changed.
    sheet(ui, r(PAD, PAD, w, ui.h - 2. * PAD));
    let mut y = PAD + 22.;
    let dim = ui.th.ink.a(0.55);
    if kind != "forcequit" {
        let d = if kind == "about" { 112. } else { 60. };
        ui.icon(r(x + (iw - d) / 2., y, d, d), "/usr/share/icons/cachyos.svg", 1.);
        y += d + 14.;
    }
    match question(kind) {
        Some(q) => y = ask(a, ui, q, x, y, iw),
        None => {
            let c = r(PAD + 14., PAD + 14., 13., 13.);
            ui.c.rect(c, 6.5, Col::hex(0xff5f57));
            if ui.click(c.inset(-5.), |a| a.close_popup()) {
                ui.glyph(c, "close", 10., Col::hex(0x7a0c07));
            }
        }
    }
    if kind == "about" {
        let m = if a.s.dialogs.model.is_empty() { "This PC" } else { &a.s.dialogs.model };
        y += ui.para(x, y, iw, m, font(22.).bold(), 2, Al::Center) + 2.;
        y += ui.para(x, y, iw, "niri + macshell", font(12.).color(dim), 1, Al::Center) + 14.;
        for (n, v) in &a.s.dialogs.facts {
            ui.text(r(x, y, 76., 16.), n, font(12.).medium(), Al::Right);
            y += ui.para(x + 86., y, iw - 86., v, font(12.).color(dim), 0, Al::Left).max(16.) + 6.;
        }
        y += 8.;
        ui.button(r(x + (iw - 120.) / 2., y, 120., 30.), "More Info…", false, true, |a| {
            a.close_popup();
            crate::ipc::shell(a, &["settings", "toggle"]);
        });
        y += 30.;
    }
    if kind == "forcequit" {
        y += 8. + ui.para(x, y + 8., iw, "Force Quit Applications", font(14.).bold(), 1, Al::Center) + 14.;
        y += ui.para(x, y, iw, "If an app isn't responding, select it and click Force Quit. Unsaved work in it will be lost.", font(12.).color(dim), 0, Al::Left) + 14.;
        let c = ui.th.ink.a(0.06);
        ui.c.rect(r(x, y, iw, LIST + 12.), 10., c);
        let list = r(x + 6., y + 6., iw - 12., LIST);
        let l = apps(a);
        let most = (l.len() as f32 * 34. - LIST).max(0.);
        a.s.dialogs.offset = a.s.dialogs.offset.min(most);
        let off = a.s.dialogs.offset;
        ui.scroll(list, move |a, d| {
            a.s.dialogs.offset = (a.s.dialogs.offset + d).clamp(0., most);
            a.redraw("LogoDialog");
        });
        ui.set_clip(Some((list, 7.)));
        for (i, (id, name, _)) in l.iter().enumerate() {
            let b = r(list.x, list.y + i as f32 * 34. - off, list.w, 34.);
            let on = *id == a.s.dialogs.chosen;
            if on {
                let c = ui.th.primary;
                ui.c.rect(b, 7., c);
            }
            let icon = a.s.apps.icon(id);
            let ib = r(b.x + 8., b.y + 6., 22., 22.);
            if !ui.icon(ib, &icon, 1.) {
                ui.icon(ib, "application-x-executable", 1.);
            }
            let ink = if on { Col::WHITE } else { ui.th.ink };
            ui.text(r(b.x + 40., b.y, b.w - 48., b.h), name, font(13.).color(ink), Al::Left);
            let id = id.clone();
            ui.press(b, move |a, _| a.s.dialogs.chosen = id.clone());
        }
        ui.set_clip(None);
        if l.is_empty() {
            ui.text(list, "No apps are open", font(12.).color(dim), Al::Center);
        }
        y += LIST + 26.;
        let some = l.iter().any(|x| x.0 == a.s.dialogs.chosen);
        ui.button(r(x + iw - 110., y, 110., 30.), "Force Quit", some, some, force_quit);
        y += 30.;
    }
    ui.resize(w + 2. * PAD, y + 22. + PAD);
}
fn ask(a: &mut App, ui: &mut Ui, q: &'static Question, x: f32, mut y: f32, w: f32) -> f32 {
    let dim = ui.th.ink.a(0.55);
    y += ui.para(x, y, w, q.title, font(14.).bold(), 0, Al::Center) + 14.;
    let n = a.s.dialogs.left;
    let text = match q.soon {
        "" => "You can't undo this action.".into(),
        s => format!("Save your work first. If you do nothing, {s} in {n} second{}.", if n == 1 { "" } else { "s" }),
    };
    y += ui.para(x, y, w, &text, font(12.).color(dim), 0, Al::Center) + 14.;
    let half = (w - 8.) / 2.;
    ui.button(r(x, y, half, 30.), "Cancel", false, true, |a| a.close_popup());
    ui.button(r(x + half + 8., y, half, 30.), q.action, true, true, perform);
    y + 30.
}
