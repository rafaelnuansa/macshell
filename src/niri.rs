//! niri's event stream and commands
use crate::app::App;
use serde_json::{Value, json};
use std::{io::{BufRead, BufReader, Write}, os::unix::net::UnixStream, time::Duration};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    pub id: u64,
    pub idx: u64,
    pub name: Option<String>,
    pub output: String,
    pub active: bool,
    pub focused: bool,
    pub urgent: bool,
    pub window: Option<u64>, // the active one
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Window {
    pub id: u64,
    pub title: String,
    pub app_id: String,
    pub pid: i64,
    pub workspace: Option<u64>,
    pub focused: bool,
    pub floating: bool,
    pub urgent: bool,
    pub column: Option<(u64, u64)>, // place among the tiled windows
    pub pos: Option<(f64, f64)>,    // on the workspace; tiled windows have none
    pub size: (f64, f64),
}
#[derive(Default)]
pub struct State {
    pub windows: Vec<Window>,
    pub spaces: Vec<Workspace>,
    pub overview: bool,
    cmd: Option<UnixStream>,
}

fn space(v: &Value) -> Workspace {
    Workspace {
        id: v["id"].as_u64().unwrap_or(0),
        idx: v["idx"].as_u64().unwrap_or(0),
        name: v["name"].as_str().map(String::from),
        output: v["output"].as_str().unwrap_or("").into(),
        active: v["is_active"] == true,
        focused: v["is_focused"] == true,
        urgent: v["is_urgent"] == true,
        window: v["active_window_id"].as_u64(),
    }
}
fn layout(w: &mut Window, l: &Value) {
    let pair = |v: &Value| Some((v[0].as_f64()?, v[1].as_f64()?));
    w.column = pair(&l["pos_in_scrolling_layout"]).map(|p| (p.0 as u64, p.1 as u64));
    let off = pair(&l["window_offset_in_tile"]).unwrap_or_default();
    w.pos = pair(&l["tile_pos_in_workspace_view"]).map(|p| (p.0 + off.0, p.1 + off.1));
    w.size = pair(&l["window_size"]).unwrap_or_default();
}
fn window(v: &Value) -> Window {
    let mut w = Window {
        id: v["id"].as_u64().unwrap_or(0),
        title: v["title"].as_str().unwrap_or("").into(),
        app_id: v["app_id"].as_str().unwrap_or("").into(),
        pid: v["pid"].as_i64().unwrap_or(0),
        workspace: v["workspace_id"].as_u64(),
        focused: v["is_focused"] == true,
        floating: v["is_floating"] == true,
        urgent: v["is_urgent"] == true,
        ..Window::default()
    };
    layout(&mut w, &v["layout"]);
    w
}

pub fn start(app: &mut App) {
    let Ok(path) = std::env::var("NIRI_SOCKET") else { return };
    let tx = app.tx.clone();
    std::thread::spawn(move || loop {
        if let Ok(mut s) = UnixStream::connect(&path) {
            let _ = s.write_all(b"\"EventStream\"\n");
            for l in BufReader::new(s).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&l) {
                    if !tx.send(move |a| event(a, &v)) {
                        return;
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_secs(1));
    });
}

/// A question niri answers, e.g. `request(&json!("Outputs"))`; quick, over a local socket
pub fn request(q: &Value) -> Option<Value> {
    let mut s = UnixStream::connect(std::env::var("NIRI_SOCKET").ok()?).ok()?;
    s.write_all(format!("{q}\n").as_bytes()).ok()?;
    let mut l = String::new();
    BufReader::new(s).read_line(&mut l).ok()?;
    let v: Value = serde_json::from_str(&l).ok()?;
    if let Some(e) = v.get("Err") {
        eprintln!("niri: {e}");
        return None;
    }
    Some(v["Ok"].clone())
}

fn event(a: &mut App, v: &Value) {
    let Some((name, e)) = v.as_object().and_then(|o| o.iter().next()) else { return };
    let s = &mut a.s.niri;
    let id = e["id"].as_u64().unwrap_or(0);
    let before = (s.windows.clone(), s.spaces.clone(), s.overview);
    match name.as_str() {
        "WorkspacesChanged" => s.spaces = e["workspaces"].as_array().unwrap().iter().map(space).collect(),
        "WorkspaceActivated" => {
            let out = s.spaces.iter().find(|w| w.id == id).map(|w| w.output.clone());
            for w in &mut s.spaces {
                if Some(&w.output) == out.as_ref() {
                    w.active = w.id == id;
                }
                if e["focused"] == true {
                    w.focused = w.id == id;
                }
            }
        }
        "WorkspaceActiveWindowChanged" => {
            if let Some(w) = s.spaces.iter_mut().find(|w| Some(w.id) == e["workspace_id"].as_u64()) {
                w.window = e["active_window_id"].as_u64();
            }
        }
        "WorkspaceUrgencyChanged" => if let Some(w) = s.spaces.iter_mut().find(|w| w.id == id) { w.urgent = e["urgent"] == true },
        "WindowsChanged" => s.windows = e["windows"].as_array().unwrap().iter().map(window).collect(),
        "WindowOpenedOrChanged" => {
            let n = window(&e["window"]);
            if n.focused {
                s.windows.iter_mut().for_each(|w| w.focused = false);
            }
            match s.windows.iter_mut().find(|w| w.id == n.id) {
                Some(w) => *w = n,
                None => s.windows.push(n),
            }
        }
        "WindowClosed" => s.windows.retain(|w| w.id != id),
        "WindowFocusChanged" => s.windows.iter_mut().for_each(|w| w.focused = Some(w.id) == e["id"].as_u64()),
        "WindowUrgencyChanged" => if let Some(w) = s.windows.iter_mut().find(|w| w.id == id) { w.urgent = e["urgent"] == true },
        "WindowLayoutsChanged" => {
            for c in e["changes"].as_array().into_iter().flatten() {
                if let Some(w) = s.windows.iter_mut().find(|w| Some(w.id) == c[0].as_u64()) {
                    layout(w, &c[1]);
                }
            }
        }
        "KeyboardLayoutsChanged" => {
            let l = &e["keyboard_layouts"];
            let names = l["names"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect();
            return crate::keys::layouts(a, Some(names), l["current_idx"].as_u64().unwrap_or(0) as usize);
        }
        "KeyboardLayoutSwitched" => return crate::keys::layouts(a, None, e["idx"].as_u64().unwrap_or(0) as usize),
        "ConfigLoaded" => return if e["failed"] != true { crate::display::sync(a) },
        "OverviewOpenedOrClosed" => s.overview = e["is_open"] == true,
        _ => return,
    }
    if before != (s.windows.clone(), s.spaces.clone(), s.overview) {
        crate::niri_changed(a, &before.0);
    }
}

impl App {
    pub fn niri_focused_output(&self) -> String {
        self.s.niri.spaces.iter().find(|w| w.focused).map_or(String::new(), |w| w.output.clone())
    }
    /// `app.niri("FocusWindow", json!({"id": 3}))`
    pub fn niri(&mut self, action: &str, args: Value) {
        let args = if args.is_null() { json!({}) } else { args };
        let line = format!("{}\n", json!({ "Action": { action: args } }));
        for _ in 0..2 {
            if self.s.niri.cmd.is_none() {
                self.s.niri.cmd = std::env::var("NIRI_SOCKET").ok().and_then(|p| UnixStream::connect(p).ok());
                // Someone has to read the answers, and they say what went wrong.
                if let Some(s) = self.s.niri.cmd.as_ref().and_then(|s| s.try_clone().ok()) {
                    std::thread::spawn(move || {
                        for l in BufReader::new(s).lines().map_while(Result::ok) {
                            if l.starts_with("{\"Err\"") {
                                eprintln!("niri: {l}");
                            }
                        }
                    });
                }
            }
            if self.s.niri.cmd.as_mut().is_some_and(|s| s.write_all(line.as_bytes()).is_ok()) {
                return;
            }
            self.s.niri.cmd = None;
        }
    }
    pub fn niri_spawn<S: AsRef<str>>(&mut self, cmd: &[S]) {
        let c: Vec<&str> = cmd.iter().map(|s| s.as_ref()).collect();
        self.niri("Spawn", json!({ "command": c }));
    }
    pub fn focus_window(&mut self, id: u64) {
        // One that is put away comes here; going there would show all of them.
        if crate::scratch::parked(self).contains(&id) {
            return crate::scratch::bring(self, id);
        }
        self.niri("FocusWindow", json!({ "id": id }));
    }
    pub fn close_window(&mut self, id: u64) {
        self.niri("CloseWindow", json!({ "id": id }));
    }
    pub fn focus_space(&mut self, id: u64) {
        self.niri("FocusWorkspace", json!({ "reference": { "Id": id } }));
    }
    /// The windows of a workspace, left to right as on screen, floating ones last
    pub fn windows_of(&self, space: u64) -> Vec<Window> {
        let mut v: Vec<Window> = self.s.niri.windows.iter().filter(|w| w.workspace == Some(space)).cloned().collect();
        v.sort_by_key(|w| w.column.unwrap_or((9999, w.id)));
        v
    }
    pub fn focused_window(&self) -> Option<&Window> {
        self.s.niri.windows.iter().find(|w| w.focused)
    }
}
