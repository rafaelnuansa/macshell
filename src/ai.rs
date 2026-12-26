//! Limits of Claude, Copilot and OpenCode: two numbers in the bar and a panel. The scripts in
//! providers/ (MIT, by bernardopg) read the sign-ins those tools already keep.
use crate::{app::{App, Spec, output}, bar, battery::arc, gfx::*, ipc::Answer, ui::*};
use serde_json::Value;
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym};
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
    at: Instant,
}
#[derive(Default)]
pub struct State {
    providers: Vec<Provider>,
    updated: Option<Instant>,
    busy: u32,
    timer: Option<RegistrationToken>,
    /// Interval and services the timer runs with
    asked: Option<(u64, [bool; 3])>,
    /// Center of the bar item, per output
    at: HashMap<String, f32>,
}
pub const ORDER: [&str; 3] = ["Claude", "Copilot", "OpenCode"];
/// Rows about money, which can be hidden
const COSTS: [&str; 3] = ["Today", "This week", "This month"];
const NONE: &str = "Not available";

/// The timer starts with the first drawing of the bar item.
pub fn start(a: &mut App) {
    // It had a switch of its own before; now being in the bar is all there is.
    if !a.store.bool("ai", "show", true) {
        crate::bar::put(a, "ai", None);
        a.set("ai", "show", true.into());
    }
}
pub fn shown(a: &App) -> bool {
    crate::bar::items(a).iter().any(|i| i == "ai")
}
/// Refreshes now, and again when it is due; one timer at most
fn tick(a: &mut App) {
    let mut t = a.s.ai.timer.take();
    a.cancel(&mut t);
    if shown(a) {
        refresh(a);
        let ms = a.store.num("ai", "every", 5.).max(1.) as u64 * 60_000;
        a.s.ai.timer = Some(a.after(ms, |a| {
            a.s.ai.timer = None;
            tick(a);
        }));
    }
}
/// The settings changed: only another interval or service needs new numbers.
pub fn changed(a: &mut App) {
    let now = (a.store.num("ai", "every", 5.) as u64, ORDER.map(|n| is_on(a, n)));
    if a.s.ai.asked != Some(now) || a.s.ai.timer.is_none() {
        a.s.ai.asked = Some(now);
        tick(a);
    }
}
/// Services whose numbers the bar shows as well as the main one
fn is_favorite(a: &App, name: &str) -> bool {
    a.store.get("ai", "favorites").as_array().is_some_and(|l| l.iter().any(|n| n == name))
}
fn set_favorite(a: &mut App, name: &'static str, on: bool) {
    let l: Vec<&str> = ORDER.into_iter().filter(|n| if *n == name { on } else { is_favorite(a, n) }).collect();
    a.set("ai", "favorites", serde_json::json!(l));
    a.redraw("ai");
}
/// The app's own icon from the icon theme, or else the plain sparkle
fn logo(ui: &mut Ui, b: R, name: &str, c: Col) {
    let names: &[&str] = match name {
        "Claude" => &["claude", "claude-desktop", "com.anthropic.Claude"],
        "Copilot" => &["copilot", "github-copilot"],
        _ => &["ai.opencode.desktop", "opencode"],
    };
    if !names.iter().any(|n| ui.icon(b, n, 1.)) {
        ui.glyph(b, "auto_awesome", b.w, c);
    }
}
pub fn is_on(a: &App, name: &str) -> bool {
    !a.store.get("ai", "off").as_array().is_some_and(|l| l.iter().any(|n| n == name))
}
pub fn set_on(a: &mut App, name: &'static str, on: bool) {
    let l: Vec<&str> = ORDER.into_iter().filter(|n| if *n == name { !on } else { !is_on(a, n) }).collect();
    a.s.ai.providers.retain(|p| p.name != name);
    a.set("ai", "off", serde_json::json!(l));
}
/// One line for the settings
pub fn summary(a: &App, name: &str) -> String {
    match a.s.ai.providers.iter().find(|p| p.name == name).map(|p| &p.rows) {
        None => if is_on(a, name) { "Not checked yet".into() } else { String::new() },
        Some(Err(e)) => e.clone(),
        Some(Ok(l)) => l.iter().map(|r| format!("{} {}", r.title, r.percent.map_or(r.text.clone(), |p| format!("{}%", p.round())))).collect::<Vec<_>>().join(",  "),
    }
}
fn dir() -> PathBuf {
    if let Ok(d) = std::env::var("MACSHELL_DATA") {
        return PathBuf::from(d).join("providers");
    }
    let d = PathBuf::from(crate::sys::home()).join(".local/share/macshell/providers");
    if cfg!(debug_assertions) && !d.exists() { concat!(env!("CARGO_MANIFEST_DIR"), "/providers").into() } else { d }
}
pub fn refresh(a: &mut App) {
    if a.s.ai.busy > 0 {
        return;
    }
    for name in ORDER {
        if !is_on(a, name) {
            continue;
        }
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
            // A failed look does not wipe numbers that are at most an hour old.
            let keep = p.rows.is_err() && s.providers.iter().any(|o| o.name == p.name && o.rows.is_ok() && o.at.elapsed() < Duration::from_secs(3600));
            if !keep {
                s.providers.retain(|o| o.name != p.name);
                s.providers.push(p);
            }
            // Switched off meanwhile
            let off: Vec<&str> = ORDER.into_iter().filter(|n| !is_on(a, n)).collect();
            let s = &mut a.s.ai;
            s.providers.retain(|p| !off.contains(&p.name));
            s.providers.sort_by_key(|p| ORDER.iter().position(|o| *o == p.name));
            a.redraw("bar");
            a.redraw("ai");
            a.redraw("settings");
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
    // Someone with extra usage pays beyond the limits
    if get("EXTRA_USAGE_ENABLED") == "true" {
        rows.push(Limit { title: "Extra usage".into(), percent: Some(get("EXTRA_USAGE_UTIL").parse().unwrap_or(0.)), text: String::new(), resets: None });
    }
    if !rows.is_empty() {
        let tokens = get("WEEK_TOKENS").parse::<f64>().unwrap_or(0.);
        let tokens = if tokens >= 1e6 { format!("{:.1}M tokens", tokens / 1e6) } else { format!("{:.0}K tokens", tokens / 1e3) };
        for (title, text) in [(COSTS[0], format!("${}", get("TODAY_COST"))), (COSTS[1], format!("${}, {tokens}", get("WEEK_COST"))), (COSTS[2], format!("${}", get("MONTH_COST")))] {
            rows.push(Limit { title: title.into(), percent: None, text, resets: None });
        }
    }
    let why = match get("USAGE_ERROR_MESSAGE") {
        _ if text.is_empty() => NONE,
        "" => "Not signed in",
        e => e,
    };
    Provider { name: "Claude", plan: get("SUBSCRIPTION_TYPE").into(), rows: if rows.is_empty() { Err(why.into()) } else { Ok(rows) }, at: Instant::now() }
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
        at: Instant::now(),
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
fn count(used: f32, left: bool) -> String {
    format!("{}%", if left { (100. - used).max(0.) } else { used }.round())
}
fn tint(th: &Theme, percent: f32, plain: Col) -> Col {
    if percent >= 90. { th.red } else if percent >= 75. { Col::hex(0xff9f0a) } else { plain }
}

/// Draws itself in the bar, ending at `right`; returns where it starts.
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    if a.s.ai.timer.is_none() {
        a.after(0, changed);
    }
    let f = font(12.).medium();
    let (style, left) = (a.store.str("ai", "style", "numbers"), a.store.str("ai", "count", "used") == "left");
    let side = bar::side().is_some();
    let style = if side { "icon" } else { style };
    let main = a.store.str("ai", "main", "Claude");
    let list = &a.s.ai.providers;
    let limits = |p: &Provider| p.rows.iter().flatten().filter_map(|r| r.percent).take(2).collect::<Vec<f32>>();
    // The chosen one, or else the first that has limits; then the favorites
    let first = ORDER.into_iter().find(|n| *n == main && list.iter().any(|p| p.name == *n && !limits(p).is_empty()))
        .or_else(|| list.iter().find(|p| !limits(p).is_empty()).map(|p| p.name))
        .unwrap_or_else(|| ORDER.into_iter().find(|n| *n == main).unwrap_or(ORDER[0]));
    let rings = style == "rings";
    let groups: Vec<(&str, Vec<(String, f32, f32)>)> = std::iter::once(first).chain(ORDER.into_iter().filter(|n| *n != first && !side && is_favorite(a, n) && is_on(a, n))).map(|name| {
        let rows = if style == "icon" { None } else { list.iter().find(|p| p.name == name).map(limits) };
        let parts = rows.into_iter().flatten().map(|p| {
            let t = count(p, left);
            let w = if rings { 16. } else { ui.width(&t, f) };
            (t, p, w)
        }).collect();
        (name, parts)
    }).collect();
    let group = |g: &(&str, Vec<(String, f32, f32)>)| 15. + g.1.iter().map(|p| p.2 + 5.).sum::<f32>();
    let w = 14. + groups.iter().map(group).sum::<f32>() + 8. * (groups.len() - 1) as f32;
    let start = right - w;
    let (out, cx) = (ui.out.clone(), start + w / 2.);
    a.s.ai.at.insert(out.clone(), cx);
    crate::bar::button(ui, start, w, a.popup() == "ai", move |a, _| toggle(a, &out, cx));
    let ink = ui.th.ink;
    let mut x = start + 7.;
    for (name, parts) in groups {
        let worst = parts.iter().fold(0f32, |m, p| m.max(p.1));
        let c = if parts.is_empty() { ink } else { tint(&ui.th, worst, ink) };
        logo(ui, r(x, (bar::height() - 15.) / 2., 15., 15.), name, c);
        x += 20.;
        for (t, p, w) in parts {
            let c = tint(&ui.th, p, ink);
            if rings {
                let cy = bar::height() / 2.;
                if let Some(p) = arc(x + 8., cy, 6.5, 1.) { ui.c.stroke(&p, 2.4, c.a(0.25)) }
                if let Some(p) = arc(x + 8., cy, 6.5, (p / 100.).clamp(0.02, 1.)) { ui.c.stroke(&p, 2.4, c) }
            } else {
                ui.text(r(x, 0., w + 1., bar::height()), &t, f.color(c), Al::Left);
            }
            x += w + 5.;
        }
        x += 3.;
    }
    start
}

const W: f32 = 310.;
const PAD: f32 = 26.;
fn toggle(a: &mut App, out: &str, cx: f32) {
    if a.popup() == "ai" {
        return a.close_popup();
    }
    let x = (cx - W / 2.).min(a.out(out).w as f32 - W - 8.).max(8.);
    let (anchor, margin) = bar::hang(x, 6., PAD);
    let spec = Spec { size: ((W + 2. * PAD) as u32, 100), anchor, margin, fade: 110, ..Spec::layer("ai", out, panel).keys(key) };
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
    let (costs, left) = (a.store.bool("ai", "costs", true), a.store.str("ai", "count", "used") == "left");
    let favorites = ORDER.map(|n| is_favorite(a, n));
    let list = &a.s.ai.providers;
    let rows_of = |rows: &Vec<Limit>| -> Vec<usize> { (0..rows.len()).filter(|i| costs || !COSTS.contains(&rows[*i].title.as_str())).collect() };
    let small = font(11.).color(ui.th.dim());
    let note = font(12.).color(ui.th.dim());
    let heights: Vec<f32> = list.iter().map(|p| 22. + 17. + match &p.rows {
        Err(e) => 8. + ui.height(e, note, IN, 4),
        Ok(rows) => rows_of(rows).into_iter().map(|i| 8. + if rows[i].percent.is_some() { 26. } else { 16. }).sum(),
    }).collect();
    const HEAD: f32 = 30.;
    let h = HEAD + 24. + if list.is_empty() { 17. } else { heights.iter().sum::<f32>() + 10. * (list.len() - 1) as f32 };
    ui.resize(W + 2. * PAD, h + 2. * PAD);
    let b = r(PAD, PAD, W, h);
    ui.input_only(vec![b]);
    ui.panel(b, 24.);
    ui.text(r(b.x + 18., b.y + 12., 90., 22.), "AI Usage", font(14.).bold(), Al::Left);
    let when = if a.s.ai.busy > 0 { "Updating…".into() } else {
        a.s.ai.updated.map_or(String::new(), |t| match t.elapsed().as_secs() / 60 { 0 => "Just now".into(), m => format!("{m} min ago") })
    };
    ui.text(r(b.x + 100., b.y + 12., W - 178., 22.), &when, small, Al::Right);
    for (i, icon) in ["refresh", "settings"].into_iter().enumerate() {
        let k = r(b.right() - 70. + i as f32 * 28., b.y + 11., 24., 24.);
        let over = ui.click(k, move |a| if i == 0 {
            refresh(a);
            a.redraw("ai");
        } else {
            a.close_popup();
            crate::ipc::shell(a, &["settings", "open", "ai"]);
        });
        ui.c.rect(k, 7., ui.th.ink.a(if over { 0.12 } else { 0. }));
        ui.glyph(k, icon, 16., ui.th.ink.a(0.75));
    }
    if list.is_empty() {
        let text = if a.s.ai.busy > 0 { "Checking…" } else { "No service is switched on" };
        return ui.text(r(b.x, b.y + HEAD, b.w, b.h - HEAD), text, font(13.), Al::Center);
    }
    let mut y = b.y + 12. + HEAD;
    for (p, h) in list.iter().zip(heights) {
        let card = r(b.x + 12., y, W - 24., h);
        y += h + 10.;
        let (fill, edge) = (ui.th.card, ui.th.ink.a(0.07));
        ui.c.rect(card, 16., fill);
        ui.c.border(card, 16., 1., edge);
        let x = card.x + 13.;
        let mut y = card.y + 11.;
        logo(ui, r(x, y + 1., 15., 15.), p.name, ui.th.ink);
        ui.text(r(x + 21., y, IN - 21., 17.), p.name, font(13.).bold(), Al::Left);
        let plan: String = p.plan.chars().take(1).flat_map(char::to_uppercase).chain(p.plan.chars().skip(1)).collect();
        ui.text(r(x, y, IN - 24., 17.), &plan, small, Al::Right);
        // Favorite: shown in the bar too
        let (name, on) = (p.name, favorites[ORDER.iter().position(|n| *n == p.name).unwrap_or(0)]);
        let k = r(x + IN - 18., y - 1., 19., 19.);
        let over = ui.click(k, move |a| set_favorite(a, name, !on));
        let c = if on { Col::hex(0xffb300) } else { ui.th.ink.a(if over { 0.7 } else { 0.35 }) };
        if on { ui.glyph_filled(k, "star", 16., c) } else { ui.glyph(k, "star", 16., c) }
        y += 17. + 8.;
        let rows = match &p.rows {
            Ok(rows) => rows,
            Err(e) => {
                ui.para(x, y, IN, e, note, 4, Al::Left);
                continue;
            }
        };
        for l in rows_of(rows).into_iter().map(|i| &rows[i]) {
            ui.text(r(x, y, IN, 16.), &l.title, font(12.), Al::Left);
            let Some(p) = l.percent else {
                ui.text(r(x, y, IN, 16.), &l.text, small, Al::Right);
                y += 24.;
                continue;
            };
            let resets = l.resets.map_or(String::new(), |t| format!(", {}", until(t)));
            ui.text(r(x, y, IN, 16.), &format!("{} {}{resets}", count(p, left), if left { "left" } else { "used" }), small, Al::Right);
            let bar = r(x, y + 20., IN, 6.);
            let (back, c) = (ui.th.ink.a(0.15), tint(&ui.th, p, ui.th.primary));
            ui.c.rect(bar, 3., back);
            ui.c.rect(r(bar.x, bar.y, IN * p.clamp(0., 100.) / 100., 6.), 3., c);
            y += 34.;
        }
    }
}
