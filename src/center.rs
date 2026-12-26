//! The notification center: history per app, a calendar and the weather
use crate::{app::{App, Spec, output}, bar, gfx::*, media, ipc::Answer, notify::{self, Data}, ui::*, weather};
use serde_json::Value;
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, seat::keyboard::Keysym as K, shell::wlr_layer::Anchor};
use std::{collections::{HashMap, HashSet}, rc::Rc};

const W: f32 = 620.; // with the shade
const COLUMN: f32 = 360.;

struct Event {
    title: String,
    time: Option<(i64, i64)>, // none: all day
}
#[derive(Default)]
pub struct State {
    win: u32,
    shift: Option<Tween>, // 0 in, 1 out
    scroll: f32,
    height: f32, // of everything
    unfolded: HashSet<String>,
    grown: u64, // the entry under the pointer, shown in full
    timer: Option<RegistrationToken>,
    month: (i64, i64),
    selected: i64, // days since 1970, as all dates here
    /// First day of the week, and whether khal is set up; unknown before the first use
    locale: Option<(i64, bool)>,
    events: HashMap<i64, Vec<Event>>,
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["toggle"] => if a.popup() == "notifications" { a.close_popup() } else { open(a) },
        ["close"] => if a.popup() == "notifications" { a.close_popup() },
        ["focus"] => {
            let on = !notify::focus(a);
            notify::set_focus(a, on);
        }
        _ => return None,
    }
    Some(String::new())
}

fn open(a: &mut App) {
    let spec = Spec { anchor: Anchor::TOP | Anchor::RIGHT | Anchor::BOTTOM, size: (W as u32, 0), zone: 0, fade: 220, ..Spec::layer("notifications", "", view).keys(key) };
    let win = a.open_popup(spec, 0., Some(|a| {
        a.s.center.shift = Some(Tween::new(0., 1., 220, Ease::In));
        let mut t = a.s.center.timer.take();
        a.cancel(&mut t);
        a.redraw("bar");
    }));
    let c = &mut a.s.center;
    (c.win, c.shift, c.scroll, c.grown) = (win, Some(Tween::new(1., 0., 320, Ease::Out)), 0., 0);
    c.unfolded.clear();
    notify::hide_banners(a);
    if wants_art(a) {
        media::want_art(a);
    }
    tick(a);
    if a.s.center.locale.is_none() {
        a.bg(locale, |a, l| {
            a.s.center.locale = Some(l);
            go(a, 0);
        });
    }
    go(a, 0);
    a.redraw("bar");
}
/// Each minute while it is open: the ages, and the weather when it is old or failed
fn tick(a: &mut App) {
    weather::shown(a);
    a.redraw("notifications");
    a.s.center.timer = Some(a.after(60_000, tick));
}
fn key(a: &mut App, _: u32, k: &Key) {
    if k.sym == K::Escape {
        a.close_popup();
    }
}
fn scroll(a: &mut App, win: u32, dy: f32) {
    let h = a.win(win).map_or(0., |w| w.h as f32);
    let c = &mut a.s.center;
    c.scroll = (c.scroll + dy).min(c.height - h).max(0.);
    a.redraw_win(win);
}

fn view(a: &mut App, ui: &mut Ui) {
    let shift = a.s.center.shift.map_or(0., |t| ui.tween(&t));
    shade(ui, 1. - shift);
    let win = ui.win;
    ui.press(ui.all(), |a, _| a.close_popup());
    ui.list(ui.all(), move |a, dy| scroll(a, win, dy));

    let mut groups: Vec<(String, Vec<Rc<Data>>)> = vec![];
    for n in a.s.notify.notes.iter().filter(|n| n.kept) {
        let key = n.data.group();
        match groups.iter_mut().find(|g| g.0 == key) {
            Some(g) => g.1.push(n.data.clone()),
            None => groups.push((key, vec![n.data.clone()])),
        }
    }
    let x = W - 12. - COLUMN + shift * 384.;
    let mut y = 12. - a.s.center.scroll;
    let head = if groups.is_empty() { "No Notifications" } else { "Notification Center" };
    ui.text(r(x + 4., y, 240., 26.), head, font(15.).bold().color(Col::WHITE), Al::Left);
    if !groups.is_empty() {
        chip(ui, x + COLUMN, y + 13., 24., "Clear All", notify::clear);
    }
    y += 36.;
    let cards = |a: &mut App, ui: &mut Ui, mut y: f32| {
        let player = a.store.str("calendar", "player", "off").to_string();
        if player != "off" && media::active(a).is_some() {
            let b = r(x, y, COLUMN, if player == "art" { 118. } else { 64. });
            notify::tile(ui, b, false);
            crate::control::player(a, ui, b, player == "art");
            y = b.bottom() + 10.;
        }
        if a.store.bool("calendar", "show", true) {
            y = calendar(a, ui, x, y) + 10.;
        }
        if a.store.bool("calendar", "weather", true) { weather_card(a, ui, x, y) + 10. } else { y }
    };
    let above = a.store.str("calendar", "place", "below") == "above";
    if above {
        y = cards(a, ui, y);
    }
    for (key, items) in groups {
        y = stack(a, ui, x, y, key, items) + 10.;
    }
    if !above {
        y = cards(a, ui, y);
    }
    y -= 10.;

    let c = &mut a.s.center;
    c.height = y + c.scroll + 12.;
    let max = (c.height - ui.h).max(0.);
    if c.scroll > max {
        c.scroll = max;
        ui.again();
    }
}
/// Keeps the cards readable over busy windows
fn shade(ui: &mut Ui, k: f32) {
    let (mid, end) = if ui.th.light { (0.18, 0.25) } else { (0.5, 0.62) };
    let w = ui.c.px.width() as usize;
    let row: Vec<u8> = (0..w).flat_map(|x| {
        let t = x as f32 / w as f32;
        let v = if t < 0.55 { mid * t / 0.55 } else { mid + (end - mid) * (t - 0.55) / 0.45 };
        [0, 0, 0, (v * k * 255.) as u8]
    }).collect();
    ui.c.px.data_mut().chunks_exact_mut(w * 4).for_each(|l| l.copy_from_slice(&row));
}
/// A small button on the shade, right aligned; returns its left edge
fn chip(ui: &mut Ui, right: f32, cy: f32, h: f32, label: &str, f: impl Fn(&mut App) + 'static) -> f32 {
    let fo = font(h / 2.).color(Col::WHITE);
    let w = ui.width(label, fo) + h - 3.;
    let b = r(right - w, cy - h / 2., w, h);
    let over = ui.click(b, f);
    ui.c.rect(b, h / 2., Col::hex(if over { 0x5a5a60 } else { 0x3a3a3f }));
    ui.text(b, label, fo, Al::Center);
    b.x
}

// ---- history
/// Past notifications of one app: a pile until clicked. Returns where it ends.
fn stack(a: &mut App, ui: &mut Ui, x: f32, mut y: f32, key: String, items: Vec<Rc<Data>>) -> f32 {
    let many = items.len() > 1;
    let open = many && a.s.center.unfolded.contains(&key);
    if !open {
        let uids: Vec<u64> = items.iter().map(|i| i.uid).collect();
        let below = many.then_some(items.len() - 1).unwrap_or(0);
        return entry(a, ui, x, y, &items[0], below, move |a| {
            for u in &uids {
                notify::finish(a, *u, notify::DISMISSED, false);
            }
        }, move |a, uid| if many {
            a.s.center.unfolded.insert(key.clone());
            a.redraw("notifications");
        } else {
            a.close_popup();
            notify::activate(a, uid, true);
        });
    }
    ui.text(r(x + 4., y, 180., 24.), &items[0].app, font(13.).bold().color(Col::WHITE), Al::Left);
    let uids: Vec<u64> = items.iter().map(|i| i.uid).collect();
    let left = chip(ui, x + COLUMN, y + 12., 22., "Clear", move |a| {
        for u in &uids {
            notify::finish(a, *u, notify::DISMISSED, false);
        }
    });
    chip(ui, left - 6., y + 12., 22., "Show less", move |a| {
        a.s.center.unfolded.remove(&key);
        a.redraw("notifications");
    });
    y += 32.;
    for d in items.iter().take(30) {
        let uid = d.uid;
        y = entry(a, ui, x, y, d, 0, move |a| notify::finish(a, uid, notify::DISMISSED, false), |a, uid| {
            a.close_popup();
            notify::activate(a, uid, true);
        }) + 8.;
    }
    y - 8.
}
fn entry(a: &mut App, ui: &mut Ui, x: f32, y: f32, d: &Rc<Data>, below: usize, close: impl Fn(&mut App) + 'static, tap: impl Fn(&mut App, u64) + 'static) -> f32 {
    let th = ui.th;
    let own = ui.g.icons.get(&d.icon, (36. * ui.c.s).round() as u32, th.light).is_some();
    let picture = d.picture.as_ref().filter(|_| own);
    let w = COLUMN - 59. - 14. - if picture.is_some() { 46. } else { 0. };
    let uid = d.uid;
    let more = if below > 0 { 17. } else { 0. };
    let size = |h: f32| (h + 17. + 1. + more + 22.).max(62.);
    let mut words = notify::words(ui, &d.body, w, 2);
    let mut b = r(x, y, COLUMN, size(words.h));
    let end = |b: R| b.bottom() + if below > 0 { 8. } else { 0. };
    if end(b) < 0. || b.y > ui.h {
        return end(b);
    }
    // Shown in full while the pointer is on it; its close button hangs over the corner.
    let corner = |b: R| r(b.x - 9., b.y - 8., b.w + 9., b.h + 8.);
    if below == 0 && a.s.center.grown == uid {
        words = notify::words(ui, &d.body, w, 8);
        b.h = size(words.h);
    }
    let over = ui.hover(corner(b)) && (ui.hover(b) || a.s.center.grown == uid);
    if over != (a.s.center.grown == uid) {
        a.s.center.grown = if over { uid } else { 0 };
        ui.again();
    }
    if below > 0 {
        notify::tile(ui, r(b.x + 12., b.bottom() - 40., b.w - 24., 48.), true);
    }
    notify::tile(ui, b, false);
    ui.click(b, move |a| tap(a, uid));
    notify::badge(ui, d, r(b.x + 12., b.cy() - 18., 36., 36.), 1.);
    if let Some(p) = picture {
        ui.c.image(p, r(b.right() - 14. - 36., b.cy() - 18., 36., 36.), 7., 1.);
    }
    let (tx, mut ty) = (b.x + 59., b.cy() - (17. + if words.h > 0. { 1. + words.h } else { 0. } + more) / 2.);
    let dim = font(11.).color(th.ink.a(0.55));
    let when = ago(d.time);
    let ww = ui.width(&when, dim) + 1.;
    ui.text(r(tx, ty, w - ww - 8., 17.), if d.title.is_empty() { &d.app } else { &d.title }, font(13.).bold(), Al::Left);
    ui.text(r(tx + w - ww, ty, ww, 17.), &when, dim, Al::Right);
    ty += 18.;
    words.draw(ui, tx, ty, 1.);
    if below > 0 {
        ui.text(r(tx, ty + words.h + 2., w, 14.), &format!("{below} more from {}", d.app), dim, Al::Left);
    }
    if over {
        notify::cross(ui, b, close);
    }
    end(b)
}
fn ago(ms: i64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let minutes = (now - ms / 1000) / 60;
    match (minutes, date(None) - date(Some(ms / 1000))) {
        (..1, _) => "now".into(),
        (..60, _) => format!("{minutes}m ago"),
        (_, 0) => format!("{}h ago", minutes / 60),
        (_, 1) => "Yesterday".into(),
        _ => bar::time("%b %-d", Some(ms / 1000)),
    }
}

// ---- dates: days since 1970
pub const WEEK: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
pub fn day_number(y: i64, m: i64, d: i64) -> i64 {
    // Years that start in March have the leap day at the end.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d - 1 - 719_468
}
/// First day of the week, as `weekday` counts
pub fn week_start(a: &App) -> i64 {
    a.s.center.locale.map_or(0, |l| l.0)
}
/// 0 is Sunday
pub fn weekday(day: i64) -> i64 {
    (day + 4).rem_euclid(7)
}
/// The local date, of now or of a time
fn date(at: Option<i64>) -> i64 {
    let v: Vec<i64> = bar::time("%Y %m %d", at).split(' ').filter_map(|n| n.parse().ok()).collect();
    day_number(v[0], v[1], v[2])
}
fn after((y, m): (i64, i64), n: i64) -> (i64, i64) {
    let k = y * 12 + m - 1 + n;
    (k.div_euclid(12), k.rem_euclid(12) + 1)
}
/// First day on the grid, first of the month, first of the next one
fn span(a: &App) -> (i64, i64, i64) {
    let (m, n) = (a.s.center.month, after(a.s.center.month, 1));
    let first = day_number(m.0, m.1, 1);
    let start = a.s.center.locale.map_or(0, |l| l.0);
    (first - (weekday(first) - start).rem_euclid(7), first, day_number(n.0, n.1, 1))
}

// ---- calendar
pub const STYLES: [(&str, &str); 3] = [("month", "Month"), ("big", "Large date"), ("week", "Week")];
fn style(a: &App) -> &'static str {
    let own = a.store.str("calendar", "style", "theme");
    STYLES.iter().find(|s| s.0 == own).map_or(if matches!(a.theme.style, "android17" | "material") { "big" } else { "month" }, |s| s.0)
}
pub fn wants_art(a: &App) -> bool {
    a.popup() == "notifications" && a.store.str("calendar", "player", "off") != "off"
}
/// Week of the year, by its Thursday as ISO 8601 has it
fn week_number(day: i64, year: i64) -> i64 {
    let thursday = day - (weekday(day) + 6) % 7 + 3;
    let start = [year + 1, year, year - 1].map(|y| day_number(y, 1, 1)).into_iter().find(|s| *s <= thursday).unwrap_or(thursday);
    (thursday - start) / 7 + 1
}
/// The week view: a week further, into the next month when it is there
fn turn_week(a: &mut App, step: i64) {
    if step == 0 {
        return go(a, 0);
    }
    a.s.center.selected += step * 7;
    let ((_, first, next), sel) = (span(a), a.s.center.selected);
    if sel < first { go(a, -1) } else if sel >= next { go(a, 1) }
    a.redraw("notifications");
}
/// Other months; 0 is today
fn go(a: &mut App, step: i64) {
    if step == 0 {
        let v: Vec<i64> = bar::time("%Y %m", None).split(' ').filter_map(|n| n.parse().ok()).collect();
        a.s.center.month = (v[0], v[1]);
        a.s.center.selected = date(None);
    } else {
        a.s.center.month = after(a.s.center.month, step);
    }
    a.redraw("notifications");
    if a.s.center.locale.is_some_and(|l| l.1) {
        let (first, month) = (span(a).0, a.s.center.month);
        a.bg(move || events(first, first + 41), move |a, e| if a.s.center.month == month {
            a.s.center.events = e;
            a.redraw("notifications");
        });
    }
}
fn calendar(a: &mut App, ui: &mut Ui, x: f32, y: f32) -> f32 {
    let th = ui.th;
    let (mut grid, first, next) = span(a);
    let mut rows = (next - grid + 6) / 7;
    let sel = a.s.center.selected;
    let style = style(a);
    if style == "week" {
        (grid, rows) = (sel - (weekday(sel) - week_start(a)).rem_euclid(7), 1);
    }
    let big = if style == "big" { 72. } else { 0. };
    let numbers = if a.store.bool("calendar", "numbers", false) { 26. } else { 0. };
    let today_look = a.store.str("calendar", "today", "circle").to_string();
    let shown = a.s.center.events.get(&sel).map_or(0, |e| e.len().min(5)) as f32;
    let b = r(x, y, COLUMN, big + 26. + 24. + 6. + 20. + rows as f32 * 32. + shown * 40.);
    if b.y > ui.h {
        return b.bottom();
    }
    notify::tile(ui, b, false);
    ui.on(b, |_, _| {});
    let (l, w) = (b.x + 14., b.w - 28.);
    let mut top = b.y + 13.;
    let (year, month) = a.s.center.month;
    if big > 0. {
        // The day that is chosen, in large
        let d = if sel >= first && sel < next { sel } else { first };
        ui.c.rect(r(b.x + 8., b.y + 8., b.w - 16., 70.), 14., th.primary.a(0.16));
        ui.text(r(l + 8., b.y + 8., 80., 70.), &(d - first + 1).to_string(), font(46.).bold().color(th.primary), Al::Left);
        let name = bar::time("%A", Some(d * 86_400 + 43_200));
        ui.text(r(l + 78., b.y + 22., w - 80., 22.), &name, font(16.).semi(), Al::Left);
        let n = a.s.center.events.get(&d).map_or(0, |e| e.len());
        let note = if n > 0 { format!("{n} event{}", if n == 1 { "" } else { "s" }) } else { format!("Week {}", week_number(d, year)) };
        ui.text(r(l + 78., b.y + 44., w - 80., 17.), &note, font(12.).color(th.dim()), Al::Left);
        top += big;
    }
    ui.text(r(l + 4., top, 200., 24.), &format!("{} {year}", MONTHS[month as usize - 1]), font(15.).bold().color(th.primary), Al::Left);
    for (i, (icon, step)) in [("chevron_left", -1), ("today", 0), ("chevron_right", 1)].into_iter().enumerate() {
        let q = r(l + w - 84. + 28. * i as f32, top, 28., 24.);
        let over = ui.click(q, move |a| if style == "week" { turn_week(a, step) } else { go(a, step) });
        ui.glyph(q, icon, if step == 0 { 16. } else { 20. }, th.ink.a(if over { 1. } else { 0.6 }));
    }
    top += 30.;
    let (cell, today) = ((w - numbers) / 7., date(None));
    let l0 = l;
    let l = l + numbers;
    for i in 0..7 {
        ui.text(r(l + cell * i as f32, top, cell, 20.), &WEEK[weekday(grid + i) as usize][..1], font(11.).bold().color(th.ink.a(0.55)), Al::Center);
    }
    top += 20.;
    for i in (0..rows).filter(|_| numbers > 0.) {
        ui.text(r(l0, top + i as f32 * 32., 22., 32.), &week_number(grid + i * 7 + 3, year).to_string(), font(10.5).color(th.ink.a(0.4)), Al::Center);
    }
    for i in 0..rows * 7 {
        let d = grid + i;
        let q = r(l + cell * (i % 7) as f32, top + (i / 7) as f32 * 32., cell, 32.);
        let over = ui.click(q, move |a| {
            a.s.center.selected = d;
            a.redraw("notifications");
        });
        let inside = d >= first && d < next;
        let number = if inside { d - first + 1 } else if d < first {
            let p = after((year, month), -1);
            d - day_number(p.0, p.1, 1) + 1
        } else { d - next + 1 };
        let now = d == today;
        if now || d == sel || over {
            let m = q.mid(28., 28.);
            let round = if today_look == "square" { 7. } else { 14. };
            if now && today_look == "ring" { ui.c.border(m, 14., 2., th.primary) } else { ui.c.rect(m, round, if now { th.primary } else { th.ink.a(0.14) }) }
        }
        let k = if !inside { 0.25 } else if weekday(d) % 6 == 0 && !now { 0.6 } else { 1. };
        let on = now && today_look != "ring";
        let c = if on { th.on } else { th.ink }.a(k);
        ui.text(q, &number.to_string(), if now { font(13.).bold() } else { font(13.) }.color(c), Al::Center);
        if a.s.center.events.contains_key(&d) {
            ui.c.rect(r(q.cx() - 2., q.y + 25., 4., 4.), 2., if on { th.on } else { th.primary });
        }
    }
    top += rows as f32 * 32. + 6.;
    let l = l0;
    let h24 = a.store.bool("clock", "hours24", true);
    for e in a.s.center.events.get(&sel).into_iter().flatten().take(5) {
        ui.c.rect(r(l + 4., top + 3., 3., 28.), 1.5, th.primary);
        ui.text(r(l + 15., top + 1., w - 15., 16.), &e.title, font(12.).medium(), Al::Left);
        let time = match e.time {
            None => "All day".into(),
            Some((h, m)) if h24 => format!("{h:02}:{m:02}"),
            Some((h, m)) => format!("{}:{m:02} {}", (h + 11) % 12 + 1, if h < 12 { "AM" } else { "PM" }),
        };
        ui.text(r(l + 15., top + 17., w - 15., 15.), &time, font(11.).color(th.ink.a(0.55)), Al::Left);
        top += 40.;
    }
    b.bottom()
}
/// First day of the week, and whether khal has been set up
fn locale() -> (i64, bool) {
    let v: Vec<i64> = output(&["locale", "first_weekday", "week-1stday"]).0.lines().filter_map(|l| l.parse().ok()).collect();
    let first = match v[..] {
        [n, base] => (weekday(day_number(base / 10000, base / 100 % 100, base % 100)) + n - 1).rem_euclid(7),
        _ => 0,
    };
    let dir = std::env::var("XDG_CONFIG_HOME").unwrap_or(crate::sys::home() + "/.config");
    (first, std::path::Path::new(&dir).join("khal/config").exists() && crate::apps::on_path("khal"))
}
fn numbers(s: &str) -> Vec<i64> {
    s.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
}
fn events(from: i64, to: i64) -> HashMap<i64, Vec<Event>> {
    let mut found: HashMap<i64, Vec<Event>> = HashMap::new();
    // khal writes dates as its config says; its sample, 2013-12-21 21:45, tells the order.
    let (formats, _) = output(&["khal", "printformats"]);
    let sample = numbers(formats.lines().find_map(|l| l.strip_prefix("longdatetimeformat:")).unwrap_or(""));
    let at = |v: i64, nth: usize| sample.iter().enumerate().filter(|x| *x.1 == v).nth(nth).map(|x| x.0);
    let (Some(y), Some(m), Some(d), Some(min)) = (at(2013, 0), at(12, 0), at(21, 0), at(45, 0)) else { return found };
    let Some(h) = at(21, 1).or(at(9, 0)) else { return found };
    let arg = |d: i64| {
        let t = std::process::Command::new("date").args(["-u", "-d", &format!("@{}", d * 86400), &format!("+{}", formats.lines().find_map(|l| l.strip_prefix("longdateformat:")).map(|s| pattern(s.trim())).unwrap_or_default())]).output();
        t.map_or(String::new(), |o| String::from_utf8_lossy(&o.stdout).trim().into())
    };
    let (text, _) = output(&["khal", "list", "--json", "title", "--json", "start-long-full", "--json", "all-day", "--day-format", "", &arg(from), &arg(to)]);
    for e in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).flat_map(|v| v.as_array().cloned().unwrap_or_default()) {
        let start = e["start-long-full"].as_str().unwrap_or("");
        let n = numbers(start);
        let day_only = e["all-day"] == "True";
        if n.len() <= y.max(m).max(d) || !day_only && n.len() <= h.max(min) {
            continue;
        }
        let pm = start.to_lowercase().contains("pm") && !day_only;
        let time = (!day_only).then(|| (n[h] % if at(9, 0).is_some() { 12 } else { 24 } + if pm { 12 } else { 0 }, n[min]));
        let (l, title) = (found.entry(day_number(n[y], n[m], n[d])).or_default(), e["title"].as_str().unwrap_or("").to_string());
        // Longer events come once per day.
        if !l.iter().any(|o| o.title == title && o.time == time) {
            l.push(Event { title, time });
        }
    }
    found
}
/// The format behind khal's sample date
fn pattern(sample: &str) -> String {
    sample.replace("2013", "%Y").replace("21", "%d").replace("12", "%m")
}

pub fn weather_card(a: &mut App, ui: &mut Ui, x: f32, y: f32) -> f32 {
    let Some(n) = &a.s.weather.now else { return y - 10. };
    let b = r(x, y, COLUMN, 150.);
    let (top, bottom) = if n.day { (0x3f86d6, 0x79b4ea) } else { (0x1b2444, 0x3b4a78) };
    ui.c.gradient(b, 18., Col::hex(top), Col::hex(bottom));
    let white = Col::WHITE;
    ui.text(r(x + 16., y + 11., 200., 19.), &n.city, font(14.).bold().color(white), Al::Left);
    ui.text(r(x + 16., y + 29., 160., 44.), &weather::degrees(a, n.temp), font(34.).w(300).color(white), Al::Left);
    ui.glyph_filled(r(b.right() - 42., y + 12., 26., 26.), weather::icon(n.code, n.day), 26., white);
    ui.text(r(b.right() - 176., y + 40., 160., 16.), weather::condition(n.code), font(12.).color(white.a(0.9)), Al::Right);
    let w = (b.w - 20.) / n.forecast.len().max(1) as f32;
    for (i, d) in n.forecast.iter().enumerate() {
        let c = r(x + 10. + w * i as f32, y + 82., w, 14.);
        ui.text(c, if i == 0 { "Today" } else { &d.name }, font(11.).color(white.a(0.8)), Al::Center);
        ui.glyph_filled(r(c.x, c.y + 16., w, 18.), weather::icon(d.code, true), 18., white);
        ui.text(r(c.x, c.y + 36., w, 14.), &format!("{} {}", weather::degrees(a, d.max), weather::degrees(a, d.min)), font(11.).color(white), Al::Center);
    }
    ui.click(b, |a| {
        a.close_popup();
        crate::ipc::shell(a, &["settings", "open", "weather"]);
    });
    b.bottom()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weeks() {
        for ((y, m, d), n) in [((2026, 1, 1), 1), ((2027, 1, 1), 53), ((2026, 12, 26), 52), ((2024, 12, 30), 1), ((2026, 6, 15), 25)] {
            assert_eq!(week_number(day_number(y, m, d), y), n, "{y}-{m}-{d}");
        }
    }
}
