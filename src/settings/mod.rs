//! The Settings window. A page is a function that lists its rows, e.g.
//! `p.switch("Magnification", "dock.magnify", true)`; drawing, the keyboard and the search
//! follow from that. To add a page, write such a function and give it a line in `PAGES`.
mod advanced;
mod apptheme;
mod characters;
mod devices;
mod look;
mod motion;
mod pictures;
mod shell;
mod storage;
mod system;
mod terminals;

use crate::{app::{App, ResizeEdge, Spec}, gfx::*, ipc::Answer, ui::*};
use serde_json::{Value, json};
use smithay_client_toolkit::seat::{keyboard::Keysym as K, pointer::CursorIcon};
use std::{rc::Rc, time::Instant};

pub struct Def {
    pub id: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub words: &'static str,
    build: fn(&mut Page),
    /// Runs when the page comes (true) and goes, to load what it shows
    enter: Option<fn(&mut App, bool)>,
    /// Heading in the sidebar, for the first page below it
    head: &'static str,
    /// The page this one is reached from; it is then not in the sidebar
    parent: Option<&'static str>,
}
const fn page(id: &'static str, name: &'static str, icon: &'static str, words: &'static str, build: fn(&mut Page)) -> Def {
    Def { id, name, icon, words, build, enter: None, head: "", parent: None }
}
impl Def {
    const fn load(self, f: fn(&mut App, bool)) -> Def {
        Def { enter: Some(f), ..self }
    }
    const fn head(self, head: &'static str) -> Def {
        Def { head, ..self }
    }
    const fn under(self, parent: &'static str) -> Def {
        Def { parent: Some(parent), ..self }
    }
}
pub static PAGES: [Def; 38] = [
    page("appearance", "Appearance", "contrast", "dark light accent colour color theme themes font corners nord dracula gruvbox catppuccin material", look::appearance).load(look::load_themes).head("Look"),
    page("wallpaper", "Wallpaper", "wallpaper", "background picture desktop", pictures::build).load(pictures::load),
    page("apptheme", "App Themes", "palette", "gtk icons cursor pointer font text size buttons colours apps alacritty", apptheme::page).load(apptheme::load),
    page("icons", "Icons", "star", "glyph nerd font symbols custom logo white accent colour", shell::icons),
    page("motion", "Animations", "animation", "motion speed spring bounce popup window open close effects preset", motion::page).load(system::load_compositor),
    page("terminals", "Terminals", "terminal", "alacritty kitty foot ghostty wezterm console font colours cursor padding", terminals::page).load(look::load_themes),
    page("desktop", "Desktop", "wallpaper", "widgets right click menu folder app anime clock photo gif", shell::desktop).head("Desktop"),
    page("bar", "Bar", "toolbar", "menu bar panel top bottom position floating items widgets", shell::bar),
    page("dock", "Dock", "dock_to_bottom", "icons size hide pins", shell::dock),
    page("plugins", "Plugins", "extension", "bar items built in xbar swiftbar scripts widgets", shell::plugins).load(|a, on| if on { crate::plugins::scan(a) }),
    page("spaces", "Workspaces", "select_window", "bar numbers dots color style", shell::spaces).under("plugins"),
    page("tray", "App Icons", "widgets", "tray status icons background apps drawer hide", shell::tray).under("plugins"),
    page("stats", "System Monitor", "monitoring", "cpu ram processor memory temperature fan disk network usage", shell::stats).load(|a, _| crate::stats::update(a)).under("plugins"),
    page("ai", "AI Usage", "smart_toy", "claude copilot opencode codex openrouter deepseek limits tokens provider", shell::ai).load(|a, on| if on { crate::ai::find_own(a); crate::ai::changed(a) }).under("plugins"),
    page("control", "Control Center", "toggle_on", "tiles modules", shell::control).under("plugins"),
    page("media", "Now Playing", "music_note", "music lyrics cover song player spotify", shell::media).under("plugins"),
    page("calendar", "Calendar", "calendar_month", "date week month clock events now playing", shell::calendar).under("plugins"),
    page("windows", "Windows", "web_asset", "compositor niri windows rules floating gaps corners blur shadow animations overview", system::windows).load(system::load_compositor),
    page("characters", "Characters", "mood", "anime chibi naruto one piece luffy talk chat ai agent llm ollama gemini groq openrouter", characters::page),
    page("wifi", "Wi-Fi", "wifi", "wireless internet password", devices::wifi).load(|a, on| {
        a.s.settings.data.join.clear();
        a.s.settings.data.share = None;
        if on { crate::net::scan(a) }
    }).head("Connections"),
    page("bluetooth", "Bluetooth", "bluetooth", "headphones pair wireless", devices::bluetooth).load(crate::net::discover),
    page("network", "Network", "language", "ip address dns router ethernet", devices::network).load(devices::load_network),
    page("display", "Displays", "light_mode", "monitor screen resolution night shift", devices::displays).load(devices::load_displays).head("Devices"),
    page("sound", "Sound", "volume_up", "volume microphone speaker", devices::sound),
    page("keyboard", "Keyboard", "keyboard", "keys binds hotkeys shortcuts layout repeat", system::keyboard).load(system::load_keyboard),
    page("input", "Mouse & Touchpad", "mouse", "trackpad scroll speed pointer", system::input).load(system::load_config),
    page("battery", "Battery", "battery_full", "power energy percentage charge", devices::battery),
    page("notifications", "Notifications", "notifications", "focus do not disturb banner", shell::notifications).head("System"),
    page("osd", "On-Screen Display", "toggle_on", "osd volume brightness overlay popup indicator", shell::osd),
    page("spotlight", "Spotlight", "search", "search clipboard history", shell::spotlight),
    page("weather", "Weather & Clock", "partly_cloudy_day", "city temperature time zone", shell::weather).load(system::load_zones),
    page("lock", "Lock Screen", "lock", "sleep idle password login", system::lock),
    page("greeter", "Login Screen", "login", "greeter greetd sddm lock style clock background avatar", system::greeter),
    page("apps", "Default Apps", "apps", "browser mail open with", system::apps).load(system::load_apps),
    page("startup", "Login Items", "rocket_launch", "autostart start open at login", system::startup).load(system::load_startup),
    page("storage", "Storage", "hard_drive", "disk space free full folders size", storage::page).load(storage::load),
    page("advanced", "Advanced", "tune", "backup restore reset export import json", advanced::page).load(advanced::load),
    page("about", "About", "info", "version computer memory disk", system::about).load(system::load_about),
];

/// After changing many settings at once: everything follows, and it is saved.
pub fn apply_all(a: &mut App) {
    advanced::apply(a);
    a.store.save();
}
pub use look::choose_colors;
pub use pictures::ask;
pub type Do<T> = Rc<dyn Fn(&mut App, T)>;
type Draw = Rc<dyn Fn(&mut App, &mut Ui, R)>;
type DrawTile = Rc<dyn Fn(&mut App, &mut Ui, R, usize)>;
#[derive(Clone)]
enum Kind {
    Text(String),
    Switch(bool, Do<bool>),
    Slide { v: f32, range: (f32, f32, f32), shown: Rc<dyn Fn(f32) -> String>, live: bool, f: Do<f32> },
    Choice(Vec<String>, Option<usize>, Do<usize>),
    /// Label, prominent, action
    Buttons(Vec<(String, bool, Do<()>)>),
    Field { id: String, value: String, hint: String, secret: bool, f: Do<String> },
    Dots(Vec<Col>, Option<usize>, Do<usize>),
    /// A grid of pictures to choose from: names, chosen, size of one
    Tiles(Vec<String>, Option<usize>, (f32, f32), DrawTile, Do<usize>),
    /// Id, name and icon of each; the action gets the new order
    Order(Vec<(String, String, String)>, Do<Vec<String>>),
    Link(String, Do<()>),
    Custom(Rc<dyn Fn(&App, f32) -> f32>, Draw),
}
/// How a setting goes back to what it was at first
#[derive(Clone)]
enum Undo {
    /// "section.key", and the value it stands for when nothing is stored
    Key(&'static str, Value),
    By(Do<()>),
}
impl Undo {
    fn initial(a: &App, key: &str) -> Value {
        crate::styles::initial(&a.store, key)
    }
    /// Is there anything to take back?
    fn changed(&self, a: &App) -> bool {
        let Undo::Key(key, or) = self else { return true };
        let (s, k) = split(key);
        let (now, first) = (a.store.get(s, k), Undo::initial(a, key));
        let first = if first.is_null() { or } else { &first };
        let same = match (now.as_f64(), first.as_f64()) { (Some(x), Some(y)) => (x - y).abs() < 1e-4, _ => now == first };
        !(same || now.is_null() || now == "")
    }
    fn run(&self, a: &mut App) {
        match self {
            Undo::Key(key, _) => {
                let ((s, k), v) = (split(key), Undo::initial(a, key));
                a.set(s, k, v);
                if s == "windows" {
                    system::write_windows(a);
                }
            }
            Undo::By(f) => f(a, ()),
        }
    }
}
#[derive(Clone)]
pub struct Row {
    label: String,
    note: String,
    words: String,
    icon: Option<String>,
    /// Of each entry of a choice, which is then always a list that opens
    icons: Vec<String>,
    /// Whether the rows below it are shown, and what turns that
    fold: Option<(bool, Do<()>)>,
    /// Belongs to the row above
    under: bool,
    off: bool,
    then: Option<fn(&mut App)>,
    undo: Option<Undo>,
    key: Option<fn(&mut App, &Key) -> bool>,
    kind: Kind,
}
impl Row {
    /// Small text below the label
    pub fn note(&mut self, s: impl Into<String>) -> &mut Row {
        self.note = s.into();
        self
    }
    /// More words the search finds it by
    pub fn words(&mut self, s: &str) -> &mut Row {
        self.words = s.into();
        self
    }
    pub fn icon(&mut self, glyph: &str) -> &mut Row {
        self.icon = Some(glyph.into());
        self
    }
    pub fn icons(&mut self, l: Vec<String>) -> &mut Row {
        self.icons = l;
        self
    }
    /// A click beside the control, or Right and Left, runs `f`
    pub fn unfold(&mut self, open: bool, f: impl Fn(&mut App) + 'static) -> &mut Row {
        self.fold = Some((open, Rc::new(move |a, _| f(a))));
        self
    }
    pub fn under(&mut self) -> &mut Row {
        self.under = true;
        self
    }
    pub fn off(&mut self, off: bool) -> &mut Row {
        self.off = off;
        self
    }
    /// Where the value is kept, for the button that takes it back; `switch` and the like know it
    pub fn reset(&mut self, key: &'static str) -> &mut Row {
        self.undo = Some(Undo::Key(key, Value::Null));
        self
    }
    /// The same for what is kept elsewhere
    pub fn undo(&mut self, changed: bool, f: impl Fn(&mut App) + 'static) -> &mut Row {
        self.undo = changed.then(|| Undo::By(Rc::new(move |a, _| f(a))));
        self
    }
    fn or(&mut self, key: &'static str, v: Value) -> &mut Row {
        self.undo = Some(Undo::Key(key, v));
        self
    }
    /// Runs after a change
    pub fn then(&mut self, f: fn(&mut App)) -> &mut Row {
        self.then = Some(f);
        self
    }
    /// A slider that acts only when let go
    pub fn late(&mut self) -> &mut Row {
        if let Kind::Slide { live, .. } = &mut self.kind {
            *live = false;
        }
        self
    }
    pub fn secret(&mut self) -> &mut Row {
        if let Kind::Field { secret, .. } = &mut self.kind {
            *secret = true;
        }
        self
    }
    pub fn keys(&mut self, f: fn(&mut App, &Key) -> bool) -> &mut Row {
        self.key = Some(f);
        self
    }
    fn focusable(&self) -> bool {
        !self.off && (self.key.is_some() || !matches!(self.kind, Kind::Text(_) | Kind::Custom(..)))
    }
}
#[derive(Default)]
struct Group {
    title: String,
    foot: String,
    rows: Vec<Row>,
}
/// What a page function fills. Keys are "section.key" in settings.json.
pub struct Page<'a> {
    pub a: &'a mut App,
    groups: Vec<Group>,
}
fn split(key: &'static str) -> (&'static str, &'static str) {
    key.split_once('.').expect("section.key")
}
impl Page<'_> {
    /// Starts another card
    pub fn group(&mut self, title: &str) {
        self.groups.push(Group { title: title.into(), ..Group::default() });
    }
    /// Text below the card
    pub fn foot(&mut self, s: impl Into<String>) {
        if let Some(g) = self.groups.last_mut() {
            g.foot = s.into();
        }
    }
    fn row(&mut self, label: impl Into<String>, kind: Kind) -> &mut Row {
        if self.groups.is_empty() {
            self.group("");
        }
        let l = &mut self.groups.last_mut().unwrap().rows;
        l.push(Row { label: label.into(), note: String::new(), words: String::new(), icon: None, icons: vec![], fold: None, under: false, off: false, then: None, undo: None, key: None, kind });
        l.last_mut().unwrap()
    }
    pub fn text(&mut self, label: impl Into<String>, value: impl Into<String>) -> &mut Row {
        self.row(label, Kind::Text(value.into()))
    }
    pub fn switch(&mut self, label: &str, key: &'static str, or: bool) -> &mut Row {
        let (s, k) = split(key);
        let on = self.a.store.bool(s, k, or);
        self.switch_by(label, on, move |a, on| a.set(s, k, on.into())).or(key, or.into())
    }
    pub fn switch_by(&mut self, label: impl Into<String>, on: bool, f: impl Fn(&mut App, bool) + 'static) -> &mut Row {
        self.row(label, Kind::Switch(on, Rc::new(f)))
    }
    /// `range`: lowest, highest, step
    pub fn slide(&mut self, label: &str, key: &'static str, or: f32, range: (f32, f32, f32), unit: &'static str) -> &mut Row {
        let (s, k) = split(key);
        let v = self.a.store.num(s, k, or as f64) as f32;
        self.slide_by(label, v, range, unit, move |a, v| a.set(s, k, number(v))).or(key, number(or))
    }
    pub fn slide_by(&mut self, label: &str, v: f32, range: (f32, f32, f32), unit: &'static str, f: impl Fn(&mut App, f32) + 'static) -> &mut Row {
        let shown = Rc::new(move |v: f32| format!("{}{unit}", number(v)));
        self.row(label, Kind::Slide { v, range, shown, live: true, f: Rc::new(f) })
    }
    /// `options`: what is stored, and its name
    pub fn choice(&mut self, label: &str, key: &'static str, or: &str, options: &[(&'static str, &str)]) -> &mut Row {
        let (s, k) = split(key);
        let now = self.a.store.str(s, k, or);
        let at = options.iter().position(|o| o.0 == now);
        let ids: Vec<&'static str> = options.iter().map(|o| o.0).collect();
        self.choice_by(label, options.iter().map(|o| o.1.to_string()).collect(), at, move |a, i| a.set(s, k, ids[i].into())).or(key, or.into())
    }
    /// The same with numbers
    pub fn pick(&mut self, label: &str, key: &'static str, or: f64, options: &[(f64, &str)]) -> &mut Row {
        let (s, k) = split(key);
        let now = self.a.store.num(s, k, or);
        let v: Vec<f64> = options.iter().map(|o| o.0).collect();
        self.choice_by(label, options.iter().map(|o| o.1.to_string()).collect(), v.iter().position(|v| *v == now), move |a, i| a.set(s, k, number(v[i] as f32))).or(key, json!(or))
    }
    pub fn choice_by(&mut self, label: impl Into<String>, names: Vec<String>, at: Option<usize>, f: impl Fn(&mut App, usize) + 'static) -> &mut Row {
        self.row(label, Kind::Choice(names, at, Rc::new(f)))
    }
    pub fn button(&mut self, label: impl Into<String>, name: &str, f: impl Fn(&mut App) + 'static) -> &mut Row {
        self.row(label, Kind::Buttons(vec![(name.into(), false, Rc::new(move |a, _| f(a)))]))
    }
    /// Name, prominent, action
    pub fn buttons(&mut self, label: impl Into<String>, l: Vec<(&str, bool, Do<()>)>) -> &mut Row {
        self.row(label, Kind::Buttons(l.into_iter().map(|b| (b.0.to_string(), b.1, b.2)).collect()))
    }
    /// `f` gets the text on Enter
    pub fn field(&mut self, label: impl Into<String>, value: &str, hint: &str, f: impl Fn(&mut App, String) + 'static) -> &mut Row {
        let label = label.into();
        let id = format!("{}/{label}", self.groups.last().map_or("", |g| &g.title));
        self.row(label, Kind::Field { id, value: value.into(), hint: hint.into(), secret: false, f: Rc::new(f) })
    }
    pub fn dots(&mut self, label: &str, l: Vec<Col>, at: Option<usize>, f: impl Fn(&mut App, usize) + 'static) -> &mut Row {
        self.row(label, Kind::Dots(l, at, Rc::new(f)))
    }
    pub fn tiles(&mut self, label: &str, names: Vec<String>, at: Option<usize>, size: (f32, f32), draw: impl Fn(&mut App, &mut Ui, R, usize) + 'static, f: impl Fn(&mut App, usize) + 'static) -> &mut Row {
        self.row(label, Kind::Tiles(names, at, size, Rc::new(draw), Rc::new(f)))
    }
    pub fn order(&mut self, label: &str, l: Vec<(String, String, String)>, f: impl Fn(&mut App, Vec<String>) + 'static) -> &mut Row {
        self.row(label, Kind::Order(l, Rc::new(f)))
    }
    pub fn link(&mut self, label: impl Into<String>, value: &str, f: impl Fn(&mut App) + 'static) -> &mut Row {
        self.row(label, Kind::Link(value.into(), Rc::new(move |a, _| f(a))))
    }
    /// Draws itself over the whole row; `height` gets the width. The label is for the search.
    pub fn custom(&mut self, label: &str, height: impl Fn(&App, f32) -> f32 + 'static, draw: impl Fn(&mut App, &mut Ui, R) + 'static) -> &mut Row {
        self.row(label, Kind::Custom(Rc::new(height), Rc::new(draw)))
    }
}
/// Whole numbers without ".0"
pub fn number(v: f32) -> Value {
    let v = (v as f64 * 1000.).round() / 1000.;
    if v.fract() == 0. { json!(v as i64) } else { json!(v) }
}

#[derive(Clone, PartialEq, Default)]
enum Focus {
    #[default]
    None,
    Search,
    Row(usize),
    Field(String),
}
struct Drop {
    at: R,
    names: Vec<String>,
    icons: Vec<String>,
    chosen: Option<usize>,
    current: Option<usize>,
    scroll: f32,
    f: Do<usize>,
    typed: String,
}
struct Found {
    page: usize,
    row: Option<usize>,
    label: String,
    place: String,
}
#[derive(Default)]
pub struct State {
    /// The page that just came rises into place
    turned: Option<Tween>,
    page: &'static str,
    /// Pages before and after this one, and how far each was scrolled
    back: Vec<(&'static str, f32)>,
    next: Vec<(&'static str, f32)>,
    scroll: f32,
    side: f32, // scroll of the sidebar
    side_most: f32,
    focus: Focus,
    /// Which button or list entry of the focused row
    sub: usize,
    /// Row to scroll to, and whether to show the page's entry in the sidebar
    show: Option<usize>,
    show_entry: bool,
    flash: Option<(usize, Tween)>,
    search: Input,
    found: Vec<Found>,
    current: usize,
    field: Input,
    drop: Option<Drop>,
    /// A slider that has not acted yet: its label and value
    sliding: Option<(String, f32)>,
    /// List entry being dragged: label of the row, entry, pointer
    drag: Option<(String, usize, f32)>,
    pressed: Option<Instant>,
    /// Asked once whether the page is to be reset
    sure: bool,
    phase: Option<bool>,
    /// Id of the plugin that shows its options
    pub(self) open: String,
    /// Id of the plugin whose icon is being chosen
    pub(self) icon_of: String,
    pub data: system::Data,
    pub(self) lib: pictures::Library,
}

// ---- outside
pub fn start(a: &mut App) {
    a.gfx().icons.theme = a.store.get("look", "icons").as_str().map(String::from);
    #[cfg(debug_assertions)]
    if std::env::var("MACSHELL_FAKE").is_ok() {
        fake(a);
    }
}
/// Something to see on the pages of parts that find no hardware in a test
#[cfg(debug_assertions)]
fn fake(a: &mut App) {
    use crate::{audio::Device, net::{Bt, Wifi}};
    let wifi = |ssid: &str, signal, secure, known| Wifi { ssid: ssid.into(), signal, secure, known, active: ssid == "Home" };
    let n = &mut a.s.net;
    (n.wifi_on, n.ssid, n.signal, n.bt_present, n.bt_on, n.discovering) = (true, "Home".into(), 80, true, true, true);
    n.networks = vec![wifi("Home", 80, true, true), wifi("Cafe", 60, false, false), wifi("Office", 45, true, true), wifi("Neighbour", 20, true, false)];
    let bt = |name: &str, icon: &str, battery, paired, connected| Bt { address: name.into(), name: name.into(), icon: icon.into(), battery, paired, connected };
    n.devices = vec![bt("Headphones", "audio-headset", Some(70), true, true), bt("Mouse", "input-mouse", None, true, false), bt("TV", "video-display", None, false, false)];
    let dev = |l: &str, current| Device { name: l.into(), label: l.into(), current, ..Device::default() };
    let s = &mut a.s.audio;
    (s.volume, s.mic) = (0.6, 0.4);
    s.outputs = vec![dev("Built-in Speakers", true), dev("Headphones", false)];
    s.inputs = vec![dev("Built-in Microphone", true)];
    (a.s.bright.present, a.s.bright.level) = (true, 0.7);
}
/// Runs every minute, from the clock of the bar
pub fn minute(a: &mut App) {
    if a.store.bool("look", "auto", false) {
        let now: i64 = crate::bar::time("%H", None).parse::<i64>().unwrap_or(0) * 60 + crate::bar::time("%M", None).parse::<i64>().unwrap_or(0);
        let light = now >= a.store.num("look", "lightFrom", 420.) as i64 && now < a.store.num("look", "lightTo", 1140.) as i64;
        // Only at the turn, so choosing the other one by hand lasts until the next.
        if a.s.settings.phase.replace(light) != Some(light) && a.theme.light != light {
            crate::sys::set_light(a, light);
        }
    } else {
        a.s.settings.phase = None;
    }
    focus_minute(a);
    crate::wallpaper::minute(a);
    crate::desktop::minute(a);
}
/// Shows what is new at the top of the page
pub fn to_top(a: &mut App) {
    a.s.settings.scroll = 0.;
}
/// Is this page on screen?
pub fn shows(a: &App, page: &str) -> bool {
    a.s.settings.page == page && a.find("settings").is_some()
}
fn within(now: i64, from: i64, to: i64) -> bool {
    if from <= to { now >= from && now < to } else { now >= from || now < to }
}
/// Focus by the clock. `scheduled` tells that the schedule switched it on, so after a night
/// switched off it still ends.
fn focus_minute(a: &mut App) {
    let now: i64 = crate::bar::time("%H", None).parse::<i64>().unwrap_or(0) * 60 + crate::bar::time("%M", None).parse::<i64>().unwrap_or(0);
    let time = |k: &str, or: f64| a.store.num("notifications", k, or) as i64;
    let on = a.store.bool("notifications", "schedule", false) && within(now, time("from", 1320.), time("to", 420.));
    if on != a.store.bool("notifications", "scheduled", false) {
        a.set("notifications", "scheduled", on.into());
        a.set("notifications", "focus", on.into());
    }
}
fn def(id: &str) -> Option<&'static Def> {
    let id = match id { "displays" => "display", "menubar" => "bar", "menuBar" => "bar", "mouse" => "input", "shortcuts" => "keyboard", i => i };
    PAGES.iter().find(|p| p.id == id)
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["toggle"] => match a.find("settings") {
            Some(w) => close(a, w),
            None => open(a),
        },
        ["open"] | ["open", ""] => open(a),
        ["open", id] => {
            let id = def(id)?.id;
            open(a);
            a.s.settings.search.clear();
            go(a, id);
        }
        ["close"] => if let Some(w) = a.find("settings") { close(a, w) },
        _ => return None,
    }
    Some(String::new())
}
fn open(a: &mut App) {
    if a.find("settings").is_some() {
        if let Some(w) = a.s.niri.windows.iter().find(|w| w.app_id == "macshell" && w.title.contains("Settings")).map(|w| w.id) {
            a.focus_window(w);
        }
        return;
    }
    a.open(Spec { key: Some(key), ..Spec::window("settings", "Settings", (880, 640), (680, 440), view) });
    let id = if a.s.settings.page.is_empty() { "appearance" } else { a.s.settings.page };
    a.s.settings.page = "";
    go(a, id);
}
fn close(a: &mut App, w: u32) {
    closing(a);
    a.close(w);
}
/// The window is about to go
pub fn closing(a: &mut App) {
    enter(a, false);
    crate::display::revert(a);
    let s = &mut a.s.settings;
    s.field.clear();
    // Only the page is worth remembering.
    *s = State { page: s.page, phase: s.phase, ..State::default() };
}
fn enter(a: &mut App, on: bool) {
    if let Some(f) = def(a.s.settings.page).and_then(|d| d.enter) {
        f(a, on);
    }
}
/// Shows a page and remembers the one before
pub fn go(a: &mut App, id: &'static str) {
    let old = a.s.settings.page;
    if old == id {
        return;
    }
    if !old.is_empty() {
        let at = a.s.settings.scroll;
        a.s.settings.back.push((old, at));
        a.s.settings.next.clear();
    }
    switch_to(a, id);
}
fn switch_to(a: &mut App, id: &'static str) {
    enter(a, false);
    let s = &mut a.s.settings;
    s.turned = Some(Tween::new(1., 0., 200, Ease::Out));
    s.field.clear();
    s.sure = false;
    (s.page, s.scroll, s.drop, s.flash, s.sliding, s.drag, s.show_entry) = (id, 0., None, None, None, None, true);
    if s.focus != Focus::Search {
        s.focus = Focus::None;
    }
    enter(a, true);
    a.redraw("settings");
}
fn step(a: &mut App, forward: bool) {
    let s = &mut a.s.settings;
    let old = (s.page, s.scroll);
    let to = if forward { s.next.pop() } else { s.back.pop() };
    if let Some((p, at)) = to {
        if forward { s.back.push(old) } else { s.next.push(old) }
        switch_to(a, p);
        a.s.settings.scroll = at;
    }
}
fn build(a: &mut App, id: &str) -> Vec<Group> {
    let mut p = Page { a, groups: vec![] };
    if let Some(d) = def(id) {
        (d.build)(&mut p);
    }
    // One way back for the whole page, at its end
    let changed: Vec<Row> = p.groups.iter().flat_map(|g| &g.rows).filter(|r| !r.off && matches!(r.undo, Some(Undo::Key(..))) && r.undo.as_ref().unwrap().changed(p.a)).cloned().collect();
    if changed.len() > 1 {
        let (n, sure) = (changed.len(), p.a.s.settings.sure);
        p.group("");
        p.button("Settings changed on this page", if sure { "Click again to reset" } else { "Reset all" }, move |a| {
            if !std::mem::replace(&mut a.s.settings.sure, true) {
                return;
            }
            a.s.settings.sure = false;
            for r in &changed {
                take_back(a, r.undo.as_ref().unwrap(), r.then);
            }
        }).note(format!("{n} differ from the default of this style")).words("restore defaults");
    }
    let mut g = p.groups;
    g.iter_mut().filter(|g| g.rows.is_empty()).for_each(|g| g.title.clear());
    g.retain(|g| !g.rows.is_empty() || !g.foot.is_empty());
    g
}
/// The page in the sidebar this one belongs to
fn root(id: &'static str) -> &'static str {
    def(id).and_then(|d| d.parent).unwrap_or(id)
}
fn visible(a: &App, d: &Def) -> bool {
    d.id != "battery" || a.s.battery.present
}

// ---- search
fn search(a: &mut App) {
    // Shortcuts are found too; they are read from niri's files once.
    system::load_config(a, true);
    find(a);
}
fn find(a: &mut App) {
    let q = a.s.settings.search.text.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut l: Vec<(u32, Found)> = vec![];
    if !words.is_empty() {
        for (i, d) in PAGES.iter().enumerate() {
            if !visible(a, d) {
                continue;
            }
            let hay = |s: &str| {
                let s = s.to_lowercase();
                words.iter().all(|w| s.contains(w))
            };
            if hay(&format!("{} {}", d.name, d.words)) {
                l.push((if hay(d.name) { 0 } else { 3 }, Found { page: i, row: None, label: d.name.into(), place: String::new() }));
            }
            let mut n = 0;
            for g in build(a, d.id) {
                for r in g.rows {
                    if !r.label.is_empty() && hay(&format!("{} {} {} {}", r.label, r.words, g.title, d.name)) && !hay(d.name) {
                        l.push((if r.label.to_lowercase().starts_with(&q) { 1 } else if hay(&r.label) { 2 } else { 4 }, Found { page: i, row: Some(n), label: r.label, place: if g.title.is_empty() { d.name.into() } else { format!("{} › {}", d.name, g.title) } }));
                    }
                    n += 1;
                }
            }
        }
        l.sort_by_key(|f| f.0);
        l.truncate(60);
    }
    let s = &mut a.s.settings;
    s.found = l.into_iter().map(|f| f.1).collect();
    (s.current, s.side) = (0, 0.);
}
fn jump(a: &mut App, i: usize) {
    let Some((p, row)) = a.s.settings.found.get(i).map(|f| (f.page, f.row)) else { return };
    go(a, PAGES[p].id);
    let s = &mut a.s.settings;
    s.current = i;
    s.show_entry = true;
    s.show = row;
    s.flash = row.map(|r| (r, Tween::new(1., 0., 1600, Ease::In)));
}

// ---- keyboard
fn key(a: &mut App, win: u32, k: &Key) {
    a.redraw("settings");
    if a.s.settings.drop.is_some() {
        return drop_key(a, k);
    }
    match (k.sym, k.ctrl, k.alt) {
        (K::w | K::q, true, _) => return close(a, win),
        (K::f, true, _) => return a.s.settings.focus = Focus::Search,
        (K::bracketleft, true, _) | (K::Left, _, true) => return step(a, false),
        (K::bracketright, true, _) | (K::Right, _, true) => return step(a, true),
        _ => {}
    }
    match a.s.settings.focus.clone() {
        Focus::Field(id) => {
            match k.sym {
                K::Escape => leave_field(a, false),
                K::Return | K::KP_Enter | K::Tab | K::ISO_Left_Tab => {
                    let (at, _) = focus_row(a, &id);
                    leave_field(a, true);
                    a.s.settings.focus = at.map_or(Focus::None, Focus::Row);
                    if matches!(k.sym, K::Tab | K::ISO_Left_Tab) {
                        next_row(a, if k.shift { -1 } else { 1 });
                    }
                }
                _ => drop(a.s.settings.field.key(k)),
            }
        }
        Focus::Row(n) => row_key(a, n, k),
        f => {
            let searching = !a.s.settings.search.text.is_empty();
            match k.sym {
                K::Down | K::Up => {
                    let d = if k.sym == K::Down { 1 } else { -1 };
                    if searching {
                        let n = a.s.settings.found.len() as i32;
                        if n > 0 {
                            jump(a, (a.s.settings.current as i32 + d).rem_euclid(n) as usize);
                        }
                    } else {
                        let l: Vec<&'static str> = PAGES.iter().filter(|p| p.parent.is_none() && visible(a, p)).map(|p| p.id).collect();
                        let at = l.iter().position(|p| *p == root(a.s.settings.page)).unwrap_or(0) as i32;
                        go(a, l[(at + d).clamp(0, l.len() as i32 - 1) as usize]);
                    }
                }
                K::Return | K::KP_Enter if searching => {
                    let c = a.s.settings.current;
                    jump(a, c);
                }
                K::Tab => {
                    a.s.settings.focus = Focus::Row(usize::MAX);
                    next_row(a, 1);
                }
                K::Escape if searching => {
                    a.s.settings.search.clear();
                    search(a);
                }
                K::Escape => a.s.settings.focus = Focus::None,
                // Typing anywhere starts a search.
                _ => {
                    let old = a.s.settings.search.text.clone();
                    if a.s.settings.search.key(k) {
                        a.s.settings.focus = Focus::Search;
                        if old != a.s.settings.search.text {
                            search(a);
                        }
                    } else {
                        a.s.settings.focus = f;
                    }
                }
            }
        }
    }
}
fn rows(a: &mut App) -> Vec<Row> {
    let id = a.s.settings.page;
    build(a, id).into_iter().flat_map(|g| g.rows).collect()
}
fn next_row(a: &mut App, d: i32) {
    let l = rows(a);
    let Focus::Row(at) = a.s.settings.focus else { return };
    let mut i = if at == usize::MAX { -1 } else { at as i32 };
    loop {
        i += d;
        if i < 0 || i >= l.len() as i32 {
            // Past the ends: back to the sidebar
            return a.s.settings.focus = Focus::Search;
        }
        if l[i as usize].focusable() {
            break;
        }
    }
    let s = &mut a.s.settings;
    (s.focus, s.show, s.sub) = (Focus::Row(i as usize), Some(i as usize), 0);
}
fn take_back(a: &mut App, u: &Undo, then: Option<fn(&mut App)>) {
    u.run(a);
    if let Some(t) = then {
        t(a);
    }
    a.redraw("settings");
}
fn row_key(a: &mut App, n: usize, k: &Key) {
    match k.sym {
        K::Tab | K::ISO_Left_Tab => return next_row(a, if k.shift { -1 } else { 1 }),
        K::Escape => return a.s.settings.focus = Focus::None,
        _ => {}
    }
    let Some(row) = rows(a).into_iter().nth(n) else { return a.s.settings.focus = Focus::None };
    if row.key.is_some_and(|f| f(a, k)) {
        return;
    }
    if let (K::Delete | K::BackSpace, Some(u), false) = (k.sym, &row.undo, matches!(row.kind, Kind::Order(..))) {
        if u.changed(a) {
            take_back(a, u, row.then);
        }
        return;
    }
    let press = matches!(k.sym, K::space | K::Return | K::KP_Enter);
    let side = match k.sym { K::Left => -1, K::Right => 1, _ => 0 };
    let sub = a.s.settings.sub;
    if let (Some((open, f)), true) = (&row.fold, side != 0) {
        if *open != (side > 0) {
            f(a, ());
        }
        return;
    }
    match (&row.kind, press, side) {
        (_, false, 0) if matches!(k.sym, K::Up | K::Down) => return next_row(a, if k.sym == K::Up { -1 } else { 1 }),
        (Kind::Switch(on, f), true, _) => f(a, !on),
        (Kind::Slide { v, range, f, .. }, _, d) if d != 0 => f(a, (v + range.2 * d as f32).clamp(range.0, range.1)),
        (Kind::Choice(l, at, f), press, d) if press || d != 0 => {
            if d == 0 {
                let at_row = a.s.settings.show;
                a.s.settings.drop = Some(Drop { at: R::default(), names: l.clone(), icons: row.icons.clone(), chosen: *at, current: *at, scroll: 0., f: f.clone(), typed: String::new() });
                a.s.settings.show = at_row.or(Some(n));
                return;
            }
            f(a, at.map_or(0, |i| (i as i32 + d).clamp(0, l.len() as i32 - 1) as usize));
        }
        (Kind::Dots(l, at, f), press, d) if press || d != 0 => f(a, at.map_or(0, |i| (i as i32 + d).rem_euclid(l.len() as i32) as usize)),
        (Kind::Tiles(l, at, _, _, f), press, d) if press || d != 0 => f(a, at.map_or(0, |i| (i as i32 + d).rem_euclid(l.len() as i32) as usize)),
        (Kind::Buttons(l), true, _) => if let Some(b) = l.get(sub) { (b.2)(a, ()) },
        (Kind::Buttons(l), _, d) if d != 0 => return a.s.settings.sub = (sub as i32 + d).clamp(0, l.len() as i32 - 1) as usize,
        (Kind::Link(_, f), true, _) => f(a, ()),
        (Kind::Field { id, value, secret, .. }, true, _) => return edit(a, id.clone(), value, *secret),
        (Kind::Order(l, f), _, d) => {
            let mut ids: Vec<String> = l.iter().map(|i| i.0.clone()).collect();
            if ids.is_empty() {
                return;
            }
            let at = sub.min(ids.len() - 1);
            let to = (at as i32 + d).clamp(0, ids.len() as i32 - 1) as usize;
            if d != 0 && k.shift {
                ids.swap(at, to);
                f(a, ids);
            } else if k.sym == K::Delete || k.sym == K::BackSpace {
                ids.remove(at);
                f(a, ids);
            }
            a.s.settings.sub = to;
            return;
        }
        _ => return,
    }
    if let Some(t) = row.then {
        t(a);
    }
}
fn edit(a: &mut App, id: String, value: &str, secret: bool) {
    let s = &mut a.s.settings;
    s.field.clear();
    s.field = if secret { Input::secret() } else { Input::new(value) };
    s.focus = Focus::Field(id);
    a.redraw("settings");
}
fn focus_row(a: &mut App, id: &str) -> (Option<usize>, Option<Row>) {
    let l = rows(a);
    let at = l.iter().position(|r| matches!(&r.kind, Kind::Field { id: i, .. } if i == id));
    (at, at.and_then(|i| l.into_iter().nth(i)))
}
/// Ends typing; with `apply` the text is used when it changed
fn leave_field(a: &mut App, apply: bool) {
    let Focus::Field(id) = a.s.settings.focus.clone() else { return };
    let row = focus_row(a, &id).1;
    let text = a.s.settings.field.text.clone();
    a.s.settings.field.clear();
    a.s.settings.focus = Focus::None;
    if let Some(Row { kind: Kind::Field { value, f, .. }, then, .. }) = row {
        if apply && text != value {
            f(a, text);
            if let Some(t) = then {
                t(a);
            }
        }
    }
}
/// A click somewhere: the keyboard goes there, and a field that was open is done.
fn click_away(a: &mut App) {
    let secret = a.s.settings.field.secret;
    leave_field(a, !secret);
    a.s.settings.focus = Focus::None;
}
fn drop_key(a: &mut App, k: &Key) {
    let d = a.s.settings.drop.as_mut().unwrap();
    let n = d.names.len();
    match k.sym {
        K::Escape => a.s.settings.drop = None,
        K::Return | K::KP_Enter => if let Some(c) = d.current { drop_choose(a, c) },
        // While typing it is part of the name.
        K::space if d.typed.is_empty() => if let Some(c) = d.current { drop_choose(a, c) },
        K::Down | K::Up => {
            d.typed.clear();
            d.current = Some(match d.current {
                Some(c) if k.sym == K::Down => (c + 1).min(n - 1),
                Some(c) => c.saturating_sub(1),
                None => if k.sym == K::Down { 0 } else { n - 1 },
            });
        }
        // The first name that starts with what was typed
        _ => if let Some(t) = &k.text {
            d.typed += &t.to_lowercase();
            let find = |s: &str| d.names.iter().position(|n| n.to_lowercase().starts_with(s));
            match find(&d.typed) {
                Some(i) => d.current = Some(i),
                None => {
                    d.typed = t.to_lowercase();
                    d.current = find(&d.typed).or(d.current);
                }
            }
        },
    }
    if let Some(d) = &mut a.s.settings.drop {
        let y = d.current.unwrap_or(0) as f32 * DROP;
        d.scroll = d.scroll.clamp((y + DROP * 2. - DROP_MOST).max(0.), y.max(0.));
    }
}
fn drop_choose(a: &mut App, i: usize) {
    if let Some(d) = a.s.settings.drop.take() {
        (d.f)(a, i);
    }
    a.redraw("settings");
}

// ---- drawing
/// More rows may exist now
fn loaded(a: &mut App) {
    if !a.s.settings.search.text.is_empty() && a.s.settings.current == 0 {
        find(a);
    }
    a.redraw("settings");
}
const DROP: f32 = 26.;
const DROP_MOST: f32 = 340.;

/// Where everything is. Each style builds the window as its system does.
struct Frame {
    side: R,
    search: R,
    /// The part of the sidebar that scrolls
    list: R,
    /// The part of the page that scrolls
    body: R,
    /// Left edge and width of the rows
    col: (f32, f32),
}
fn frame(th: &Theme, w: f32, h: f32) -> Frame {
    // Window buttons at the top left move the sidebar down, where no title bar has room for them.
    let room = if th.left { 34. } else { 0. };
    let make = |side: R, search: R, list: f32, body: R, edge: f32, most: f32| {
        let cw = (body.w - 2. * edge).min(most);
        // GNOME keeps its column in the middle
        let x = body.x + if most < 700. { (body.w - cw) / 2. } else { edge };
        Frame { side, search, list: r(side.x, list, side.w, side.bottom() - list), body, col: (x, cw) }
    };
    match th.kit {
        Kit::Mac => make(r(0., 0., 222., h), r(10., 11. + room, 202., 32.), 56. + room, r(222., 52., w - 222., h - 52.), 22., 1000.),
        Kit::Fluent => make(r(0., 40., 262., h - 40.), r(14., 106., 234., 34.), 150., r(262., 104., w - 262., h - 104.), 26., 1000.),
        Kit::Gnome => make(r(0., 0., 236., h), r(10., 52., 216., 34.), 94., r(236., 48., w - 236., h - 48.), 24., 600.),
        Kit::Material => make(r(0., 0., 272., h), r(14., 14. + room, 244., 46.), 72. + room, r(272., 112., w - 272., h - 112.), 26., 1000.),
        Kit::Omarchy => make(r(8., 14. + room, 212., h - 48. - room), r(16., 28. + room, 196., 26.), 64. + room, r(229., 26. + room, w - 238., h - 61. - room), 16., 1000.),
    }
}
/// Width of the rows
pub(self) fn row_width(a: &mut App) -> f32 {
    let th = a.theme;
    a.find("settings").and_then(|id| a.win(id)).map_or(400., |w| frame(&th, w.w as f32, w.h as f32).col.1)
}
fn view(a: &mut App, ui: &mut Ui) {
    let th = ui.th;
    let f = frame(&th, ui.w, ui.h);
    ui.c.rect(ui.all(), 0., th.base);
    ui.press(ui.all(), |a, _| click_away(a));
    let page = a.s.settings.page;
    content(a, ui, page, &f);
    // What follows covers what scrolls under it.
    ui.set_clip(None);
    header(a, ui, page, &f);
    sidebar(a, ui, &f);
    if th.left {
        ui.window_buttons("settings");
    } else {
        buttons(ui);
    }
    edges(ui);
    if a.s.settings.drop.is_some() {
        dropdown(a, ui);
    }
}
/// The colour behind the pages of Material, and the sidebars of the others
fn side_color(th: &Theme) -> Col {
    th.base.mix(th.ink, if th.kit == Kit::Material { 0.07 } else { 0.04 })
}
/// Close, full screen and put away, at the top right
fn buttons(ui: &mut Ui) {
    let th = ui.th;
    for (i, icon) in ["close", "open_in_full", "remove"].into_iter().enumerate() {
        let n = i as f32;
        let b = match th.kit {
            Kit::Fluent => r(ui.w - 46. * (n + 1.), 0., 46., 34.),
            Kit::Gnome => r(ui.w - 36. - n * 34., 12., 24., 24.),
            Kit::Omarchy => r(ui.w - 40. - n * 26., 3., 22., 22.),
            _ => r(ui.w - 44. - n * 34., 10., 32., 32.),
        };
        if th.kit == Kit::Omarchy {
            ui.c.rect(r(b.x - 4., b.y, 30., b.h), 0., th.base);
        }
        let over = ui.window_button(b, "settings", [0, 2, 1][i]);
        let radius = match th.kit { Kit::Gnome | Kit::Material => b.w / 2., Kit::Mac => 6., _ => 0. };
        let rest = if th.kit == Kit::Gnome { 0.1 } else { 0. };
        ui.c.rect(b, radius, match (over, i) { (true, 0) => th.red.a(0.35), (true, _) => th.ink.a(rest + 0.1), _ => th.ink.a(rest) });
        ui.glyph(b, icon, if i == 1 { 13. } else { 17. } - if th.kit == Kit::Gnome { 2. } else { 0. }, th.ink.a(0.8));
    }
}
/// Everything above the page: its name, the way back, and the edge of the page itself
fn header(a: &mut App, ui: &mut Ui, page: &str, f: &Frame) {
    let th = ui.th;
    let (x0, w) = (f.body.x, ui.w - f.body.x);
    let up = def(page).and_then(|d| d.parent).and_then(def);
    let name = def(page).map_or("", |d| d.name);
    let back = !a.s.settings.back.is_empty();
    let scrolled = a.s.settings.scroll > 0.;
    // Place of the back button; left, top, height and size of the name
    let (b, x, y, h, size) = match th.kit {
        Kit::Mac => (r(x0 + 14., 10., 32., 32.), x0 + if back { 56. } else { 24. }, 0., 52., 18.),
        Kit::Fluent => (r(if th.left { 84. } else { 6. }, 3., 34., 32.), x0 + 26., 46., 50., 25.),
        Kit::Gnome => (r(x0 + 8., 8., 32., 32.), x0, 0., 48., 14.),
        Kit::Material => (r(x0 + 16., 16., 38., 38.), x0 + 28., 58., 46., 27.),
        Kit::Omarchy => (r(x0 + 10., f.side.y - 11., 24., 22.), x0 + if back { 36. } else { 12. }, f.side.y - 10., 20., 13.),
    };
    let bar = r(x0, 0., w, f.body.y);
    match th.kit {
        Kit::Material => {
            ui.c.rect(r(x0, 0., w, 40.), 0., side_color(&th));
            // Only the corner at the top left is seen of this sheet.
            ui.c.rect(r(x0, 8., w + 60., 80.), 26., th.base);
            ui.c.rect(r(x0, 48., w, f.body.y - 48.), 0., th.base);
        }
        Kit::Omarchy => {
            // The page in a frame, whose edge the name interrupts
            let pane = r(x0 - 1., f.side.y, w - 7., f.side.h);
            ui.c.rect(bar, 0., th.base);
            ui.c.rect(r(x0 - 9., pane.bottom() - 9., w + 9., ui.h - pane.bottom() + 9.), 0., th.base);
            ui.c.border(pane, 0., 2., th.primary.a(0.8));
        }
        _ => ui.c.rect(bar, 0., th.base),
    }
    if scrolled && th.kit != Kit::Omarchy || th.kit == Kit::Gnome {
        ui.line(x0, f.body.y - 1., w);
    }
    if th.kit == Kit::Fluent {
        let x = if back { b.right() + 6. } else { b.x + 10. };
        ui.c.rect(r(0., 0., ui.w, 40.), 0., side_color(&th));
        ui.text(r(x, 0., 200., 38.), "Settings", font(12.), Al::Left);
        title_bar(ui, r(0., 0., ui.w, 40.));
    }
    title_bar(ui, bar);
    let big = if th.kit == Kit::Gnome || th.kit == Kit::Omarchy { font(size).bold() } else if th.kit == Kit::Material { font(size) } else { font(size).semi() };
    if th.kit == Kit::Gnome {
        ui.text(r(x0 + 44., y, w - 2. * 112. + 68., h), name, big, Al::Center);
    } else {
        let mut x = x;
        let end = ui.w - if matches!(th.kit, Kit::Fluent | Kit::Material) { 24. } else { 120. };
        let edge = th.kit == Kit::Omarchy;
        // The way up from a page that is not in the sidebar
        if let Some(up) = up {
            let uw = ui.width(up.name, big) + 2.;
            if edge { ui.c.rect(r(x - 5., y, uw + 26., h), 0., th.base) }
            let over = ui.click(r(x, y + 4., uw, h - 8.), |a| { click_away(a); go(a, up.id) });
            ui.text(r(x, y, uw, h), up.name, big.color(th.ink.a(if over { 0.9 } else { 0.55 })), Al::Left);
            ui.glyph(r(x + uw + 3., y, 18., h), "chevron_right", 18., th.dim());
            x += uw + 26.;
        }
        if edge {
            let nw = ui.width(name, big) + 10.;
            ui.c.rect(r(x - 5., y, nw, h), 0., th.base);
        }
        ui.text(r(x, y, end - x, h), name, if edge { big.color(th.primary) } else { big }, Al::Left);
    }
    if back {
        if th.kit == Kit::Omarchy { ui.c.rect(b, 0., th.base) }
        let round = match th.kit { Kit::Material => 19., Kit::Omarchy => 0., _ => 6. };
        if ui.click(b, |a| step(a, false)) {
            ui.c.rect(b, round, th.ink.a(0.1));
        }
        ui.glyph(b, "arrow_back", if th.kit == Kit::Material { 22. } else { 18. }, th.ink.a(0.85));
    }
}
fn title_bar(ui: &mut Ui, b: R) {
    ui.on(b, |a, e| if e.what == What::Press(1) {
        click_away(a);
        let twice = a.s.settings.pressed.replace(Instant::now()).is_some_and(|t| t.elapsed().as_millis() < 350);
        if twice { a.niri("FullscreenWindow", Value::Null) } else { a.drag_window(e.win) }
    });
}
/// Without a frame from niri, the window brings its own resize borders.
fn edges(ui: &mut Ui) {
    let (w, h, t) = (ui.w, ui.h, 5.);
    use {CursorIcon as C, ResizeEdge as E};
    for (b, edge, cursor) in [
        (r(0., 0., w, 3.), E::Top, C::NsResize), (r(0., h - t, w, t), E::Bottom, C::NsResize), (r(0., 0., t, h), E::Left, C::EwResize), (r(w - t, 0., t, h), E::Right, C::EwResize),
        (r(0., 0., 9., 9.), E::TopLeft, C::NwseResize), (r(w - 9., 0., 9., 9.), E::TopRight, C::NeswResize), (r(0., h - 9., 9., 9.), E::BottomLeft, C::NeswResize), (r(w - 9., h - 9., 9., 9.), E::BottomRight, C::NwseResize),
    ] {
        ui.on(b, move |a, e| if e.what == What::Press(1) { a.resize_window(e.win, edge) });
        ui.enter(b, move |a, on| a.cursor(if on { cursor } else { C::Default }));
    }
}
pub fn avatar(a: &App) -> Option<String> {
    let user = std::env::var("USER").unwrap_or_default();
    [a.store.str("look", "avatar", "").to_string(), format!("{}/.face", crate::sys::home()), format!("/var/lib/AccountsService/icons/{user}")].into_iter().find(|p| !p.is_empty() && std::path::Path::new(p).is_file())
}
/// The full name of the user, or else the login name
pub fn user_name() -> String {
    let login = std::env::var("USER").unwrap_or_default();
    let line = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    let full = line.lines().map(|l| l.split(':').collect::<Vec<_>>()).find(|l| l[0] == login).and_then(|l| Some(l.get(4)?.split(',').next()?.to_string())).filter(|n| !n.is_empty()).unwrap_or(login);
    full.chars().take(1).flat_map(char::to_uppercase).chain(full.chars().skip(1)).collect()
}
pub fn draw_avatar(a: &App, ui: &mut Ui, b: R, name: &str) {
    let img = avatar(a).and_then(|p| ui.g.icons.get(&p, (b.w * ui.c.s * 1.5) as u32, ui.th.light));
    match img {
        Some(i) => ui.c.image(&i, b, b.w / 2., 1.),
        None => {
            ui.c.gradient(b, b.w / 2., Col::hex(0xa5abb8), Col::hex(0x7f8593));
            ui.text(b, &name.chars().take(1).collect::<String>(), font((b.w * 0.45).round()).semi().color(Col::WHITE), Al::Center);
        }
    }
}

fn sidebar(a: &mut App, ui: &mut Ui, f: &Frame) {
    let th = ui.th;
    let all = f.side;
    match th.kit {
        Kit::Omarchy => {
            ui.c.rect(r(0., 0., f.body.x - 1., ui.h), 0., th.base);
            ui.c.border(all, 0., 2., th.ink.a(0.3));
        }
        _ => ui.c.rect(all, 0., side_color(&th)),
    }
    // Entries: height, room between two, where the name starts
    let (eh, gap, tx): (f32, f32, f32) = match th.kit { Kit::Mac => (32., 2., 37.), Kit::Fluent => (36., 3., 40.), Kit::Gnome => (38., 2., 40.), Kit::Material => (48., 3., 54.), Kit::Omarchy => (27., 0., 32.) };
    let view = if th.kit == Kit::Omarchy { r(f.list.x + 2., f.list.y, f.list.w - 4., f.list.h - 2.) } else { f.list };
    let (ex, ew) = (view.x + if th.kit == Kit::Omarchy { 6. } else { 10. }, view.w - if th.kit == Kit::Omarchy { 12. } else { 20. });
    ui.list(view, |a, dy| {
        a.s.settings.side += dy;
        a.redraw("settings");
    });
    // Kept inside before it is drawn, or it would jump back at the ends
    let (searching, most) = (!a.s.settings.search.text.is_empty(), a.s.settings.side_most);
    a.s.settings.side = a.s.settings.side.clamp(0., most);
    ui.set_clip(Some((view, 0.)));
    // On whole pixels, so letters and shapes move together
    let mut y = ((view.y - a.s.settings.side) * ui.c.s).round() / ui.c.s;
    let top = y;
    ui.from = top;
    let mut chosen = None;
    if searching {
        let n = a.s.settings.found.len();
        for i in 0..n {
            let d = &a.s.settings.found[i];
            let (d, label, sub, place) = (&PAGES[d.page], d.label.clone(), d.row.is_some(), d.place.clone());
            let b = r(ex, y, ew, if sub { eh.max(40.) } else { eh });
            y += b.h + 1.;
            let on = a.s.settings.current == i;
            if on { chosen = Some(b) }
            let over = ui.click(b, move |a| { click_away(a); jump(a, i) });
            entry(ui, b, d.icon, on, over, None);
            let ink = if on && th.kit == Kit::Mac { th.on } else { th.ink };
            if sub {
                ui.text(r(b.x + tx, b.cy() - 17., b.w - tx - 5., 17.), &label, font(13.).color(ink), Al::Left);
                ui.text(r(b.x + tx, b.cy(), b.w - tx - 5., 15.), &place, font(11.).color(ink.a(0.6)), Al::Left);
            } else {
                ui.text(r(b.x + tx, b.y, b.w - tx - 5., b.h), &label, font(13.).color(ink), Al::Left);
            }
        }
        if n == 0 {
            ui.text(r(ex, y + 20., ew, 20.), "No Results", font(13.).color(th.dim()), Al::Center);
        }
    } else {
        // macOS shows who is signed in, above the pages.
        if th.kit == Kit::Mac {
            person(a, ui, r(ex, y, ew, 46.), 36.);
            y += 54.;
        }
        for (i, d) in PAGES.iter().enumerate() {
            if d.parent.is_some() || !visible(a, d) {
                continue;
            }
            if !d.head.is_empty() {
                match th.kit {
                    Kit::Mac | Kit::Omarchy => {
                        y += if y > top { 12. } else { 0. };
                        ui.text(r(ex + 10., y, ew - 10., 22.), d.head, font(11.).semi().color(if th.kit == Kit::Mac { th.dim() } else { th.primary }), Al::Left);
                        y += 24.;
                    }
                    Kit::Gnome if y > top => {
                        ui.line(ex + 6., y + 5., ew - 12.);
                        y += 12.;
                    }
                    _ => y += if y > top { 12. } else { 0. },
                }
            }
            let b = r(ex, y, ew, eh);
            y += eh + gap;
            let on = root(a.s.settings.page) == d.id;
            if on { chosen = Some(b) }
            let id = d.id;
            let over = ui.click(b, move |a| { click_away(a); go(a, id) });
            entry(ui, b, d.icon, on, over, Some(TILES[i % TILES.len()]));
            let f = match (on, th.kit) {
                (true, Kit::Mac) => font(13.).color(th.on),
                (true, Kit::Omarchy) => font(13.).bold().color(th.primary),
                (_, Kit::Material) => font(14.).medium(),
                (true, _) => font(13.).semi(),
                _ => font(13.),
            };
            ui.text(r(b.x + tx, b.y, b.w - tx - 5., b.h), d.name, f, Al::Left);
        }
    }
    ui.from = 0.;
    let s = &mut a.s.settings;
    s.side_most = (y - top + 10. - view.h).max(0.);
    let old = s.side;
    if let (true, Some(b)) = (std::mem::take(&mut s.show_entry), chosen) {
        s.side += (b.bottom() + 8. - view.bottom()).max(0.) + (b.y - view.y).min(0.);
    }
    s.side = s.side.clamp(0., s.side_most);
    if s.side != old {
        ui.again();
    }
    let (side, most) = (s.side, s.side_most);
    if most > 0. && ui.hover(view) {
        let len = (view.h * view.h / (view.h + most)).max(30.);
        ui.c.rect(r(view.right() - 6., view.y + (view.h - len) * side / most, 4., len), 2., th.ink.a(0.25));
    }
    ui.set_clip(None);
    title_bar(ui, r(0., if th.kit == Kit::Fluent { 40. } else { 0. }, f.side.right(), f.search.y.min(52.)));
    match th.kit {
        Kit::Gnome => {
            ui.text(r(0., 0., all.w, 48.), "Settings", font(14.).bold(), Al::Center);
            ui.c.rect(r(all.w - 1., 0., 1., ui.h), 0., th.ink.a(0.1));
        }
        Kit::Fluent => person(a, ui, r(14., 46., 234., 54.), 42.),
        Kit::Omarchy => {
            let t = font(13.).bold().color(th.ink);
            let w = ui.width("macshell", t) + 10.;
            ui.c.rect(r(all.x + 10., all.y - 10., w, 20.), 0., th.base);
            ui.text(r(all.x + 15., all.y - 10., w, 20.), "macshell", t, Al::Left);
            ui.text(r(12., ui.h - 27., ui.w - 24., 20.), "↑↓ page   tab setting   ←→ change   del default   type to search", font(11.).color(th.dim()), Al::Left);
        }
        _ => {}
    }
    search_field(a, ui, f.search, searching);
}
fn search_field(a: &mut App, ui: &mut Ui, sb: R, searching: bool) {
    let th = ui.th;
    let s = &a.s.settings;
    let on = s.focus == Focus::Search;
    match th.kit {
        Kit::Material => {
            ui.c.rect(sb, sb.h / 2., th.ink.a(0.09));
            ui.c.border(sb, sb.h / 2., if on { 2. } else { 0. }, th.primary);
        }
        // A line below that takes the accent
        Kit::Fluent => {
            ui.c.rect(sb, 5., th.ink.a(0.06));
            ui.c.border(sb, 5., 1., th.ink.a(0.1));
            ui.c.rect(r(sb.x + 2., sb.bottom() - 2., sb.w - 4., 2.), 1., if on { th.primary } else { th.ink.a(0.35) });
        }
        Kit::Omarchy => ui.c.rect(r(sb.x, sb.bottom() - 1., sb.w, 1.), 0., if on { th.primary } else { th.ink.a(0.25) }),
        _ => {
            ui.c.rect(sb, 6., th.ink.a(0.06));
            ui.c.border(sb, 6., if on { 2. } else { 1. }, if on { th.primary.a(0.7) } else { th.ink.a(0.08) });
        }
    }
    let input = s.search.clone();
    ui.press(sb, |a, _| { click_away(a); a.s.settings.focus = Focus::Search });
    let left = if th.kit == Kit::Material { 14. } else { 6. };
    ui.glyph(r(sb.x + left, sb.y, 18., sb.h), "search", if th.kit == Kit::Material { 20. } else { 16. }, th.dim());
    ui.input_text(r(sb.x + left + 24., sb.y, sb.w - left - 52., sb.h), &input, if th.kit == Kit::Material { "Search settings" } else { "Search" }, font(13.), on && ui.focused);
    if searching {
        let x = r(sb.right() - 27., sb.cy() - 11., 22., 22.);
        ui.click(x, |a| { a.s.settings.search.clear(); search(a); a.redraw("settings") });
        ui.glyph_filled(x, "cancel", 15., th.dim());
    }
}
/// Who is signed in; leads to the page about the computer
fn person(a: &App, ui: &mut Ui, b: R, size: f32) {
    let (name, dim) = (user_name(), ui.th.dim());
    if ui.click(b, |a| { click_away(a); go(a, "about") }) {
        let c = ui.th.ink.a(0.06);
        ui.c.rect(b, 8., c);
    }
    draw_avatar(a, ui, r(b.x + 6., b.cy() - size / 2., size, size), &name);
    let x = b.x + size + 15.;
    ui.text(r(x, b.cy() - 17., b.right() - x - 4., 18.), &name, font(13.).semi(), Al::Left);
    ui.text(r(x, b.cy() + 1., b.right() - x - 4., 15.), "This computer", font(11.).color(dim), Al::Left);
}
/// Colours of the icon squares in the macOS sidebar
const TILES: [u32; 7] = [0x0a84ff, 0x5e5ce6, 0x8e8e93, 0x30b0c7, 0x34c759, 0xff9500, 0xff375f];
/// One line of the sidebar; `tile` is the colour macOS puts behind its icon
fn entry(ui: &mut Ui, b: R, icon: &str, on: bool, over: bool, tile: Option<u32>) {
    let th = ui.th;
    // Known by their place: at the same one, these two would undo each other forever.
    let (hot, k) = (ui.anim(b, over, 120), ui.anim(r(b.x + 1., b.y, 1., 1.), on, 160));
    let (radius, fill) = match th.kit {
        Kit::Mac => (7., th.primary),
        Kit::Material => (b.h / 2., th.primary.a(0.24)),
        Kit::Gnome => (8., th.ink.a(0.12)),
        Kit::Fluent => (5., th.ink.a(0.08)),
        Kit::Omarchy => (0., th.primary.a(0.14)),
    };
    ui.c.rect(b, radius, th.ink.a(0.07 * hot));
    ui.c.rect(b, radius, fill.a(fill.3 * k));
    match th.kit {
        Kit::Fluent => ui.c.rect(r(b.x, b.cy() - 8. * k, 3., 16. * k), 1.5, th.primary),
        Kit::Omarchy => ui.c.rect(r(b.x, b.y, 3. * k, b.h), 0., th.primary),
        _ => {}
    }
    let at = r(b.x + match th.kit { Kit::Material => 16., Kit::Fluent | Kit::Gnome => 11., _ => 9. }, b.y, 20., b.h);
    let ink = if !on { th.ink.a(0.75) } else if th.kit == Kit::Mac { th.on } else if th.kit == Kit::Gnome { th.ink } else { th.primary };
    match (th.kit, tile) {
        (Kit::Mac, Some(c)) => {
            ui.c.rect(r(at.x, b.cy() - 10., 20., 20.), 5., Col::hex(c));
            ui.glyph_filled(at, icon, 14., Col::WHITE);
        }
        // Each in a round spot, as in the settings of Android
        (Kit::Material, _) => {
            ui.c.rect(at.mid(34., 34.), 17., th.primary.a(0.16).mix(th.primary, k));
            ui.glyph_filled(at, icon, 19., th.primary.mix(th.on, k));
        }
        _ => ui.glyph(at, icon, if th.kit == Kit::Omarchy { 15. } else { 18. }, ink),
    }
}

/// Between the rows, which are a card each
const GAP: f32 = 3.;
const INDENT: f32 = 34.;
fn card(th: &Theme) -> Col {
    th.base.mix(if th.light { Col::WHITE } else { th.ink }, if th.light { 0.75 } else { 0.06 })
}
fn content(a: &mut App, ui: &mut Ui, page: &str, f: &Frame) {
    let th = ui.th;
    let view = f.body;
    let groups = build(a, page);
    ui.list(view, |a, dy| {
        a.s.settings.scroll += dy;
        a.s.settings.drop = None;
        a.redraw("settings");
    });
    // Drawing needs no mask: the toolbar and the sidebar are painted over it.
    ui.clip = Some(view);
    let (x, w) = f.col;
    // Heights first, so the scroll position is right before anything is drawn
    let mut sizes = vec![];
    let (mut y, mut n, mut found) = (4., 0, None);
    for g in &groups {
        if !g.title.is_empty() { y += 26. }
        let mut hs = vec![];
        for row in &g.rows {
            let h = height(a, ui, row, w - if row.under { INDENT } else { 0. }) + GAP;
            if a.s.settings.show == Some(n) { found = Some((y, h)) }
            hs.push(h);
            y += h;
            n += 1;
        }
        let foot = if g.foot.is_empty() { 0. } else { ui.height(&g.foot, font(11.5), w - 28., 0) + 8. };
        y += foot + 18.;
        sizes.push((hs, foot));
    }
    let most = (y + 6. - view.h).max(0.);
    let s = &mut a.s.settings;
    if let Some((t, h)) = found {
        s.scroll = s.scroll.clamp((t + h + 30. - view.h).min(t - 40.), (t - 40.).max(0.));
    }
    s.show = None;
    s.scroll = s.scroll.clamp(0., most);
    let turned = s.turned;
    let scroll = (s.scroll * ui.c.s).round() / ui.c.s;
    let mut y = view.y + 4. - scroll + turned.map_or(0., |t| 14. * ui.tween(&t));
    ui.from = y;
    let mut n = 0;
    for (g, (hs, foot)) in groups.into_iter().zip(sizes) {
        if !g.title.is_empty() {
            let title = match th.kit { Kit::Omarchy => font(12.).bold().color(th.primary), Kit::Material => font(13.).medium().color(th.primary), Kit::Gnome => font(13.).bold(), _ => font(13.).semi() };
            if th.kit == Kit::Omarchy {
                // A box whose edge the title interrupts
                if !g.rows.is_empty() {
                    ui.c.border(r(x, y + 10., w, hs.iter().sum::<f32>() + 14.), 0., 1., th.ink.a(0.28));
                }
                let tw = ui.width(&g.title, title) + 12.;
                ui.c.rect(r(x + 10., y, tw, 20.), 0., th.base);
                ui.text(r(x + 16., y, tw, 20.), &g.title, title, Al::Left);
            } else {
                ui.text(r(x + if th.kit == Kit::Material { 14. } else { 2. }, y, w - 4., 20.), &g.title, title, Al::Left);
            }
            y += 26.;
        } else if th.kit == Kit::Omarchy && !g.rows.is_empty() {
            ui.c.border(r(x, y, w, hs.iter().sum::<f32>() - GAP), 0., 1., th.ink.a(0.28));
        }
        let boxed = matches!(th.kit, Kit::Mac | Kit::Gnome);
        if boxed {
            let all = r(x, y, w, hs.iter().sum::<f32>() - GAP);
            ui.c.rect(all, 10., card(&th));
            ui.c.border(all, 10., 1., th.ink.a(0.08));
        }
        let rows = g.rows.len();
        for (i, (row, h)) in g.rows.into_iter().zip(hs).enumerate() {
            let d = if row.under { INDENT } else { 0. };
            let b = r(x + d, y, w - d, h - GAP);
            if b.bottom() > view.y && b.y < view.bottom() {
                match th.kit {
                    Kit::Mac | Kit::Gnome => if i + 1 < rows {
                        ui.line(x + 14., b.bottom() + 1., w - 28.);
                    },
                    Kit::Material => ui.c.rect(b, 12., th.raised),
                    Kit::Fluent => {
                        ui.c.rect(b, 6., card(&th));
                        ui.c.border(b, 6., 1., th.ink.a(0.07));
                    }
                    Kit::Omarchy => if ui.hover(b) {
                        ui.c.rect(b.inset(2.), 0., th.ink.a(0.05));
                    },
                }
                draw_row(a, ui, n, &row, b);
            }
            y += h;
            n += 1;
        }
        if foot > 0. {
            ui.para(x + 2., y + 5., w - 28., &g.foot, font(11.5).color(th.dim()), 0, Al::Left);
        }
        y += foot + 18.;
    }
    ui.from = 0.;
    if most > 0. {
        let s = a.s.settings.scroll;
        let track = view.h - 8.;
        let len = (track * view.h / (view.h + most)).max(36.);
        ui.c.rect(r(view.right() - 9., view.y + 4. + (track - len) * s / most, 5., len), 2.5, th.ink.a(0.25));
    }
}
fn height(a: &App, ui: &mut Ui, row: &Row, w: f32) -> f32 {
    match &row.kind {
        Kind::Custom(h, _) => h(a, w),
        Kind::Order(l, _) => l.len().max(1) as f32 * 34. + 12.,
        Kind::Tiles(l, _, size, ..) => {
            let (_, lines) = tile_grid(l.len(), size.0, w);
            lines as f32 * (size.1 + 34.) + 14.
        }
        _ if row.note.is_empty() => 42.,
        // A switch leaves the text all the width `draw_row` allows, a slider the least.
        k => 30. + ui.height(&row.note, font(11.5), w * match k { Kind::Switch(..) => 0.62, Kind::Slide { .. } | Kind::Choice(..) => 0.42, _ => 0.55 }, 0).max(15.) + 6.,
    }
}
fn tile_grid(n: usize, tw: f32, w: f32) -> (usize, usize) {
    let cols = (((w - 16.) / (tw + 14.)) as usize).clamp(1, n.max(1));
    (cols, n.div_ceil(cols))
}
fn draw_row(a: &mut App, ui: &mut Ui, n: usize, row: &Row, b: R) {
    let th = ui.th;
    let hits = ui.hits.len();
    if let Some((_, t)) = a.s.settings.flash.filter(|f| f.0 == n) {
        let k = ui.tween(&t);
        ui.c.rect(b, 6., th.primary.a(0.3 * k));
    }
    let focused = a.s.settings.focus == Focus::Row(n) && ui.focused;
    if focused {
        ui.c.border(b, 6., 2., th.primary.a(0.7));
    }
    let mut inner = b;
    if let Some((open, f)) = &row.fold {
        // Below the control, which keeps its own clicks
        let f = act(f, None);
        if ui.click(b, move |a| f(a, ())) {
            ui.c.rect(b, 6., th.ink.a(0.04));
        }
        inner.w -= 28.;
        ui.glyph(r(b.right() - 34., b.y, 20., b.h), if *open { "expand_less" } else { "expand_more" }, 20., th.dim());
    }
    let (full, left) = control(a, ui, n, row, inner, focused);
    if !full {
        let mut x = b.x + 14.;
        if let Some(g) = &row.icon {
            ui.glyph(r(x, b.cy() - 11., 22., 22.), g, 20., th.ink.a(0.8));
            x += 36.;
        }
        let mut w = left - x - 12.;
        if let Some(u) = row.undo.as_ref().filter(|u| !row.off && u.changed(a)).cloned() {
            // Right after the name, where nothing has to make room for it
            let lw = ui.width(&row.label, font(13.)).min(w - 24.);
            let y = if row.note.is_empty() { b.cy() } else { b.y + 17. };
            let then = row.then;
            ui.icon_button(r(x + lw + 5., y - 11., 22., 22.), "undo", 15., true, move |a| {
                click_away(a);
                take_back(a, &u, then);
            });
            if !row.note.is_empty() {
                ui.para(x, b.y + 27., w.min(b.w * 0.62), &row.note, font(11.5).color(th.dim()), 0, Al::Left);
            }
            w = lw + 1.;
            let y = if row.note.is_empty() { b.y } else { b.y + 8. };
            ui.text(r(x, y, w, if row.note.is_empty() { b.h } else { 18. }), &row.label, font(13.), Al::Left);
        } else if row.note.is_empty() {
            ui.text(r(x, b.y, w, b.h), &row.label, font(13.), Al::Left);
        } else {
            ui.text(r(x, b.y + 8., w, 18.), &row.label, font(13.), Al::Left);
            ui.para(x, b.y + 27., w.min(b.w * 0.62), &row.note, font(11.5).color(th.dim()), 0, Al::Left);
        }
    }
    if row.off {
        ui.hits.truncate(hits);
        ui.c.rect(b, 6., card(&th).a(0.6));
    }
}
/// Runs what a control does, and what follows it
fn act<T: 'static>(f: &Do<T>, then: Option<fn(&mut App)>) -> impl Fn(&mut App, T) + 'static {
    let f = f.clone();
    move |a, v| {
        click_away(a);
        f(a, v);
        if let Some(t) = then {
            t(a);
        }
        a.redraw("settings");
    }
}
/// Draws the right side of a row; whether it fills the whole row, and where it starts
fn control(a: &mut App, ui: &mut Ui, n: usize, row: &Row, b: R, focused: bool) -> (bool, f32) {
    let th = ui.th;
    let right = b.right() - 14.;
    let f13 = font(13.);
    match &row.kind {
        Kind::Text(s) => {
            let w = ui.width(s, f13).min(b.w * 0.62) + 2.;
            ui.text(r(right - w, b.y, w, b.h), s, f13.color(th.dim()), Al::Right);
            (false, right - w)
        }
        Kind::Switch(on, f) => {
            let (f, on) = (act(f, row.then), *on);
            ui.switch(right - 38., b.cy() - 11., on, move |a| f(a, !on));
            (false, right - 38.)
        }
        Kind::Slide { v, range, shown, live, f } => {
            let (lo, hi, st) = *range;
            let now = a.s.settings.sliding.as_ref().filter(|s| s.0 == row.label).map_or(*v, |s| s.1);
            let w = (b.w * 0.36).clamp(120., 260.);
            let s = r(right - w, b.cy() - 11., w, 22.);
            let (f, live, label) = (act(f, row.then), *live, row.label.clone());
            let at = ((now - lo) / (hi - lo)).clamp(0., 1.);
            let knob = ui.slider_look(s, at);
            ui.slide_area(s, at, knob, move |a, k, done| {
                let v = (lo + ((k * (hi - lo)) / st).round() * st).clamp(lo, hi);
                let moved = a.s.settings.sliding.as_ref().is_none_or(|s| s.1 != v);
                a.s.settings.sliding = (!done).then(|| (label.clone(), v));
                if if live { moved || done } else { done } {
                    f(a, v);
                }
                a.redraw("settings");
            });
            // Scrolling the page must not change what passes under the pointer.
            ui.hits.pop();
            let text = shown(now);
            let tw = ui.width(&text, font(12.)).max(40.) + 2.;
            ui.text(r(s.x - tw - 10., b.y, tw, b.h), &text, font(12.).color(th.dim()), Al::Right);
            (false, s.x - tw - 10.)
        }
        Kind::Choice(names, at, f) => {
            let ws: Vec<f32> = names.iter().take(6).map(|s| ui.width(s, f13) + 22.).collect();
            let total: f32 = ws.iter().sum();
            if row.icons.is_empty() && names.len() <= 5 && total < b.w * 0.6 {
                let s = r(right - total - 4., b.cy() - 13., total + 4., 26.);
                ui.c.border(s, 6., 1., th.ink.a(0.18));
                let mut x = s.x + 2.;
                for (i, (name, w)) in names.iter().zip(&ws).enumerate() {
                    let p = r(x, s.y + 2., *w, 22.);
                    x += w;
                    let f = act(f, row.then);
                    let over = ui.click(p, move |a| f(a, i));
                    if *at == Some(i) {
                        ui.c.rect(p, 4., th.primary.a(0.24));
                    } else if over {
                        ui.c.rect(p, 4., th.ink.a(0.06));
                    }
                    ui.text(p, name, if *at == Some(i) { f13.medium() } else { f13 }, Al::Center);
                }
                return (false, s.x);
            }
            let name = at.and_then(|i| names.get(i)).map_or("Choose…", |s| s);
            let pic = if row.icons.is_empty() { 0. } else { 26. };
            let w = (ui.width(name, f13) + 40. + pic).clamp(90., b.w * 0.55);
            let p = r(right - w, b.cy() - 13., w, 26.);
            // Opened with the keyboard: now its place is known.
            if focused {
                if let Some(d) = a.s.settings.drop.as_mut().filter(|d| d.at.w == 0.) {
                    d.at = p;
                }
            }
            let (names, icons, chosen, f) = (names.clone(), row.icons.clone(), *at, Rc::new(act(f, row.then)) as Do<usize>);
            let shown = at.and_then(|i| icons.get(i)).cloned();
            let over = ui.press(p, move |a, _| {
                click_away(a);
                let y = chosen.unwrap_or(0) as f32 * DROP;
                a.s.settings.drop = Some(Drop { at: p, names: names.clone(), icons: icons.clone(), chosen, current: None, scroll: (y - DROP_MOST / 2.).max(0.), f: f.clone(), typed: String::new() });
            });
            ui.c.rect(p, 6., th.ink.a(if over { 0.12 } else { 0.06 }));
            ui.c.border(p, 6., 1., th.ink.a(0.18));
            if let Some(i) = shown {
                app_icon(ui, r(p.x + 9., p.y + 4., 18., 18.), &i, th.ink);
            }

            ui.text(r(p.x + 11. + pic, p.y, p.w - 36. - pic, p.h), name, f13, Al::Left);
            ui.glyph(r(p.right() - 24., p.y, 18., p.h), "expand_more", 18., th.dim());
            (false, p.x)
        }
        Kind::Buttons(l) => {
            let mut x = right;
            let sub = a.s.settings.sub;
            for (i, (name, prominent, f)) in l.iter().enumerate().rev() {
                let w = ui.button_width(name);
                x -= w;
                let f = act(f, row.then);
                let p = r(x, b.cy() - 13., w, 26.);
                ui.button(p, name, *prominent, true, move |a| f(a, ()));
                if focused && l.len() > 1 && sub == i {
                    ui.c.border(p.inset(-2.), 9., 2., th.primary.a(0.8));
                }
                x -= 8.;
            }
            (false, x + 8.)
        }
        Kind::Field { id, value, hint, secret, .. } => {
            let w = (b.w * 0.42).clamp(130., 260.);
            let p = r(right - w, b.cy() - 14., w, 28.);
            let on = a.s.settings.focus == Focus::Field(id.clone());
            let shown = if on { a.s.settings.field.clone() } else { Input { from: None, secret: *secret, ..Input::new(value) } };
            let (id, value, secret) = (id.clone(), value.clone(), *secret);
            ui.input(p, &shown, hint, on && ui.focused, move |a| if a.s.settings.focus != Focus::Field(id.clone()) {
                click_away(a);
                edit(a, id.clone(), &value, secret);
            });
            (false, p.x)
        }
        Kind::Dots(l, at, f) => {
            let step = 26.;
            let x0 = right - l.len() as f32 * step + (step - 18.);
            for (i, c) in l.iter().enumerate() {
                let d = r(x0 + i as f32 * step, b.cy() - 9., 18., 18.);
                ui.c.rect(d, 9., *c);
                ui.c.border(d, 9., 1., th.ink.a(0.18));
                if *at == Some(i) {
                    ui.c.border(d.inset(-3.), 12., 2., c.mix(th.ink, 0.25));
                    ui.c.rect(d.mid(7., 7.), 3.5, Col::WHITE);
                }
                let f = act(f, row.then);
                ui.click(d.inset(-4.), move |a| f(a, i));
            }
            (false, x0)
        }
        Kind::Tiles(names, at, size, draw, f) => {
            let (cols, _) = tile_grid(names.len(), size.0, b.w);
            let step = (b.w - 16.) / cols as f32;
            for (i, name) in names.iter().enumerate() {
                let t = r(b.x + 8. + (i % cols) as f32 * step + (step - size.0) / 2., b.y + 12. + (i / cols) as f32 * (size.1 + 34.), size.0, size.1);
                draw(a, ui, t, i);
                let on = *at == Some(i);
                if on {
                    ui.c.border(t.inset(-3.), 12., 2.5, th.primary);
                }
                ui.text(r(t.x - 7., t.bottom() + 5., t.w + 14., 18.), name, if on { font(12.).semi() } else { font(12.) }, Al::Center);
                let f = act(f, row.then);
                ui.click(r(t.x, t.y, t.w, t.h + 22.), move |a| f(a, i));
            }
            (true, b.x)
        }
        Kind::Order(l, f) => {
            order(a, ui, n, row, b, l, f, focused);
            (true, b.x)
        }
        Kind::Link(value, f) => {
            let f = act(f, row.then);
            if ui.click(b, move |a| f(a, ())) {
                ui.c.rect(b, 6., th.ink.a(0.05));
            }
            ui.glyph(r(right - 14., b.y, 16., b.h), "chevron_right", 18., th.ink.a(0.4));
            let w = ui.width(value, f13) + 2.;
            ui.text(r(right - 18. - w, b.y, w, b.h), value, f13.color(th.dim()), Al::Right);
            (false, right - 18. - w)
        }
        Kind::Custom(_, draw) => {
            draw(a, ui, b);
            (true, b.x)
        }
    }
}
#[allow(clippy::too_many_arguments)]
fn order(a: &mut App, ui: &mut Ui, n: usize, row: &Row, b: R, l: &[(String, String, String)], f: &Do<Vec<String>>, focused: bool) {
    let th = ui.th;
    let line = 34.;
    let area = r(b.x + 6., b.y + 6., b.w - 12., l.len() as f32 * line);
    if l.is_empty() {
        return ui.text(b, "Nothing here", font(13.).color(th.dim()), Al::Center);
    }
    let drag = a.s.settings.drag.clone().filter(|d| d.0 == row.label && d.1 < l.len());
    let slot = |y: f32| (((y - area.y) / line).floor().max(0.) as usize).min(l.len() - 1);
    let mut at: Vec<usize> = (0..l.len()).collect();
    if let Some((_, from, y)) = &drag {
        let i = at.remove(*from);
        at.insert(slot(*y), i);
    }
    let (key, count, y0) = (row.label.clone(), l.len(), area.y);
    let ids: Vec<String> = l.iter().map(|i| i.0.clone()).collect();
    let (go, all) = (act(f, row.then), ids.clone());
    ui.on(area, move |a, e| {
        let slot = |y: f32| (((y - y0) / line).floor().max(0.) as usize).min(count - 1);
        match e.what {
            What::Press(1) => { click_away(a); a.s.settings.drag = Some((key.clone(), slot(e.y), e.y)) }
            What::Drag => if let Some(d) = &mut a.s.settings.drag { d.2 = e.y },
            What::Release(1, _) => if let Some((_, from, y)) = a.s.settings.drag.take() {
                let mut l = all.clone();
                let i = l.remove(from);
                l.insert(slot(y), i);
                if l != all { go(a, l) }
            },
            _ => return,
        }
        a.redraw("settings");
    });
    let mut at: Vec<(usize, usize)> = at.into_iter().enumerate().collect();
    // The held one on top
    at.sort_by_key(|x| drag.as_ref().is_some_and(|d| d.1 == x.1));
    for (pos, i) in at {
        let (_, name, icon) = &l[i];
        let mut e = r(area.x, area.y + pos as f32 * line, area.w, line);
        let held = drag.as_ref().is_some_and(|d| d.1 == i);
        if let (true, Some(d)) = (held, &drag) {
            e.y = (d.2 - line / 2.).clamp(area.y, area.bottom() - line);
        }
        if held {
            ui.c.shadow(e, 7., 8., 2., 0.3);
            ui.c.rect(e, 7., if th.light { Col::WHITE } else { th.raised.mix(th.ink, 0.08) });
        }
        if held || ui.hover(e) || (focused && a.s.settings.sub == i) {
            ui.c.rect(e, 7., th.ink.a(if held { 0.14 } else { 0.06 }));
        }
        ui.glyph(r(e.x + 6., e.y, 18., line), "drag_indicator", 17., th.ink.a(0.35));
        let ib = r(e.x + 30., e.y + 6., 22., 22.);
        match icon.strip_prefix("material:") {
            Some(g) => ui.glyph(ib, g, 18., th.ink.a(0.8)),
            None => drop(ui.icon(ib, icon, 1.)),
        }
        ui.text(r(e.x + 62., e.y, e.w - 100., line), name, font(13.), Al::Left);
        let x = r(e.right() - 30., e.y + 5., 24., 24.);
        let (go, mut rest) = (act(f, row.then), ids.clone());
        rest.remove(i);
        if ui.click(x, move |a| go(a, rest.clone())) {
            ui.c.rect(x, 12., th.ink.a(0.12));
        }
        ui.glyph(x, "remove", 17., th.red);
    }
    let _ = n;
}

fn app_icon(ui: &mut Ui, b: R, name: &str, ink: Col) {
    if !ui.icon(b, name, 1.) {
        ui.glyph(b, "apps", b.w, ink);
    }
}
/// The open list of a choice, over everything else
fn dropdown(a: &mut App, ui: &mut Ui) {
    ui.press(ui.all(), |a, _| {
        a.s.settings.drop = None;
        a.redraw("settings");
    });
    ui.scroll(ui.all(), |_, _| {});
    let Some(d) = &a.s.settings.drop else { return };
    let (names, icons, chosen, current, at) = (d.names.clone(), d.icons.clone(), d.chosen, d.current, d.at);
    let pic = if icons.is_empty() { 0. } else { 26. };
    // Measuring a long list for each frame is slow, and some name in it is wide anyway.
    let w = if names.len() > 60 { 320. } else { names.iter().map(|s| ui.width(s, font(13.))).fold(at.w - 40., f32::max).min(320.) } + 48. + pic;
    let full = names.len() as f32 * DROP + 12.;
    let h = full.min(DROP_MOST).min(ui.h - 20.);
    // Below the button, or above it when there is more room
    let y = if at.bottom() + 4. + h > ui.h - 10. && at.y > ui.h / 2. { at.y - 4. - h } else { at.bottom() + 4. };
    let y = y.clamp(10., (ui.h - h - 10.).max(10.));
    let b = r((at.right() - w).max(frame(&ui.th, ui.w, ui.h).body.x + 6.), y, w, h);
    let scroll = d.scroll.clamp(0., (full - h).max(0.));
    let th = ui.th;
    ui.c.shadow(b, 10., 20., 6., if th.light { 0.22 } else { 0.5 });
    ui.c.rect(b, 10., th.raised);
    ui.c.border(b, 10., th.line.max(1.), th.edge);
    ui.press(b, |_, _| {});
    ui.list(b, move |a, dy| {
        if let Some(d) = &mut a.s.settings.drop {
            d.scroll = (scroll + dy).max(0.);
        }
        a.redraw("settings");
    });
    ui.set_clip(Some((b.inset(1.), 9.)));
    for (i, name) in names.iter().enumerate() {
        let e = r(b.x + 6., b.y + 6. + i as f32 * DROP - scroll, w - 12., DROP);
        if e.bottom() < b.y || e.y > b.bottom() {
            continue;
        }
        let over = ui.click(e, move |a| drop_choose(a, i));
        let sel = if current.is_some() { current == Some(i) } else { over };
        if sel {
            ui.c.rect(e, 4., th.primary);
        }
        let ink = if sel { th.on } else { th.ink };
        if chosen == Some(i) {
            ui.glyph(r(e.x + 4., e.y, 18., DROP), "check", 15., ink);
        }
        if let Some(n) = icons.get(i) {
            app_icon(ui, r(e.x + 26., e.y + 4., 18., 18.), n, ink);
        }
        ui.text(r(e.x + 26. + pic, e.y, e.w - 32. - pic, DROP), name, font(13.).color(ink), Al::Left);
    }
    ui.set_clip(None);
}

#[cfg(test)]
mod tests {
    #[test]
    fn hours() {
        let night = |h: i64| super::within(h * 60, 1320, 420);
        assert_eq!([21, 22, 0, 6, 7].map(night), [false, true, true, true, false]);
        assert!(super::within(600, 540, 1020) && !super::within(1020, 540, 1020));
    }
}
