//! Scratchpad: windows put aside on a named workspace, which the bar leaves out
use crate::{app::App, clip::toast, ipc::Answer};
use serde_json::json;

pub const NAME: &str = "macshell-scratchpad";
#[derive(Default)]
pub struct State {
    /// Window ids, most recently used first
    members: Vec<u64>,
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
    let s = &a.s.niri;
    let free = s.spaces.iter().rfind(|w| w.name.is_none() && !w.active && !s.windows.iter().any(|x| x.workspace == Some(w.id)))?.id;
    a.niri("SetWorkspaceName", json!({ "name": NAME, "workspace": { "Id": free } }));
    Some(free)
}
fn move_to(a: &mut App, id: u64, space: u64) {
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
    move_to(a, first, here);
    a.focus_window(first);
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
        _ => return None,
    }
    Some(String::new())
}
/// Gives the workspace back once its last window is closed
pub fn niri_changed(a: &mut App) {
    if let Some(p) = pad(a) {
        if live(a).is_empty() {
            unname(a, p);
        }
    }
}
