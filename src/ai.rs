//! Limits of Claude, Copilot and OpenCode: two numbers in the bar and a panel. The scripts in
//! providers/ (MIT, by bernardopg) read the sign-ins those tools already keep.
use crate::{app::{App, Spec, output}, bar, gfx::*, ipc::Answer, ui::*};
use serde_json::Value;
use smithay_client_toolkit::seat::keyboard::Keysym;
use std::{collections::HashMap, path::PathBuf, time::{Duration, Instant}};

struct Limit {
    title: String,
    /// None: only a text, without a limit
    percent: Option<f32>,
    text: String,
    resets: Option<i64>,
}
struct Provider {
    name: &'static str,
    plan: String,
    /// Or why there are none
    rows: Result<Vec<Limit>, String>,
}
#[derive(Default)]
pub struct State {
    providers: Vec<Provider>,
    updated: Option<Instant>,
    busy: u32,
    ticking: bool,
    /// Center of the bar item, per output
    at: HashMap<String, f32>,
}
const ORDER: [&str; 3] = ["Claude", "Copilot", "OpenCode"];
const NONE: &str = "Not available";

/// The timer starts with the first drawing of the bar item.
pub fn start(_: &mut App) {}
fn shown(a: &App) -> bool {
    a.store.bool("ai", "show", true) && crate::bar::items(a).iter().any(|i| i == "ai")
}
fn tick(a: &mut App) {
    a.s.ai.ticking = shown(a);
    if a.s.ai.ticking {
        refresh(a);
        a.after(300_000, tick);
    }
}
fn dir() -> PathBuf {
    if let Ok(d) = std::env::var("MACSHELL_DATA") {
        return PathBuf::from(d).join("providers");
    }
    let d = PathBuf::from(crate::sys::home()).join(".local/share/macshell/providers");
    if cfg!(debug_assertions) && !d.exists() { concat!(env!("CARGO_MANIFEST_DIR"), "/providers").into() } else { d }
}
fn refresh(a: &mut App) {
    if a.s.ai.busy > 0 {
        return;
    }
    for name in ORDER {
        a.s.ai.busy += 1;
        let script = dir().join(format!("get-{}-usage", name.to_lowercase()));
        a.bg(move || {
            // Kills what the script started as well, e.g. a `gh` that waits for the keyring.
            let (text, _) = output(&["timeout", "-k", "5", "60", &script.to_string_lossy()]);
            if name == "Claude" { claude(&text) } else { json(name, &text) }
        }, |a, p| {
            let s = &mut a.s.ai;
            s.busy -= 1;
            s.updated = Some(Instant::now());
            s.providers.retain(|o| o.name != p.name);
            s.providers.push(p);
            s.providers.sort_by_key(|p| ORDER.iter().position(|o| *o == p.name));
            a.redraw("bar");
            a.redraw("ai");
        });
    }
}

/// KEY=value lines
fn claude(text: &str) -> Provider {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).unwrap_or("");
    let mut rows = vec![];
    let mut add = |title: String, key: &str| {
        let resets = get(&format!("{key}_RESET"));
        rows.push(Limit { title, percent: Some(get(&format!("{key}_UTIL")).parse().unwrap_or(0.)), text: String::new(), resets: seconds(resets) });
    };
    if !get("FIVE_HOUR_RESET").is_empty() {
        add("Session".into(), "FIVE_HOUR");
    }
    if !get("SEVEN_DAY_RESET").is_empty() {
        add("Week".into(), "SEVEN_DAY");
    }
    if get("SCOPED_LIMIT_ACTIVE") == "true" {
        add(format!("Week, {}", get("SCOPED_LIMIT_MODEL")), "SCOPED_LIMIT");
    }
    let why = match get("USAGE_ERROR_MESSAGE") {
        _ if text.is_empty() => NONE,
        "" => "Not signed in",
        e => e,
    };
    Provider { name: "Claude", plan: get("SUBSCRIPTION_TYPE").into(), rows: if rows.is_empty() { Err(why.into()) } else { Ok(rows) } }
}
fn json(name: &'static str, text: &str) -> Provider {
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    let u = &v["usage"];
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let rows: Vec<Limit> = ["primary", "secondary", "tertiary"].iter().map(|k| &u[k]).filter(|r| r.is_object()).map(|r| Limit {
        title: s(&r["resetDescription"]).split(" · ").next().unwrap().into(),
        percent: if r["hasLimit"] == false { None } else { Some(r["usedPercent"].as_f64().unwrap_or(0.) as f32) },
        text: s(&r["displayValue"]),
        resets: seconds(&s(&r["resetsAt"])),
    }).collect();
    Provider {
        name,
        plan: s(&u["accountEmail"]).split(" · ").nth(1).unwrap_or("").into(),
        rows: if rows.is_empty() { Err(v["error"]["message"].as_str().unwrap_or(NONE).into()) } else { Ok(rows) },
    }
}
/// Unix time of "2026-12-31T09:30:00.5+02:00"; the time and the zone may be missing
fn seconds(t: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| t.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    // Days since 1970, with years that start in March
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 719_469;
    let zone = t.get(19..).and_then(|z| {
        let i = z.find(['+', '-'])?;
        let v = z.get(i + 1..i + 3)?.parse::<i64>().ok()? * 3600 + z.get(i + 4..i + 6)?.parse::<i64>().ok()? * 60;
        Some(if z[i..].starts_with('-') { -v } else { v })
    });
    Some(days * 86400 + n(11..13).unwrap_or(0) * 3600 + n(14..16).unwrap_or(0) * 60 + n(17..19).unwrap_or(0) - zone.unwrap_or(0))
}
fn until(t: i64) -> String {
    let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64);
    let m = (t - now + 30).div_euclid(60);
    match (m / 60, m) {
        (_, ..=0) => "resets now".into(),
        (h @ 24.., _) => format!("resets in {}d {}h", h / 24, h % 24),
        (0, m) => format!("resets in {m}m"),
        (h, m) => format!("resets in {h}h {}m", m % 60),
    }
}
fn tint(th: &Theme, percent: f32, plain: Col) -> Col {
    if percent >= 90. { th.red } else if percent >= 75. { Col::hex(0xff9f0a) } else { plain }
}

/// Draws itself in the bar, ending at `right`; returns where it starts.
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    if !a.store.bool("ai", "show", true) {
        return right;
    }
    if !a.s.ai.ticking {
        a.s.ai.ticking = true;
        a.after(0, tick);
    }
    let f = font(12.).medium();
    let rows = a.s.ai.providers.iter().find(|p| p.name == "Claude").and_then(|p| p.rows.as_ref().ok());
    let parts: Vec<(String, f32)> = rows.into_iter().flatten().take(2).map(|r| {
        let p = r.percent.unwrap_or(0.);
        (format!("{}%", p.round()), p)
    }).collect();
    let widths: Vec<f32> = parts.iter().map(|p| ui.width(&p.0, f)).collect();
    let w = 14. + 15. + widths.iter().map(|w| w + 5.).sum::<f32>();
    let left = right - w;
    let (out, cx) = (ui.out.clone(), left + w / 2.);
    a.s.ai.at.insert(out.clone(), cx);
    crate::bar::button(ui, left, w, a.popup() == "ai", move |a, _| toggle(a, &out, cx));
    let ink = ui.th.ink;
    ui.glyph(r(left + 7., 0., 15., bar::height()), "auto_awesome", 15., ink);
    let mut x = left + 27.;
    for ((t, p), w) in parts.iter().zip(widths) {
        let c = tint(&ui.th, *p, ink);
        ui.text(r(x, 0., w + 1., bar::height()), t, f.color(c), Al::Left);
        x += w + 5.;
    }
    left
}

const W: f32 = 310.;
const PAD: f32 = 26.;
fn toggle(a: &mut App, out: &str, cx: f32) {
    if a.popup() == "ai" {
        return a.close_popup();
    }
    let x = (cx - W / 2.).min(a.out(out).w as f32 - W - 8.).max(8.) - PAD;
    let spec = Spec { size: ((W + 2. * PAD) as u32, 100), margin: ((bar::height() + 6. - PAD) as i32, 0, 0, x as i32), fade: 110, ..Spec::layer("ai", out, panel).keys(key) };
    a.open_popup(spec, 0., Some(|a| a.redraw("bar")));
    a.redraw("bar");
    if a.s.ai.updated.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
        refresh(a);
    }
}
fn key(a: &mut App, _: u32, k: &Key) {
    if k.sym == Keysym::Escape {
        a.close_popup();
    }
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    if args != ["toggle"] {
        return None;
    }
    let out = a.focused_output();
    let cx = a.s.ai.at.get(&out).copied().unwrap_or(0.);
    toggle(a, &out, cx);
    Some(String::new())
}

fn panel(a: &mut App, ui: &mut Ui) {
    const IN: f32 = W - 24. - 26.;
    let list = &a.s.ai.providers;
    let small = font(11.).color(ui.th.dim());
    let note = font(12.).color(ui.th.dim());
    let heights: Vec<f32> = list.iter().map(|p| 22. + 17. + match &p.rows {
        Err(e) => 8. + ui.height(e, note, IN, 4),
        Ok(rows) => rows.iter().map(|r| 8. + if r.percent.is_some() { 26. } else { 16. }).sum(),
    }).collect();
    let h = 24. + if list.is_empty() { 17. } else { heights.iter().sum::<f32>() + 10. * (list.len() - 1) as f32 };
    ui.resize(W + 2. * PAD, h + 2. * PAD);
    let b = r(PAD, PAD, W, h);
    ui.input_only(vec![b]);
    ui.panel(b, 24.);
    if list.is_empty() {
        return ui.text(b, "Checking…", font(13.), Al::Center);
    }
    let mut y = b.y + 12.;
    for (p, h) in list.iter().zip(heights) {
        let card = r(b.x + 12., y, W - 24., h);
        y += h + 10.;
        let (fill, edge) = (ui.th.card, ui.th.ink.a(0.07));
        ui.c.rect(card, 16., fill);
        ui.c.border(card, 16., 1., edge);
        let x = card.x + 13.;
        let mut y = card.y + 11.;
        ui.text(r(x, y, IN, 17.), p.name, font(13.).bold(), Al::Left);
        let plan: String = p.plan.chars().take(1).flat_map(char::to_uppercase).chain(p.plan.chars().skip(1)).collect();
        ui.text(r(x, y, IN, 17.), &plan, small, Al::Right);
        y += 17. + 8.;
        let rows = match &p.rows {
            Ok(rows) => rows,
            Err(e) => {
                ui.para(x, y, IN, e, note, 4, Al::Left);
                continue;
            }
        };
        for l in rows {
            ui.text(r(x, y, IN, 16.), &l.title, font(12.), Al::Left);
            let Some(p) = l.percent else {
                ui.text(r(x, y, IN, 16.), &l.text, small, Al::Right);
                y += 24.;
                continue;
            };
            let resets = l.resets.map_or(String::new(), |t| format!(", {}", until(t)));
            ui.text(r(x, y, IN, 16.), &format!("{}%{resets}", p.round()), small, Al::Right);
            let bar = r(x, y + 20., IN, 6.);
            let (back, c) = (ui.th.ink.a(0.15), tint(&ui.th, p, ui.th.primary));
            ui.c.rect(bar, 3., back);
            ui.c.rect(r(bar.x, bar.y, IN * p.clamp(0., 100.) / 100., 6.), 3., c);
            y += 34.;
        }
    }
}
