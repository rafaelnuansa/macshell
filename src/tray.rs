//! Status icons of apps (StatusNotifierItem) and their menus (com.canonical.dbusmenu)
use crate::{app::{App, Tx}, bar, dbus, gfx::*, menu, ui::*};
use std::{collections::HashMap, path::{Path, PathBuf}, sync::{Arc, Mutex}};
use tiny_skia::Pixmap;
use zbus::{Message, blocking::{Connection, fdo::DBusProxy}, fdo::{RequestNameFlags, RequestNameReply}, message::Header, names::BusName, object_server::SignalEmitter, zvariant::{OwnedValue, Value}};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";

/// Where an item lives: the connection (":1.23") and the object
#[derive(Clone, PartialEq, Debug)]
struct Id {
    owner: String,
    path: String,
}
#[derive(Default)]
struct Look {
    passive: bool,
    /// Icon name or file
    icon: String,
    /// Used when there is no such icon
    pixels: Option<Pixmap>,
    /// One colour: painted in the colour of the text
    symbolic: bool,
    menu: Option<String>,
    menu_only: bool,
    /// What the app calls itself, for the settings: an id that stays, and a name
    key: String,
    name: String,
}
struct Item {
    id: Id,
    /// None until the app has answered
    look: Option<Look>,
    /// Being asked, and asked to look again after that
    busy: bool,
    again: bool,
}
#[derive(Default)]
pub struct State {
    items: Vec<Item>,
    /// Those in the drawer show
    drawer: bool,
    /// The open menu: its item, all its entries, and the submenus opened so far
    open: Option<Id>,
    tree: Node,
    path: Vec<i32>,
    /// Where to open it once the app has sent it: output and x
    at: Option<(String, f32)>,
    /// The item that was clicked, whose menu opens if it does nothing else
    fallback: Option<(Id, String, f32)>,
}

// ---- the watcher: the list of items all trays and apps share
/// Registered services as the bus knows them ("name/path"), with their owner
type Names = Arc<Mutex<Vec<(String, Id)>>>;
struct Watcher {
    names: Names,
    tx: Tx,
}
#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(&self, service: &str, #[zbus(header)] h: Header<'_>, #[zbus(signal_emitter)] e: SignalEmitter<'_>) {
        let Some(owner) = h.sender().map(|s| s.to_string()) else { return };
        // Some apps send their name, others just the path of the object.
        let (name, path) = if service.starts_with('/') { (owner.as_str(), service) } else { split(service) };
        let id = Id { owner: owner.clone(), path: path.into() };
        let full = format!("{name}{path}");
        if enlist(&self.names, &self.tx, &full, id) {
            let _ = Self::status_notifier_item_registered(&e, &full).await;
        }
    }
    fn register_status_notifier_host(&self, _service: &str) {}
    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.names.lock().unwrap().iter().map(|n| n.0.clone()).collect()
    }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
    #[zbus(signal)]
    async fn status_notifier_item_registered(e: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn status_notifier_item_unregistered(e: &SignalEmitter<'_>, service: &str) -> zbus::Result<()>;
}
/// False when it is there already
fn enlist(names: &Names, tx: &Tx, full: &str, id: Id) -> bool {
    let mut n = names.lock().unwrap();
    if n.iter().any(|n| n.1 == id) {
        return false;
    }
    n.push((full.into(), id.clone()));
    tx.send(move |a| add(a, id))
}
/// Not every app registers again with a new watcher, but most can be told by their names.
fn adopt(c: &Connection, names: &Names, tx: &Tx) {
    let all = DBusProxy::new(c).and_then(|d| Ok(d.list_names()?)).unwrap_or_default();
    for n in all.iter().map(|n| n.as_str()).filter(|n| n.starts_with("org.kde.StatusNotifierItem-") || n.starts_with("org.freedesktop.StatusNotifierItem-")) {
        if let Some(id) = resolve(c, n) {
            enlist(names, tx, &format!("{n}{}", id.path), id);
        }
    }
}
fn split(service: &str) -> (&str, &str) {
    match service.find('/') {
        Some(i) => service.split_at(i),
        None => (service, "/StatusNotifierItem"),
    }
}

pub fn start(a: &mut App) {
    let Some(c) = a.s.dbus.session.clone() else { return };
    let tx = a.tx.clone();
    std::thread::spawn(move || if let Err(e) = setup(&c, &tx) { eprintln!("tray: {e}") });
}
fn setup(c: &Connection, tx: &Tx) -> zbus::Result<()> {
    let names = Names::default();
    c.object_server().at("/StatusNotifierWatcher", Watcher { names: names.clone(), tx: tx.clone() })?;
    let me = c.unique_name().map(|n| n.to_string()).unwrap_or_default();
    let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());

    // Apps that quit, and another shell's watcher that comes or goes
    let (c2, me2, n2) = (c.clone(), me.clone(), names.clone());
    dbus::watch(c, tx, "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'", move |tx, m| {
        let Ok((name, old, new)) = m.body().deserialize::<(String, String, String)>() else { return true };
        if name == WATCHER {
            if !old.is_empty() && old != me2 {
                tx.send(|a| { a.s.tray.items.clear(); a.redraw("bar") });
            }
            if new == me2 {
                adopt(&c2, &n2, tx);
            } else if !new.is_empty() {
                foreign(&c2, tx);
            }
        } else if new.is_empty() {
            gone(&c2, &n2, &old);
            tx.send(move |a| remove(a, |i| i.owner == old));
        }
        true
    });
    dbus::watch(c, tx, "type='signal',interface='org.kde.StatusNotifierWatcher'", {
        let c = c.clone();
        move |tx, m| {
            if sender(m) == me {
                return true;
            }
            let Ok(s) = m.body().deserialize::<String>() else { return true };
            match m.header().member().map(|m| m.as_str()) {
                Some("StatusNotifierItemRegistered") => if let Some(id) = resolve(&c, &s) { tx.send(move |a| add(a, id)); },
                Some("StatusNotifierItemUnregistered") => if let Some(id) = resolve(&c, &s) { tx.send(move |a| remove(a, |i| *i == id)); },
                _ => {}
            }
            true
        }
    });
    dbus::watch(c, tx, "type='signal',interface='org.kde.StatusNotifierItem'", |tx, m| {
        let id = Id { owner: sender(m), path: m.header().path().map(|p| p.to_string()).unwrap_or_default() };
        tx.send(move |a| look(a, &id))
    });
    dbus::watch(c, tx, "type='signal',interface='com.canonical.dbusmenu'", |tx, m| {
        let owner = sender(m);
        tx.send(move |a| if a.s.tray.open.as_ref().is_some_and(|i| i.owner == owner) { fetch(a, 0) })
    });

    // Waits in line when another shell has the name already, and uses that one until then.
    let mine = c.request_name_with_flags(WATCHER, RequestNameFlags::AllowReplacement.into())? == RequestNameReply::PrimaryOwner;
    c.request_name(host)?;
    if mine { adopt(c, &names, tx) } else { foreign(c, tx) }
    Ok(())
}
fn sender(m: &Message) -> String {
    m.header().sender().map(|s| s.to_string()).unwrap_or_default()
}
/// Takes the items of another shell's watcher.
fn foreign(c: &Connection, tx: &Tx) {
    let owner = DBusProxy::new(c).and_then(|d| Ok(d.get_name_owner(BusName::try_from(WATCHER)?)?.to_string()));
    if owner.is_err() || owner.ok().as_deref() == c.unique_name().map(|n| n.as_str()) {
        return;
    }
    let _ = c.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierHost", &format!("org.kde.StatusNotifierHost-{}", std::process::id()));
    let list = c.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some("org.freedesktop.DBus.Properties"), "Get", &(WATCHER, "RegisteredStatusNotifierItems"));
    let list = list.ok().and_then(|m| Vec::<String>::try_from(m.body().deserialize::<OwnedValue>().ok()?).ok()).unwrap_or_default();
    for id in list.iter().filter_map(|s| resolve(c, s)) {
        tx.send(move |a| add(a, id));
    }
}
fn resolve(c: &Connection, service: &str) -> Option<Id> {
    let (name, path) = split(service);
    let owner = if name.starts_with(':') { name.to_string() } else { DBusProxy::new(c).ok()?.get_name_owner(BusName::try_from(name).ok()?).ok()?.to_string() };
    Some(Id { owner, path: path.into() })
}
fn gone(c: &Connection, names: &Names, owner: &str) {
    let mut out = vec![];
    names.lock().unwrap().retain(|n| {
        let keep = n.1.owner != owner;
        if !keep { out.push(n.0.clone()) }
        keep
    });
    for s in out {
        let _ = c.emit_signal(None::<&str>, "/StatusNotifierWatcher", WATCHER, "StatusNotifierItemUnregistered", &s);
    }
}

// ---- items
fn add(a: &mut App, id: Id) {
    if !a.s.tray.items.iter().any(|i| i.id == id) {
        a.s.tray.items.push(Item { id: id.clone(), look: None, busy: false, again: false });
        look(a, &id);
    }
}
fn remove(a: &mut App, f: impl Fn(&Id) -> bool) {
    let n = a.s.tray.items.len();
    a.s.tray.items.retain(|i| !f(&i.id));
    if a.s.tray.items.len() != n {
        if a.s.tray.open.as_ref().is_some_and(&f) && menu::is_open(a, "tray") {
            a.close_popup();
        }
        a.redraw("bar");
    }
}
/// Asks the app how its item looks now. An app that animates its icon is asked once at a time.
fn look(a: &mut App, id: &Id) {
    let px = a.wins.iter().filter(|w| w.spec.name == "bar").map(|w| (SIZE * w.scale).round() as u32).max().unwrap_or(SIZE as u32);
    let Some(c) = a.s.dbus.session.clone() else { return };
    let Some(i) = a.s.tray.items.iter_mut().find(|i| i.id == *id) else { return };
    if i.busy {
        i.again = true;
        return;
    }
    i.busy = true;
    let id = id.clone();
    a.bg(move || (ask(&c, &id, px), id), |a, (l, id)| {
        let Some(i) = a.s.tray.items.iter_mut().find(|i| i.id == id) else { return };
        i.busy = false;
        if l.is_some() {
            i.look = l;
        }
        if std::mem::take(&mut i.again) {
            look(a, &id);
        }
        a.redraw("bar");
    });
}
type Pixels = Vec<(i32, i32, Vec<u8>)>;
fn ask(c: &Connection, id: &Id, px: u32) -> Option<Look> {
    let m = c.call_method(Some(id.owner.as_str()), id.path.as_str(), Some("org.freedesktop.DBus.Properties"), "GetAll", &ITEM).ok()?;
    let mut p: HashMap<String, OwnedValue> = m.body().deserialize().ok()?;
    let status = text(&p, "Status");
    let mut names = vec![("IconName", "IconPixmap")];
    if status == "NeedsAttention" {
        names.insert(0, ("AttentionIconName", "AttentionIconPixmap"));
    }
    let mut l = Look { passive: status == "Passive", menu_only: p.get("ItemIsMenu").and_then(|v| bool::try_from(v).ok()) == Some(true), ..Look::default() };
    (l.key, l.name) = (text(&p, "Id"), text(&p, "Title"));
    if l.name.is_empty() {
        l.name = l.key.clone();
    }
    l.menu = p.get("Menu").and_then(|v| match &**v {
        Value::ObjectPath(o) => Some(o.to_string()),
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }).filter(|m| m.len() > 1 && m != "/NO_DBUSMENU");
    for (name, pixmap) in names {
        l.icon = text(&p, name);
        l.pixels = p.remove(pixmap).and_then(|v| Pixels::try_from(v).ok()).and_then(|v| pixels(v, px));
        if !l.icon.is_empty() || l.pixels.is_some() {
            break;
        }
    }
    let own = text(&p, "IconThemePath");
    if !l.icon.is_empty() && !l.icon.starts_with('/') {
        if let Some(f) = (!own.is_empty()).then(|| find(Path::new(&own), &l.icon, 0)).flatten() {
            l.icon = f.to_string_lossy().into();
        } else if l.icon.ends_with("-symbolic") {
            if let Some(f) = symbolic(&l.icon) {
                l.icon = f.to_string_lossy().into();
            }
        }
    }
    l.symbolic = l.icon.contains("-symbolic");
    if l.symbolic && l.icon.starts_with('/') {
        l.pixels = load(Path::new(&l.icon), px, px, false);
    }
    Some(l)
}
fn text(p: &HashMap<String, OwnedValue>, k: &str) -> String {
    p.get(k).and_then(|v| <&str>::try_from(v).ok()).unwrap_or("").into()
}
/// An app's own folder of icons: flat, or laid out like an icon theme
fn find(dir: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let file = ["", ".svg", ".png"].iter().map(|e| dir.join(format!("{name}{e}"))).find(|p| p.is_file());
    file.or_else(|| {
        let subs = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| depth < 4 && p.is_dir());
        subs.filter_map(|p| find(&p, name, depth + 1)).next()
    })
}
/// `Icons` leaves out symbolic icons.
fn symbolic(name: &str) -> Option<PathBuf> {
    let home = crate::sys::home();
    let themes = [format!("{home}/.local/share/icons/{}/symbolic", crate::icons::DARK), format!("{home}/.local/share/icons/hicolor/symbolic"), "/usr/share/icons/hicolor/symbolic".into(), "/usr/share/icons/Adwaita/symbolic".into(), "/usr/share/icons/breeze/status".into()];
    themes.iter().find_map(|t| find(Path::new(t), name, 1))
}
/// The best size, as an image of `px`. The data is ARGB, highest byte first.
fn pixels(mut v: Pixels, px: u32) -> Option<Pixmap> {
    v.retain(|p| p.0 > 0 && p.1 > 0 && p.2.len() == p.0 as usize * p.1 as usize * 4);
    v.sort_by_key(|p| p.0);
    let i = v.iter().position(|p| p.0 as u32 >= px).or(v.len().checked_sub(1))?;
    let (w, h, mut d) = v.swap_remove(i);
    d.chunks_exact_mut(4).for_each(|c| c.rotate_left(1));
    let mut img = image::RgbaImage::from_raw(w as u32, h as u32, d)?;
    let big = w.max(h) as u32;
    if big > px {
        let k = |v: i32| (v as u32 * px / big).max(1);
        img = image::imageops::resize(&img, k(w), k(h), image::imageops::FilterType::CatmullRom);
    }
    Some(from_rgba(img))
}

/// Calls a method of the item without waiting for the answer
fn call(a: &App, id: &Id, f: impl Fn(&Connection, &Id) -> zbus::Result<Message> + Send + 'static, failed: fn(&mut App, Id)) {
    if let Some(c) = a.s.dbus.session.clone() {
        let id = id.clone();
        a.bg(move || (f(&c, &id).is_ok(), id), move |a, (ok, id)| if !ok { failed(a, id) });
    }
}
fn method(a: &App, id: &Id, name: &'static str, x: i32, failed: fn(&mut App, Id)) {
    call(a, id, move |c, i| c.call_method(Some(i.owner.as_str()), i.path.as_str(), Some(ITEM), name, &(x, bar::height() as i32)), failed);
}

// ---- the bar
const SIZE: f32 = 17.;
/// Draws itself in the bar, ending at `right`; returns where it starts.
/// Id, name and place ("bar", "drawer" or "hidden") of every app that has an icon
pub fn apps(a: &App) -> Vec<(String, String, &'static str)> {
    let mut l: Vec<_> = a.s.tray.items.iter().filter_map(|i| i.look.as_ref()).filter(|l| !l.key.is_empty()).map(|l| (l.key.clone(), l.name.clone(), place(a, l))).collect();
    l.sort_by_key(|x| x.1.to_lowercase());
    l.dedup_by(|x, y| x.0 == y.0);
    l
}
fn place(a: &App, l: &Look) -> &'static str {
    match a.store.get("tray", "apps")[&l.key].as_str() {
        Some("bar") => "bar",
        Some("drawer") => "drawer",
        Some("hidden") => "hidden",
        _ => if a.store.bool("tray", "fold", false) { "drawer" } else { "bar" },
    }
}
pub fn put(a: &mut App, key: &str, to: &str) {
    let mut m = a.store.get("tray", "apps").as_object().cloned().unwrap_or_default();
    m.insert(key.into(), to.into());
    a.set("tray", "apps", m.into());
    a.redraw("bar");
}
pub fn bar_item(a: &mut App, ui: &mut Ui, right: f32) -> f32 {
    let open = menu::is_open(a, "tray");
    let (slot, size) = (bar::icon_size(a).max(a.store.num("tray", "size", 17.) as f32) + a.store.num("tray", "gap", 9.) as f32, a.store.num("tray", "size", bar::icon_size(a) as f64) as f32);
    let mono = a.store.bool("tray", "mono", false);
    let seen = |want: &str| a.s.tray.items.iter().filter(|i| i.look.as_ref().is_some_and(|l| (!l.passive || a.store.bool("tray", "passive", false)) && place(a, l) == want)).collect::<Vec<&Item>>();
    let (shown, inside) = (seen("bar"), seen("drawer"));
    let out = a.s.tray.drawer;
    // The arrow, then what is in the drawer, then the others
    let arrow = !inside.is_empty();
    let items: Vec<&Item> = if out { inside } else { vec![] }.into_iter().chain(shown).collect();
    // At the side they stand under one another, from `right` as the top.
    let side = bar::side().is_some();
    let count = items.len() + arrow as usize;
    let left = if side { right } else { right - slot * count as f32 };
    let width = ui.w;
    let at = |n: usize| if side { r(0., right + slot * n as f32, width, slot) } else { r(left + slot * n as f32, 0., slot, bar::height()) };
    if arrow {
        let cell = at(0);
        // Windows and Plasma have an arrow that points up, Omarchy one to the side.
        let glyph = match (side, ui.th.kit == Kit::Fluent, out) { (true, _, false) | (_, true, true) => "expand_more", (true, ..) | (_, true, false) => "expand_less", (_, _, true) => "chevron_right", _ => "chevron_left" };
        bar::button_in(ui, cell, false, |a, _| {
            a.s.tray.drawer = !a.s.tray.drawer;
            a.redraw("bar");
        });
        ui.glyph(cell, glyph, 17., ui.th.ink.a(0.8));
    }
    for (n, i) in items.into_iter().enumerate() {
        let l = i.look.as_ref().unwrap();
        let cell = at(n + arrow as usize);
        let x = cell.x;
        let active = open && a.s.tray.open.as_ref() == Some(&i.id);
        let (id, id2, out, only) = (i.id.clone(), i.id.clone(), ui.out.clone(), l.menu_only);
        let has_menu = l.menu.is_some();
        bar::button_in(ui, cell, active, move |a, n| {
            let mine = menu::is_open(a, "tray") && a.s.tray.open.as_ref() == Some(&id);
            // Other popups end here too, as they do for a click anywhere else.
            a.close_popup();
            match n {
                _ if mine => {}
                2 => method(a, &id, "SecondaryActivate", x as i32, |_, _| {}),
                3 if !has_menu => method(a, &id, "ContextMenu", x as i32, |_, _| {}),
                1 if !only => {
                    a.s.tray.fallback = Some((id.clone(), out.clone(), x));
                    // Apps that only have a menu often don't say so.
                    method(a, &id, "Activate", x as i32, |a, id| {
                        if let Some((i, out, x)) = a.s.tray.fallback.take().filter(|f| f.0 == id) {
                            open_menu(a, i, &out, x);
                        }
                    });
                }
                _ => open_menu(a, id.clone(), &out, x),
            }
        });
        ui.scroll(cell, move |a, dy| {
            // Wheel units, where up is positive
            let d = (-dy / 48. * 120.) as i32;
            call(a, &id2, move |c, i| c.call_method(Some(i.owner.as_str()), i.path.as_str(), Some(ITEM), "Scroll", &(d, "vertical")), |_, _| {});
        });
        let b = cell.mid(size, size);
        let ink = ui.th.ink;
        if let (true, Some(p)) = (l.symbolic, &l.pixels) {
            let mut p = p.clone();
            p.data_mut().chunks_exact_mut(4).for_each(|c| {
                let k = |v: f32| (v * c[3] as f32).round() as u8;
                (c[0], c[1], c[2]) = (k(ink.2), k(ink.1), k(ink.0));
            });
            ui.c.image_fit(&p, b, 0., 1.);
        } else if let Some(p) = mono.then(|| match &l.pixels {
            Some(p) => Some(p.clone()),
            None => ui.g.icons.get(&l.icon, (size * ui.c.s).round() as u32, ui.th.light).map(|i| (*i).clone()),
        }).flatten() {
            // Only light and dark stay, in the colour of the text.
            let mut p = p;
            p.data_mut().chunks_exact_mut(4).for_each(|c| {
                let grey = (c[0] as f32 * 0.11 + c[1] as f32 * 0.59 + c[2] as f32 * 0.3) / (c[3] as f32).max(1.);
                let v = c[3] as f32 * (0.45 + 0.55 * grey);
                (c[0], c[1], c[2], c[3]) = ((v * ink.2) as u8, (v * ink.1) as u8, (v * ink.0) as u8, v as u8);
            });
            ui.c.image_fit(&p, b, 0., 1.);
        } else if !ui.icon(b, &l.icon, 1.) {
            match &l.pixels {
                Some(p) => ui.c.image_fit(p, b, 0., 1.),
                None => ui.glyph(b, "apps", 17., ink),
            }
        }
    }
    if side { slot * count as f32 } else { left }
}

// ---- menus
#[derive(Clone, Default)]
struct Node {
    id: i32,
    label: String,
    line: bool,
    off: bool,
    hidden: bool,
    checked: bool,
    menu: bool,
    kids: Vec<Node>,
}
/// (id, properties, children), as GetLayout answers
type Raw = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
fn node((id, p, kids): Raw) -> Node {
    let flag = |k: &str| p.get(k).and_then(|v| bool::try_from(v).ok());
    let label = text(&p, "label");
    // "_" marks the key to press; "__" is a real one.
    let mut plain = String::new();
    let mut it = label.chars();
    while let Some(c) = it.next() {
        if c != '_' { plain.push(c) } else if let Some(c) = it.next() { plain.push(c) }
    }
    Node {
        id,
        label: plain,
        line: text(&p, "type") == "separator",
        off: flag("enabled") == Some(false),
        hidden: flag("visible") == Some(false),
        checked: p.get("toggle-state").and_then(|v| i32::try_from(v).ok()) == Some(1),
        menu: text(&p, "children-display") == "submenu",
        kids: kids.into_iter().filter_map(|k| Raw::try_from(k).ok()).map(node).collect(),
    }
}
fn open_menu(a: &mut App, id: Id, out: &str, x: f32) {
    if !a.s.tray.items.iter().any(|i| i.id == id && i.look.as_ref().is_some_and(|l| l.menu.is_some())) {
        return;
    }
    let t = &mut a.s.tray;
    (t.open, t.tree, t.at) = (Some(id), Node::default(), Some((out.into(), x)));
    t.path.clear();
    fetch(a, 0);
}
/// Reads the menu, and opens or updates it. `about`: the submenu to be shown, which some apps
/// fill only now
fn fetch(a: &mut App, about: i32) {
    let t = &a.s.tray;
    let Some(id) = t.open.clone() else { return };
    let Some(path) = t.items.iter().find(|i| i.id == id).and_then(|i| i.look.as_ref()?.menu.clone()) else { return };
    let Some(c) = a.s.dbus.session.clone() else { return };
    let fresh = t.at.is_some() || about != 0;
    a.bg(move || {
        let (owner, menu) = (Some(id.owner.as_str()), path.as_str());
        if fresh {
            let _ = c.call_method(owner, menu, Some(MENU), "AboutToShow", &(about,));
        }
        let got = c.call_method(owner, menu, Some(MENU), "GetLayout", &(0i32, -1i32, Vec::<&str>::new())).and_then(|m| m.body().deserialize::<(u32, Raw)>());
        got.map_err(|e| eprintln!("tray: {e}")).ok().map(|(_, raw)| (id, node(raw)))
    }, |a, got| {
        let Some((_, tree)) = got.filter(|g| a.s.tray.open.as_ref() == Some(&g.0)) else { return };
        a.s.tray.tree = tree;
        if let Some((out, x)) = a.s.tray.at.take() {
            let items = entries(a);
            if items.is_empty() {
                return;
            }
            menu::open(a, "tray", &out, menu::At::Below(x), items);
            a.s.menu.step = Some(step);
            send(a, 0, "opened");
        } else if menu::is_open(a, "tray") {
            let items = entries(a);
            // An app that updates its menu all the time must not take the highlight away.
            let keep = a.s.menu.current.filter(|_| a.s.menu.items.len() == items.len());
            menu::replace(a, items);
            a.s.menu.current = keep;
        } else {
            a.s.tray.open = None;
        }
    });
}
/// The rows of the submenu that is open
fn entries(a: &App) -> Vec<menu::Item> {
    let (mut node, t) = (&a.s.tray.tree, &a.s.tray);
    for id in &t.path {
        match node.kids.iter().find(|k| k.id == *id) {
            Some(k) => node = k,
            None => break,
        }
    }
    let mut v = vec![];
    if !t.path.is_empty() {
        v.push(menu::Item { stay: true, ..menu::item("‹ Back", back) });
        v.push(menu::line());
    }
    let fixed = v.len();
    for k in node.kids.iter().filter(|k| !k.hidden) {
        let id = k.id;
        if k.line {
            // None at the top and no two in a row, which hidden entries can leave behind
            if v.last().is_some_and(|l| !l.line) { v.push(menu::line()) }
        } else if k.menu || !k.kids.is_empty() {
            v.push(menu::Item { stay: true, ..menu::item(&k.label, move |a| enter(a, id)).hint("›").off(k.off) });
        } else {
            v.push(menu::item(&k.label, move |a| send(a, id, "clicked")).check(k.checked).off(k.off));
        }
    }
    if v.len() > fixed && v.last().is_some_and(|l| l.line) {
        v.pop();
    }
    v
}
fn enter(a: &mut App, id: i32) {
    a.s.tray.path.push(id);
    let v = entries(a);
    menu::replace(a, v);
    fetch(a, id);
}
fn back(a: &mut App) {
    a.s.tray.path.pop();
    let v = entries(a);
    menu::replace(a, v);
}
/// Left and right keys
fn step(a: &mut App, d: i32) {
    if d < 0 && !a.s.tray.path.is_empty() {
        back(a);
    } else if let Some(i) = a.s.menu.current.and_then(|c| a.s.menu.items.get(c)).filter(|i| d > 0 && i.hint == "›" && !i.disabled) {
        if let Some(f) = i.run.clone() { f(a) }
    }
}
fn send(a: &mut App, entry: i32, event: &'static str) {
    let t = &a.s.tray;
    let Some(id) = t.open.clone() else { return };
    let Some(path) = t.items.iter().find(|i| i.id == id).and_then(|i| i.look.as_ref()?.menu.clone()) else { return };
    call(a, &id, move |c, i| c.call_method(Some(i.owner.as_str()), path.as_str(), Some(MENU), "Event", &(entry, event, Value::from(0i32), 0u32)), |_, _| {});
}
