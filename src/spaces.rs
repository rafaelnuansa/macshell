//! Workspaces in the bar: a dot each, the active one a capsule with its apps, and a card
//! with the window titles while the pointer rests on one.
use crate::{app::{App, Spec}, bar::{height, icon_size}, gfx::*, niri::Workspace, ui::*};
use smithay_client_toolkit::reexports::calloop::RegistrationToken;
use std::collections::HashMap;

#[derive(Default)]
pub struct State {
    /// Animated width per workspace
    widths: HashMap<u64, Tween>,
    wheel: f32,
    card: Option<(u64, f32)>, // workspace, center
    win: u32,
    timer: Option<RegistrationToken>,
}

/// How they look: `spaces.*` in the settings
struct Look {
    shape: String,
    fill: String,
    label: String,
    color: String,
    /// Of the other workspaces, of numbers and names, of those that want attention
    others: String,
    text: String,
    urgent: String,
    rainbow: bool,
    /// Icons on all of them, not only the active one
    all: bool,
    empty: bool,
    gap: f32,
    wide: f32,
    /// Height of the mark, size of the dots
    high: f32,
    dot: f32,
    ease: Ease,
}
impl Look {
    fn of(a: &App) -> Look {
        let s = |k: &str, or: &str| a.store.str("spaces", k, or).to_string();
        let color = s("color", "accent");
        Look {
            shape: s("shape", "capsule"),
            fill: s("fill", "soft"),
            label: s("label", "none"),
            others: s("others", "auto"),
            text: s("text", "auto"),
            urgent: s("urgent", "auto"),
            rainbow: color == "rainbow",
            color,
            all: a.store.bool("spaces", "all", false),
            empty: a.store.bool("spaces", "empty", true),
            gap: a.store.num("spaces", "gap", 1.) as f32,
            wide: a.store.num("spaces", "wide", 28.) as f32,
            high: a.store.num("spaces", "height", 24.) as f32,
            dot: a.store.num("spaces", "dot", 8.) as f32,
            ease: if a.store.bool("spaces", "bounce", true) { Ease::Back } else { Ease::Out },
        }
    }
    fn color(&self, idx: u64, th: &Theme) -> Col {
        match self.color.as_str() {
            "accent" => th.primary,
            "text" => th.ink,
            "rainbow" => {
                let c = ACCENTS[[0, 1, 2, 4, 5, 6][(idx.max(1) as usize - 1) % 6]];
                Col::hex(if th.light { c.2 } else { c.1 })
            }
            c => crate::skins::hex(c).unwrap_or(th.primary),
        }
    }
    /// Colours of the marks that are not active, and of urgent ones
    fn other(&self, idx: u64, th: &Theme) -> Col {
        if self.rainbow && self.others == "auto" { self.color(idx, th) } else { crate::skins::tone(th, &self.others).unwrap_or(th.ink) }
    }
    fn alarm(&self, th: &Theme) -> Col {
        crate::skins::tone(th, &self.urgent).unwrap_or(th.red)
    }
    fn label(&self, w: &Workspace) -> String {
        let n = w.idx as usize;
        match self.label.as_str() {
            "number" => n.to_string(),
            "roman" => roman(n),
            "letter" => ((b'A' + (n.max(1) - 1) as u8 % 26) as char).to_string(),
            "both" => w.name.as_ref().map_or(n.to_string(), |t| format!("{n} {t}")),
            "name" => w.name.clone().unwrap_or(n.to_string()),
            _ => String::new(),
        }
    }
}
fn roman(mut n: usize) -> String {
    let mut s = String::new();
    for (v, t) in [(50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= v {
            s += t;
            n -= v;
        }
    }
    s
}

pub fn list(a: &App, out: &str) -> Vec<Workspace> {
    let mut v: Vec<Workspace> = a.s.niri.spaces.iter().filter(|w| w.output == out && (w.active || w.name.as_deref() != Some(crate::scratch::NAME))).cloned().collect();
    v.sort_by_key(|w| w.idx);
    v
}
/// Those the bar shows. `spaces.least` adds places for ones that do not exist yet, as other
/// desktops with a fixed number have them; their id is of no workspace.
fn shown(a: &App, out: &str, look: &Look) -> Vec<Workspace> {
    let all = list(a, out);
    let mut v: Vec<Workspace> = all.iter().filter(|w| look.empty || w.active || w.urgent || !a.windows_of(w.id).is_empty()).cloned().collect();
    let last = all.last().map_or(0, |w| w.idx);
    let least = a.store.num("spaces", "least", 0.) as u64;
    v.extend((last + 1..=least).map(|idx| Workspace { id: u64::MAX - idx, idx, output: out.into(), ..Workspace::default() }));
    v
}
/// Button 1 goes there, the others do what `spaces.right` and `spaces.middle` say.
fn press(a: &mut App, n: u8, ws: &Workspace) {
    let what = match n { 3 => a.store.str("spaces", "right", "overview"), 2 => a.store.str("spaces", "middle", "none"), _ => "go" };
    // niri takes one that is not there for the last, empty one.
    let to = if ws.id > u64::MAX - 100 { serde_json::json!({ "Index": ws.idx }) } else { serde_json::json!({ "Id": ws.id }) };
    match what {
        "go" if !ws.active => a.niri("FocusWorkspace", serde_json::json!({ "reference": to })),
        "overview" => a.niri("ToggleOverview", serde_json::json!(null)),
        "move" => a.niri("MoveWindowToWorkspace", serde_json::json!({ "window_id": null, "reference": to, "focus": false })),
        _ => {}
    }
}
/// Scrolling goes to the next workspace, one for each notch.
pub fn wheel(a: &mut App, out: &str, dy: f32) {
    let s = &mut a.s.spaces;
    if s.wheel * dy < 0. { s.wheel = 0. }
    s.wheel += dy;
    if s.wheel.abs() >= 48. {
        let d = s.wheel.signum() as i32;
        s.wheel = 0.;
        let l = list(a, out);
        let d = if a.store.bool("spaces", "reverse", false) { -d } else { d };
        let (n, wrap) = (l.len() as i32, a.store.bool("spaces", "wrap", false));
        if let Some(n) = l.iter().position(|w| w.active).map(|i| i as i32 + d).map(|i| if wrap { i.rem_euclid(n) } else { i }).and_then(|i| l.get(i as usize)) {
            a.focus_space(n.id);
        }
    }
}
/// In a bar at the side: a dot or capsule each, under one another from `y`. Returns the height.
pub fn column(a: &mut App, ui: &mut Ui, y: f32) -> f32 {
    let look = Look::of(a);
    let spaces = shown(a, &ui.out, &look);
    let mut at = y;
    for ws in spaces {
        let used = !a.windows_of(ws.id).is_empty();
        let b = r(0., at, ui.w, if ws.active { 32. } else { 18. });
        let (th, to) = (ui.th, ws.clone());
        let over = ui.press(b, move |a, n| press(a, n, &to));
        let d = b.mid(if over { 11. } else { 9. }, if ws.active { 26. } else if over { 11. } else { 9. });
        let c = if ws.urgent { look.alarm(&th) } else if ws.active || look.rainbow && look.others == "auto" { look.color(ws.idx, &th) } else { look.other(ws.idx, &th).a(if used { 0.6 } else { 0.3 }) };
        ui.c.rect(d, if look.shape == "square" { 2. } else { d.w / 2. }, c);
        at += b.h + look.gap;
    }
    at - y
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let look = Look::of(a);
    let spaces = shown(a, &ui.out, &look);
    let most = a.store.num("spaces", "icons", 3.) as usize;
    let z = icon_size(a);
    a.s.spaces.widths.retain(|k, _| a.s.niri.spaces.iter().any(|w| w.id == *k));
    struct Slot { ws: Workspace, wins: Vec<crate::niri::Window>, first: usize, w: f32, label: String, most: usize }
    let mut slots = vec![];
    let lf = font(12.).semi();
    for ws in spaces {
        let wins = a.windows_of(ws.id);
        // How many icons this one shows
        let block = ws.active && look.shape == "block";
        let most = if !block && (ws.active || look.all) { most } else { 0 };
        let first = wins.iter().position(|w| Some(w.id) == ws.window).map_or(0, |i| (i + 1).saturating_sub(most));
        let extra = if most > 0 { wins.len().saturating_sub(most) } else { 0 };
        let n = wins.len().min(most) as f32;
        let icons = n * (z + 1.) + (n - 1.).max(0.) * 3. + if extra > 0 { 3. + ui.width(&format!("+{extra}"), font(11.).bold()) } else { 0. };
        let label = if block { String::new() } else { look.label(&ws) };
        let lw = if label.is_empty() { 0. } else { ui.width(&label, lf).min(110.) + if icons > 0. { 5. } else { 0. } };
        let to = match ws.active {
            true => (icons + lw + 12.).max(look.wide),
            false if icons + lw > 0. => icons + lw + 12.,
            false => (look.dot + 9.).max(17.),
        };
        let t = a.s.spaces.widths.entry(ws.id).or_insert(Tween::still(to));
        t.go(to, 320, look.ease);
        let w = ui.tween(&t.clone());
        slots.push(Slot { ws, wins, first, w, label, most });
    }
    let total = slots.iter().map(|s| s.w + look.gap).sum::<f32>();
    let left = right - total;
    let out = ui.out.clone();
    ui.scroll(r(left, 0., total, height()), move |a, dy| if a.store.bool("spaces", "wheel", true) { wheel(a, &out, dy) });
    let mut x = left;
    if a.store.bool("spaces", "plate", false) && !slots.is_empty() {
        let h = (look.high + 4.).min(height());
        ui.c.rect(r(left - 2., (height() - h) / 2., total - look.gap + 4., h), if look.shape == "square" { 7. } else { h / 2. }, ui.th.ink.a(0.1));
    }
    let faint = a.store.num("spaces", "dim", 55.) as f32 / 100.;
    for s in slots {
        let b = r(x, 0., s.w, height());
        x += s.w + look.gap;
        let (id, active, th) = (s.ws.id, s.ws.active, ui.th);
        let to = s.ws.clone();
        let over = ui.press(b, move |a, n| {
            hide(a);
            press(a, n, &to);
        });
        let (cx, o) = (b.cx(), ui.out.clone());
        ui.enter(b, move |a, on| if on { rest(a, &o, id, cx) } else { hide(a) });
        let tint = look.color(s.ws.idx, &th);
        let mut ink = th.ink;
        let c = b.mid(b.w, look.high.min(height()));
        let corner = if look.shape == "square" { 6. } else { c.h / 2. };
        let content = !s.label.is_empty() || (s.most > 0 && !s.wins.is_empty());
        if active {
            match (look.shape.as_str(), look.fill.as_str()) {
                ("block", _) => {}
                ("line", _) => ui.c.rect(r(c.x + 3., b.bottom() - 4., c.w - 6., 3.), 1.5, tint),
                ("top", _) => ui.c.rect(r(c.x + 3., 1., c.w - 6., 3.), 1.5, tint),
                ("thin", _) if !content => ui.c.rect(b.mid(b.w - 6., look.dot), look.dot / 2., tint),
                ("thin", _) => ui.c.rect(r(c.x + 3., b.bottom() - 4., c.w - 6., 3.), 1.5, tint),
                ("plain", _) => ink = tint,
                (_, "solid") => {
                    ui.c.rect(c, corner, tint);
                    ink = crate::skins::on(tint);
                }
                (_, "outline") => ui.c.border(c, corner, 1.5, tint),
                _ => {
                    ui.c.rect(c, corner, tint.a(0.3));
                    ui.c.border(c, corner, 1., tint.a(0.65));
                }
            }
            if !content && look.shape != "thin" {
                ui.c.rect(c.mid(look.dot, look.dot), if look.shape == "block" { 1. } else if look.shape == "square" { 2. } else { look.dot / 2. }, if look.fill == "solid" && ink != th.ink { ink } else { tint });
            }
        } else if content {
            // The colour also marks the others when every workspace has its own.
            let k = if over { 0.95 } else if s.wins.is_empty() { 0.4 } else { 0.75 };
            ink = if s.ws.urgent { look.alarm(&th) } else { look.other(s.ws.idx, &th).a(k) };
            if over {
                ui.c.rect(c, corner, th.ink.a(0.1));
            }
        } else {
            let d = if over { look.dot + 3. } else if s.wins.is_empty() { look.dot - 1. } else { look.dot };
            let dot = if matches!(look.shape.as_str(), "line" | "top") { b.mid(d + 3., 3.) } else { b.mid(d, d) };
            let corner = if look.shape == "square" { 2. } else { dot.h / 2. };
            let ink = look.other(s.ws.idx, &th);
            if s.ws.urgent {
                ui.c.rect(dot, corner, look.alarm(&th));
            } else if s.wins.is_empty() && look.shape != "line" {
                ui.c.border(dot, corner, 1.5, ink.a(if over { 0.9 } else { 0.4 }));
            } else {
                ui.c.rect(dot, corner, ink.a(if over { 0.95 } else if s.wins.is_empty() { 0.3 } else { 0.6 }));
            }
        }
        if !content {
            continue;
        }
        let shown = &s.wins[s.first.min(s.wins.len())..(s.first + s.most).min(s.wins.len())];
        let extra = if s.most > 0 { s.wins.len().saturating_sub(s.most) } else { 0 };
        let ew = if extra > 0 { 3. + ui.width(&format!("+{extra}"), font(11.).bold()) } else { 0. };
        let n = shown.len() as f32;
        let lw = if s.label.is_empty() { 0. } else { ui.width(&s.label, lf).min(110.) };
        let iw = if shown.is_empty() { 0. } else { n * (z + 4.) - 3. + ew };
        let all = lw + iw + if lw > 0. && iw > 0. { 5. } else { 0. };
        let mut ix = b.cx() - all / 2.;
        if lw > 0. {
            // Inactive and urgent ones keep their strength and warning.
            let ink = if s.ws.urgent { ink } else { crate::skins::tone(&th, &look.text).map_or(ink, |c| if active { c } else { c.a(ink.3) }) };
            ui.text(r(ix, 0., lw + 1., height()), &s.label, lf.color(ink), Al::Left);
            ix += lw + 5.;
        }
        for w in shown {
            let ib = r(ix, 0., z + 1., height());
            let wid = w.id;
            let over = ui.press(ib, move |a, _| { hide(a); a.focus_window(wid) });
            let icon = a.s.apps.icon(&w.app_id);
            let k = if !active { if over { 0.9 } else { faint } } else if s.ws.window == Some(w.id) || over { 1. } else { 0.5 };
            let ic = ib.mid(z, z);
            if !ui.icon(ic, &icon, k) {
                ui.icon(ic, "application-x-executable", k);
            }
            ix += z + 4.;
        }
        if extra > 0 {
            ui.text(r(ix, 0., ew, height()), &format!("+{extra}"), font(11.).bold().color(ink), Al::Left);
        }
    }
    left
}

fn rest(a: &mut App, out: &str, id: u64, cx: f32) {
    if !a.store.bool("spaces", "card", true) {
        return;
    }
    let mut t = a.s.spaces.timer.take();
    a.cancel(&mut t);
    let open = a.is_open(a.s.spaces.win);
    let out = out.to_string();
    a.s.spaces.timer = Some(a.after(if open { 0 } else { 350 }, move |a| {
        a.s.spaces.timer = None;
        a.s.spaces.card = Some((id, cx));
        let w = a.s.spaces.win;
        if a.is_open(w) {
            a.redraw_win(w);
        } else {
            a.s.spaces.win = a.open(Spec { fade: 120, ..Spec::layer("spaces", &out, card) });
        }
    }));
}
fn hide(a: &mut App) {
    let mut t = a.s.spaces.timer.take();
    a.cancel(&mut t);
    a.s.spaces.timer = Some(a.after(80, |a| {
        a.s.spaces.timer = None;
        let w = a.s.spaces.win;
        a.close(w);
    }));
}
/// Never takes input
fn card(a: &mut App, ui: &mut Ui) {
    ui.input_only(vec![]);
    let Some((id, cx)) = a.s.spaces.card else { return };
    let Some(ws) = a.s.niri.spaces.iter().find(|w| w.id == id).cloned() else { return };
    let wins = a.windows_of(id);
    let n = wins.len().min(8) as f32;
    let (w, h, p) = (250., 17. + n * 29. + 22., 26.);
    ui.resize(w + 2. * p, h + 2. * p);
    let x = (cx - w / 2.).min(a.out(&ui.out).w as f32 - w - 6.).max(6.);
    let (anchor, m) = crate::bar::hang(x, 6., p);
    if a.wins.iter().any(|w| w.id == ui.win && w.spec.margin != m) {
        a.place(ui.win, |s| (s.anchor, s.margin) = (anchor, m));
    }
    let b = r(p, p, w, h);
    ui.panel(b, 14.);
    let name = match &ws.name {
        Some(n) if n == crate::scratch::NAME => "Scratchpad".into(),
        Some(n) => n.chars().take(1).flat_map(char::to_uppercase).chain(n.chars().skip(1)).collect(),
        None => format!("Workspace {}", ws.idx),
    };
    ui.text(r(b.x + 12., b.y + 11., 150., 17.), &name, font(13.).bold(), Al::Left);
    let count = match wins.len() { 0 => "Empty".into(), 1 => "1 window".into(), n => format!("{n} windows") };
    let dim = ui.th.ink.a(0.5);
    ui.text(r(b.x + 130., b.y + 11., w - 142., 17.), &count, font(11.).color(dim), Al::Right);
    let mut y = b.y + 35.;
    for k in wins.iter().take(8) {
        let icon = a.s.apps.icon(&k.app_id);
        ui.icon(r(b.x + 12., y + 1., 20., 20.), &icon, 1.);
        ui.text(r(b.x + 40., y, w - 52., 22.), if k.title.is_empty() { &k.app_id } else { &k.title }, font(12.), Al::Left);
        y += 29.;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn numerals() {
        assert_eq!([1, 4, 9, 14, 42].map(super::roman), ["I", "IV", "IX", "XIV", "XLII"]);
    }
}
