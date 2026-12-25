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

pub fn list(a: &App, out: &str) -> Vec<Workspace> {
    let mut v: Vec<Workspace> = a.s.niri.spaces.iter().filter(|w| w.output == out && (w.active || w.name.as_deref() != Some(crate::scratch::NAME))).cloned().collect();
    v.sort_by_key(|w| w.idx);
    v
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let spaces = list(a, &ui.out);
    let most = a.store.num("spaces", "icons", 3.) as usize;
    let z = icon_size(a);
    a.s.spaces.widths.retain(|k, _| a.s.niri.spaces.iter().any(|w| w.id == *k));
    struct Slot { ws: Workspace, wins: Vec<crate::niri::Window>, first: usize, w: f32 }
    let mut slots = vec![];
    for ws in spaces {
        let wins = a.windows_of(ws.id);
        let first = wins.iter().position(|w| Some(w.id) == ws.window).map_or(0, |i| (i + 1).saturating_sub(most));
        let extra = if most > 0 { wins.len().saturating_sub(most) } else { 0 };
        let n = wins.len().min(most) as f32;
        let icons = n * (z + 1.) + (n - 1.).max(0.) * 3. + if extra > 0 { 3. + ui.width(&format!("+{extra}"), font(11.).bold()) } else { 0. };
        let to = if ws.active { (icons + 12.).max(28.) } else { 17. };
        let t = a.s.spaces.widths.entry(ws.id).or_insert(Tween::still(to));
        t.go(to, 320, Ease::Back);
        let w = ui.tween(&t.clone());
        slots.push(Slot { ws, wins, first, w });
    }
    let total = slots.iter().map(|s| s.w + 1.).sum::<f32>();
    let left = right - total;
    let out = ui.out.clone();
    ui.scroll(r(left, 0., total, height()), move |a, dy| {
        let s = &mut a.s.spaces;
        if s.wheel * dy < 0. { s.wheel = 0. }
        s.wheel += dy;
        if s.wheel.abs() >= 48. {
            let d = s.wheel.signum() as i32;
            s.wheel = 0.;
            let l = list(a, &out);
            if let Some(n) = l.iter().position(|w| w.active).and_then(|i| l.get((i as i32 + d) as usize)) {
                a.focus_space(n.id);
            }
        }
    });
    let mut x = left;
    for s in slots {
        let b = r(x, 0., s.w, height());
        x += s.w + 1.;
        let (id, active, th) = (s.ws.id, s.ws.active, ui.th);
        let over = ui.press(b, move |a, n| {
            hide(a);
            if n == 3 { a.niri("ToggleOverview", serde_json::json!(null)) } else if !active { a.focus_space(id) }
        });
        let (cx, o) = (b.cx(), ui.out.clone());
        ui.enter(b, move |a, on| if on { rest(a, &o, id, cx) } else { hide(a) });
        if active {
            let c = b.mid(b.w, 24.);
            ui.c.rect(c, 12., th.primary.a(0.3));
            ui.c.border(c, 12., 1., th.primary.a(0.65));
            if s.wins.is_empty() || most == 0 {
                ui.c.rect(c.mid(8., 8.), 4., th.primary);
            }
            let shown = &s.wins[s.first.min(s.wins.len())..(s.first + most).min(s.wins.len())];
            let extra = if most > 0 { s.wins.len().saturating_sub(most) } else { 0 };
            let ew = if extra > 0 { 3. + ui.width(&format!("+{extra}"), font(11.).bold()) } else { 0. };
            let n = shown.len() as f32;
            let mut ix = b.cx() - (n * (z + 4.) - 3. + ew) / 2.;
            for w in shown {
                let ib = r(ix, 0., z + 1., height());
                let wid = w.id;
                let over = ui.press(ib, move |a, _| { hide(a); a.focus_window(wid) });
                let icon = a.s.apps.icon(&w.app_id);
                let k = if s.ws.window == Some(w.id) || over { 1. } else { 0.5 };
                let ic = ib.mid(z, z);
                if !ui.icon(ic, &icon, k) {
                    ui.icon(ic, "application-x-executable", k);
                }
                ix += z + 4.;
            }
            if extra > 0 {
                ui.text(r(ix, 0., ew, height()), &format!("+{extra}"), font(11.).bold(), Al::Left);
            }
        } else {
            let d = if over { 11. } else if s.wins.is_empty() { 7. } else { 8. };
            let dot = b.mid(d, d);
            if s.ws.urgent {
                ui.c.rect(dot, d / 2., th.red);
            } else if s.wins.is_empty() {
                ui.c.border(dot, d / 2., 1.5, th.ink.a(if over { 0.9 } else { 0.4 }));
            } else {
                ui.c.rect(dot, d / 2., th.ink.a(if over { 0.95 } else { 0.6 }));
            }
        }
    }
    left
}

fn rest(a: &mut App, out: &str, id: u64, cx: f32) {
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
    let x = (cx - w / 2.).min(a.out(&ui.out).w as f32 - w - 6.).max(6.) - p;
    let m = ((height() + 6. - p) as i32, 0, 0, x as i32);
    if a.wins.iter().any(|w| w.id == ui.win && w.spec.margin != m) {
        a.place(ui.win, |s| s.margin = m);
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
