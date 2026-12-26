//! Scratchpad and minimized windows: put aside on a named workspace, which the bar leaves out
use crate::{app::App, bar, clip::toast, gfx::*, ipc::Answer, menu::{self, At, item}, ui::*};
use serde_json::json;

pub const NAME: &str = "macshell-scratchpad";
#[derive(Default)]
pub struct State {
    /// Window ids, most recently used first
    members: Vec<u64>,
    /// On its way there: until it arrives the workspace is empty, but needed
    coming: Option<u64>,
    /// The workspace that had the focus last, other than ours: id and place
    last: Option<(u64, u64)>,
    overview: bool,
}

fn pad(a: &App) -> Option<u64> {
    a.s.niri.spaces.iter().find(|w| w.name.as_deref() == Some(NAME)).map(|w| w.id)
}
/// Drops closed windows from the list and adds ones that are parked but unknown
fn live(a: &mut App) -> Vec<u64> {
    let pad = pad(a);
    let wins = &a.s.niri.windows;
    let m = &mut a.s.scratch.members;
    m.retain(|id| wins.iter().any(|w| w.id == *id));
    for w in wins.iter().filter(|w| pad.is_some() && w.workspace == pad) {
        if !m.contains(&w.id) {
            m.push(w.id);
        }
    }
    m.clone()
}
/// The workspace to park on; names a free one if there is none yet
fn place(a: &mut App) -> Option<u64> {
    if let Some(p) = pad(a) {
        return Some(p);
    }
    let (s, out) = (&a.s.niri, a.focused_output());
    let free = s.spaces.iter().filter(|w| w.name.is_none() && !w.active && !s.windows.iter().any(|x| x.workspace == Some(w.id)));
    // On the same screen, so the window keeps its size
    let free = free.max_by_key(|w| (w.output == out, w.idx))?.id;
    a.niri("SetWorkspaceName", json!({ "name": NAME, "workspace": { "Id": free } }));
    Some(free)
}
fn move_to(a: &mut App, id: u64, space: u64) {
    // To anywhere but the workspaces in use it is put away.
    a.s.scratch.coming = a.s.niri.spaces.iter().any(|w| w.id == space && !w.active).then_some(id);
    a.niri("MoveWindowToWorkspace", json!({ "window_id": id, "reference": { "Id": space }, "focus": false }));
}
fn add(a: &mut App) {
    let Some(w) = a.focused_window().cloned() else { return };
    live(a);
    let Some(p) = place(a) else { return toast(a, "Scratchpad", "No free workspace") };
    a.s.scratch.members.retain(|m| *m != w.id);
    a.s.scratch.members.insert(0, w.id);
    a.niri("MoveWindowToFloating", json!({ "id": w.id }));
    a.niri("SetWindowWidth", json!({ "id": w.id, "change": { "SetProportion": 70. } }));
    a.niri("SetWindowHeight", json!({ "id": w.id, "change": { "SetProportion": 70. } }));
    a.niri("CenterWindow", json!({ "id": w.id }));
    move_to(a, w.id, p);
    toast(a, "Moved to scratchpad", &w.title);
}
fn toggle(a: &mut App) {
    let list = live(a);
    let here = a.s.niri.spaces.iter().find(|w| w.focused).map(|w| w.id);
    let (Some(&first), Some(here)) = (list.first(), here) else {
        return toast(a, "Scratchpad is empty", "Mod+Shift+S puts a window in it");
    };
    let shown: Vec<u64> = a.s.niri.windows.iter().filter(|w| list.contains(&w.id) && w.workspace == Some(here)).map(|w| w.id).collect();
    if !shown.is_empty() && pad(a) != Some(here) {
        match place(a) {
            Some(p) => shown.into_iter().for_each(|w| move_to(a, w, p)),
            None => toast(a, "Scratchpad", "No free workspace"),
        }
        return;
    }
    bring(a, first);
}
/// Windows that are put away, minimized or in the scratchpad
pub fn parked(a: &App) -> Vec<u64> {
    let Some(p) = pad(a) else { return vec![] };
    a.s.niri.windows.iter().filter(|w| w.workspace == Some(p)).map(|w| w.id).collect()
}
/// Puts a window away as it is
pub fn minimize(a: &mut App, id: u64) {
    match place(a) {
        Some(p) => move_to(a, id, p),
        None => toast(a, "Minimize", "No free workspace"),
    }
}
/// Back to where one is working
pub fn bring(a: &mut App, id: u64) {
    let pad = pad(a);
    let here = a.s.niri.spaces.iter().find(|w| w.focused && Some(w.id) != pad).map(|w| w.id).or(a.s.scratch.last.map(|l| l.0));
    if let Some(h) = here {
        move_to(a, id, h);
    }
    // A minimized window is an ordinary one again; those of the scratchpad float.
    if a.s.niri.windows.iter().any(|w| w.id == id && !w.floating) {
        a.s.scratch.members.retain(|m| *m != id);
    }
    a.niri("FocusWindow", json!({ "id": id }));
}
/// Ids for the bar, "min:ID"; without them nothing would show the windows while the Dock is away
pub fn bar_items(a: &App) -> Vec<String> {
    if !a.store.bool("bar", "minimized", true) { vec![] } else { parked(a).into_iter().take(8).map(|i| format!("min:{i}")).collect() }
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32, id: u64) -> f32 {
    let Some(w) = a.s.niri.windows.iter().find(|w| w.id == id).cloned() else { return right };
    let (z, h) = (bar::icon_size(a).max(18.), bar::height());
    let x = right - z - 10.;
    let (owner, out) = (format!("min:{id}"), ui.out.clone());
    bar::button(ui, x, z + 10., menu::is_open(a, &owner), move |a, n| if n == 1 { bring(a, id) } else {
        let v = vec![menu::info(w.title.clone()), menu::line(), item("Show", move |a| bring(a, id)), item("Close", move |a| a.close_window(id))];
        menu::open(a, &owner, &out, At::Below(x), v);
    });
    let b = r(x + 5., ((h - z) / 2.).round(), z, z);
    let icon = a.s.apps.icon(&w.app_id);
    if !ui.icon(b, &icon, 0.75) {
        ui.icon(b, "application-x-executable", 0.75);
    }
    // The mark of a window that is put away
    ui.c.rect(r(b.cx() - 4., b.bottom() + 1., 8., 2.), 1., ui.th.ink.a(0.6));
    x
}
/// Nobody wants to land on the workspace of what is put away: goes on to the next one.
fn skip(a: &mut App) {
    let open = std::mem::replace(&mut a.s.scratch.overview, a.s.niri.overview);
    let Some(now) = a.s.niri.spaces.iter().find(|w| w.focused).cloned() else { return };
    if Some(now.id) != pad(a) {
        a.s.scratch.last = Some((now.id, now.idx));
        return;
    }
    if a.s.niri.overview {
        return;
    }
    // Picked in the overview
    // shortcut: an app that raises its own minimized window is passed by, as niri doesn't say who asked
    if let (true, Some(w)) = (open, a.focused_window().map(|w| w.id)) {
        return bring(a, w);
    }
    let l: Vec<(u64, u64)> = a.s.niri.spaces.iter().filter(|w| w.output == now.output).map(|w| (w.id, w.idx)).collect();
    if let Some(to) = beyond(&l, now.idx, a.s.scratch.last.map_or(0, |l| l.1)) {
        a.focus_space(to);
    }
}
/// The neighbour of the workspace at `at`, away from `from`; the other one at the end
fn beyond(l: &[(u64, u64)], at: u64, from: u64) -> Option<u64> {
    let find = |i: u64| l.iter().find(|w| w.1 == i).map(|w| w.0);
    let (down, up) = (find(at + 1), find(at.wrapping_sub(1)));
    if from > at { up.or(down) } else { down.or(up) }
}
/// Makes the focused window an ordinary one again
fn release(a: &mut App) {
    let list = live(a);
    let Some(id) = a.focused_window().map(|w| w.id).filter(|id| list.contains(id)) else { return };
    a.s.scratch.members.retain(|m| *m != id);
    a.niri("MoveWindowToTiling", json!({ "id": id }));
    if let Some(p) = pad(a).filter(|p| !a.s.niri.windows.iter().any(|w| w.workspace == Some(*p))) {
        unname(a, p);
    }
}
fn unname(a: &mut App, space: u64) {
    a.niri("UnsetWorkspaceName", json!({ "reference": { "Id": space } }));
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["toggle"] => toggle(a),
        ["move"] => add(a),
        ["restore"] => release(a),
        ["minimize"] => if let Some(w) = a.focused_window().map(|w| w.id) { minimize(a, w) },
        ["unminimize"] => if let Some(w) = parked(a).last().copied() { bring(a, w) },
        _ => return None,
    }
    Some(String::new())
}
/// Gives the workspace back once its last window is closed
pub fn niri_changed(a: &mut App) {
    skip(a);
    if let Some(p) = pad(a) {
        let wins = &a.s.niri.windows;
        a.s.scratch.coming = a.s.scratch.coming.filter(|c| wins.iter().any(|w| w.id == *c && w.workspace != Some(p)));
        if live(a).is_empty() && a.s.scratch.coming.is_none() {
            unname(a, p);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn passes_by() {
        let l = [(10, 1), (20, 2), (30, 3)];
        assert_eq!([super::beyond(&l, 2, 1), super::beyond(&l, 2, 3), super::beyond(&l, 3, 2), super::beyond(&l, 1, 2)], [Some(30), Some(10), Some(20), Some(20)]);
    }
}
