//! Two small dialogs, a rule for the focused window's app and a name for the workspace, and
//! the rules themselves: kept in the settings, and written as KDL that niri.kdl includes.
use crate::{app::{App, Spec}, gfx::*, ipc::Answer, ui::*};
use serde_json::{Value, json};
use smithay_client_toolkit::seat::keyboard::Keysym as K;

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub app_id: String,
    pub name: String,
    pub floating: bool,
    pub maximized: bool,
    /// Left out when the screen is shared
    pub hidden: bool,
    /// Percent
    pub opacity: i64,
}
impl Rule {
    pub fn new(app_id: &str, name: &str) -> Rule {
        Rule { app_id: app_id.into(), name: name.into(), floating: false, maximized: false, hidden: false, opacity: 100 }
    }
    fn empty(&self) -> bool {
        !(self.floating || self.maximized || self.hidden || self.opacity < 100)
    }
    fn kdl(&self) -> String {
        let mut exact = String::new();
        for c in self.app_id.chars() {
            if ".*+?^${}()|[]\\".contains(c) {
                exact.push('\\');
            }
            exact.push(c);
        }
        let mut t = format!("window-rule {{\n    match app-id={}\n", json!(format!("^{exact}$")));
        if self.floating { t += "    open-floating true\n" }
        if self.maximized { t += "    open-maximized true\n" }
        if self.opacity < 100 { t += &format!("    opacity {:.2}\n", self.opacity as f32 / 100.) }
        if self.hidden { t += "    block-out-from \"screencast\"\n" }
        t + "}"
    }
}

pub fn rules(a: &App) -> Vec<Rule> {
    a.store.data["rules"].as_object().into_iter().flatten().map(|(id, v)| Rule {
        app_id: id.clone(),
        name: v["name"].as_str().unwrap_or(id).into(),
        floating: v["floating"] == true,
        maximized: v["maximized"] == true,
        hidden: v["hidden"] == true,
        opacity: v["opacity"].as_i64().unwrap_or(100),
    }).collect()
}
fn write(a: &mut App, list: &[Rule]) {
    let all: serde_json::Map<String, Value> = list.iter().map(|r| (r.app_id.clone(), json!({ "name": r.name, "floating": r.floating, "maximized": r.maximized, "hidden": r.hidden, "opacity": r.opacity }))).collect();
    a.store.data["rules"] = all.into();
    a.store.save();
    let text = list.iter().map(Rule::kdl).collect::<Vec<_>>().join("\n");
    if let Err(e) = std::fs::write(a.store.dir.join("rules.kdl"), format!("// Written by macshell, see Settings, Windows\n{text}\n")) {
        eprintln!("rules.kdl: {e}");
    }
    a.redraw_all();
}
pub fn remove(a: &mut App, index: usize) {
    let mut l = rules(a);
    if index < l.len() {
        l.remove(index);
        write(a, &l);
    }
}
/// Adds a rule, or puts it in the place of rule `index`. niri checks it first, off this
/// thread. One that asks for nothing is removed.
pub fn save(a: &mut App, index: Option<usize>, rule: Rule) {
    let old = index.and_then(|i| rules(a).get(i).map(|r| r.app_id.clone()));
    let text = rule.kdl();
    a.bg(move || validate(&text), move |a, ok| {
        if let Err(e) = ok {
            eprintln!("window rule: {e}");
            return crate::clip::toast(a, "niri does not accept this rule", &e);
        }
        let mut l = rules(a);
        let at = l.iter().position(|r| Some(&r.app_id) == old.as_ref()).or(l.iter().position(|r| r.app_id == rule.app_id));
        match at {
            Some(i) => l[i] = rule.clone(),
            None => l.push(rule.clone()),
        }
        let mut n = 0;
        l.retain(|r| {
            n += (r.app_id == rule.app_id) as u32;
            !r.empty() && (r.app_id != rule.app_id || n == 1)
        });
        write(a, &l);
    });
}
/// Whether niri takes this text as (part of) its settings. Not for the main thread.
pub fn validate(kdl: &str) -> Result<(), String> {
    let p = format!("{}/macshell-check-{}.kdl", std::env::var("XDG_RUNTIME_DIR").unwrap_or("/tmp".into()), std::process::id());
    std::fs::write(&p, kdl).map_err(|e| e.to_string())?;
    let r = std::process::Command::new("niri").args(["validate", "-c", &p]).output();
    let _ = std::fs::remove_file(&p);
    match r {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().into()),
        Err(e) => Err(e.to_string()),
    }
}

// ---- the dialogs
#[derive(Default)]
pub struct State {
    ask: Option<Ask>,
}
enum Ask {
    Rule(Rule),
    /// Workspace, and whether it has a name now
    Name(u64, bool, Input),
    /// A file on the desktop
    File(String, Input),
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["windowRule", "toggle"] if a.s.winrules.ask.is_some() => a.close_popup(),
        ["windowRule", "toggle"] => if let Some(id) = a.focused_window().map(|w| w.app_id.clone()).filter(|i| !i.is_empty()) {
            let r = rules(a).into_iter().find(|r| r.app_id == id).unwrap_or_else(|| {
                let name = a.s.apps.lookup(&id).map_or(id.clone(), |e| e.name.clone());
                Rule::new(&id, &name)
            });
            open(a, Ask::Rule(r));
        },
        ["workspace", "rename"] => if let Some(w) = a.s.niri.spaces.iter().find(|w| w.focused).cloned() {
            open(a, Ask::Name(w.id, w.name.is_some(), Input::new(w.name.as_deref().unwrap_or(""))));
        },
        _ => return None,
    }
    Some(String::new())
}
const PAD: f32 = 26.;
const W: f32 = 320.;
fn open(a: &mut App, ask: Ask) {
    let o = a.out(&a.focused_output());
    let margin = ((o.h as f32 * 0.24 - PAD) as i32, 0, 0, ((o.w as f32 - W) / 2. - PAD) as i32);
    a.open_popup(Spec { margin, fade: 100, ..Spec::layer("dialog", &o.name, view).keys(key) }, 0., Some(|a| a.s.winrules.ask = None));
    a.s.winrules.ask = Some(ask);
}
pub fn ask_file(a: &mut App, path: String) {
    let i = Input::new(crate::spotlight::split(&path).1);
    open(a, Ask::File(path, i));
}
fn accept(a: &mut App) {
    let ask = a.s.winrules.ask.take();
    a.close_popup();
    match ask {
        Some(Ask::Rule(r)) => save(a, None, r),
        Some(Ask::Name(id, named, i)) => match i.text.trim() {
            "" if named => a.niri("UnsetWorkspaceName", json!({ "reference": { "Id": id } })),
            "" => {}
            n => a.niri("SetWorkspaceName", json!({ "name": n, "workspace": { "Id": id } })),
        },
        Some(Ask::File(p, i)) => crate::desktop::rename(a, &p, i.text.trim()),
        None => {}
    }
}
fn key(a: &mut App, _: u32, k: &Key) {
    match k.sym {
        K::Escape => a.close_popup(),
        K::Return | K::KP_Enter if !k.repeat => accept(a),
        _ => if let Some(Ask::Name(_, _, i) | Ask::File(_, i)) = &mut a.s.winrules.ask {
            i.key(k);
        },
    }
}
fn view(a: &mut App, ui: &mut Ui) {
    // While it fades out there is nothing to ask any more
    let Some(ask) = &a.s.winrules.ask else { return };
    let rule = matches!(ask, Ask::Rule(_));
    let h = 18. + 18. + 8. + if rule { 4. * 34. } else { 34. } + 8. + 28. + 18.;
    ui.resize(W + 2. * PAD, h + 2. * PAD);
    let b = r(PAD, PAD, W, h);
    ui.input_only(vec![b]);
    let th = ui.th;
    ui.c.shadow(b, 22., 22., 8., if th.light { 0.2 } else { 0.4 });
    ui.c.rect(b, 22., th.raised);
    ui.c.border(b, 22., 1., th.ink.a(0.15));
    let (x, w, mut y) = (b.x + 20., W - 40., b.y + 18.);
    let title = match ask {
        Ask::Rule(r) => format!("When {} opens", r.name),
        Ask::Name(..) => "Name this workspace".into(),
        Ask::File(p, _) => format!("Rename “{}”", crate::spotlight::split(p).1),
    };
    ui.text(r(x, y, w, 18.), &title, font(14.).bold(), Al::Left);
    y += 26.;
    match ask {
        Ask::Rule(q) => {
            let flips: [(&str, bool, fn(&mut Rule)); 4] = [
                ("Float above other windows", q.floating, |r| r.floating = !r.floating),
                ("Fill the screen", q.maximized, |r| r.maximized = !r.maximized),
                ("Hide while sharing the screen", q.hidden, |r| r.hidden = !r.hidden),
                ("See-through", q.opacity < 100, |r| r.opacity = if r.opacity < 100 { 100 } else { 90 }),
            ];
            for (label, on, flip) in flips {
                ui.text(r(x, y, w - 50., 34.), label, font(13.), Al::Left);
                ui.switch(x + w - 38., y + 6., on, move |a| {
                    if let Some(Ask::Rule(r)) = &mut a.s.winrules.ask {
                        flip(r);
                    }
                });
                y += 34.;
            }
        }
        Ask::Name(_, _, i) | Ask::File(_, i) => {
            ui.input(r(x, y, w, 34.), i, if matches!(ask, Ask::File(..)) { "Name" } else { "Leave empty for no name" }, ui.focused, |_| {});
            y += 34.;
        }
    }
    y += 8.;
    ui.button(r(x + w - 76., y, 76., 28.), "Save", true, true, accept);
    ui.button(r(x + w - 160., y, 76., 28.), "Cancel", false, true, |a| a.close_popup());
}
