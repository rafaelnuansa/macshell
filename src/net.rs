//! Wi-Fi by NetworkManager and Bluetooth by BlueZ
use crate::{app::{App, output}, dbus::{self, Props, get}, osd};
use std::{collections::HashMap, sync::mpsc};
use zbus::{blocking::Connection, zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value}};

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Wifi {
    pub ssid: String,
    pub signal: u8, // 0..100
    pub secure: bool,
    pub known: bool, // has a saved password
    pub active: bool,
}
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Bt {
    pub address: String,
    pub name: String,
    pub icon: String, // BlueZ icon name, e.g. "audio-headset"
    pub battery: Option<u8>,
    pub paired: bool,
    pub connected: bool,
}
#[derive(Default)]
pub struct State {
    pub wifi_on: bool,
    pub wired: bool,
    pub ssid: String, // of the connected network, else empty
    pub signal: u8,
    pub networks: Vec<Wifi>, // from the last scan, best first
    pub scanning: bool,
    /// SSID being joined, and the last error
    pub joining: String,
    pub error: String,
    pub bt_present: bool,
    pub bt_on: bool,
    pub devices: Vec<Bt>, // paired first
    pub discovering: bool,
    /// Addresses that are being connected, paired or disconnected
    pub bt_busy: Vec<String>,
    nm: Nm,
    bz: Bz,
    wish: Option<mpsc::Sender<u32>>,
    join: Join,
}
#[derive(Default)]
struct Join {
    count: u32,
    active: String,        // path of the connection being activated
    added: Option<String>, // saved for this attempt; removed when it fails
    why: u32,              // reason the device gave for failing
}

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const SAVED: &str = "org.freedesktop.NetworkManager.Settings.Connection";
const BZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const BTDEV: &str = "org.bluez.Device1";

#[derive(Default, Clone, Copy, PartialEq)]
enum Lock {
    #[default]
    Open,
    Wep,
    Psk,
    Sae,
    Login, // user name and password
}
#[derive(Default, Clone, PartialEq)]
struct Point {
    path: String,
    ssid: Vec<u8>,
    signal: u8,
    lock: Lock,
}
/// What NetworkManager says
#[derive(Default, Clone, PartialEq)]
struct Nm {
    on: bool,
    wired: bool,
    device: String,
    connected: bool,
    active: String, // access point
    scanned: i64,
    points: Vec<Point>,
    saved: Vec<(String, String)>, // SSID, path
}
#[derive(Default, Clone, PartialEq)]
struct Bz {
    adapter: String,
    on: bool,
    blocked: bool,
    discovering: bool,
    devices: Vec<(Bt, String)>, // with path
}

pub fn start(a: &mut App) {
    let Some(c) = a.s.dbus.system.clone() else { return };

    let (conn, mut ssids) = (c.clone(), HashMap::new());
    let wish = dbus::reader(&a.tx, 80, move |bits| {
        if bits & 2 != 0 {
            ssids.clear();
        }
        read_nm(&conn, &mut ssids).unwrap_or_default()
    }, nm_changed);
    let w = wish.clone();
    dbus::watch(&c, &a.tx, &format!("type='signal',sender='{NM}',path_namespace='/org/freedesktop'"), move |tx, m| nm_signal(tx, &w, m));
    let _ = wish.send(1);
    a.s.net.wish = Some(wish);

    let conn = c.clone();
    let wish = dbus::reader(&a.tx, 80, move |_| read_bz(&conn).unwrap_or_default(), bz_changed);
    let _ = wish.send(1);
    dbus::watch(&c, &a.tx, "type='signal',sender='org.bluez',path_namespace='/'", move |_, m| {
        let h = m.header();
        let ours = match h.member().map(|m| m.as_str()) {
            Some("InterfacesAdded" | "InterfacesRemoved") => h.path().is_some_and(|p| p.as_str() == "/"),
            // Signal strengths come many times a second while searching.
            Some("PropertiesChanged") => dbus::changed(m).is_some_and(|(i, p)| i.starts_with("org.bluez.") && ["Name", "Alias", "Icon", "Paired", "Connected", "Powered", "PowerState", "Discovering", "Percentage"].iter().any(|k| p.contains_key(*k))),
            _ => false,
        };
        !ours || wish.send(1).is_ok()
    });
}
fn redraw(a: &mut App) {
    for w in ["bar", "controlCenter", "settings"] {
        a.redraw(w);
    }
}

// ---- Wi-Fi
fn nm_signal(tx: &crate::app::Tx, wish: &mpsc::Sender<u32>, m: &zbus::Message) -> bool {
    let h = m.header();
    let (iface, path) = (h.interface().map_or("", |i| i.as_str()), h.path().map_or("", |p| p.as_str()).to_string());
    match h.member().map_or("", |m| m.as_str()) {
        "InterfacesAdded" | "InterfacesRemoved" if path == "/org/freedesktop" => wish.send(1).is_ok(),
        "Updated" if iface == SAVED => wish.send(2).is_ok(),
        "StateChanged" if iface == DEVICE => match m.body().deserialize::<(u32, u32, u32)>() {
            Ok((120, _, why)) => tx.send(move |a| if a.s.net.nm.device == path { a.s.net.join.why = why }),
            _ => true,
        },
        "StateChanged" if iface == "org.freedesktop.NetworkManager.Connection.Active" => match m.body().deserialize::<(u32, u32)>() {
            Ok((s @ (2 | 4), _)) => tx.send(move |a| if a.s.net.join.active == path { joined(a, s == 2) }),
            _ => true,
        },
        "PropertiesChanged" => match dbus::changed(m) {
            Some((i, p)) if i == AP => match get::<u8>(&p, "Strength") {
                Some(v) => tx.send(move |a| strength(a, &path, v)),
                None => true,
            },
            Some((i, p)) if [NM, DEVICE, WIRELESS].contains(&i.as_str()) => {
                !["WirelessEnabled", "State", "ActiveAccessPoint", "LastScan", "AccessPoints"].iter().any(|k| p.contains_key(*k)) || wish.send(1).is_ok()
            }
            _ => true,
        },
        _ => true,
    }
}
fn strength(a: &mut App, path: &str, v: u8) {
    let s = &mut a.s.net;
    if let Some(p) = s.nm.points.iter_mut().find(|p| p.path == path) {
        p.signal = v;
    }
    if s.nm.active == path && s.nm.connected {
        let other = wifi_icon(s.signal) != wifi_icon(v);
        s.signal = v;
        if other {
            a.redraw("bar");
        }
    }
}
fn read_nm(c: &Connection, ssids: &mut HashMap<String, String>) -> Option<Nm> {
    let all = dbus::objects(c, NM, "/org/freedesktop")?;
    let mut n = Nm::default();
    let mut now = HashMap::new();
    let path = |p: &Props, k: &str| get::<OwnedObjectPath>(p, k).map_or(String::new(), |p| p.to_string());
    let mut points: HashMap<String, Point> = HashMap::new();
    let mut in_range: Vec<OwnedObjectPath> = vec![];
    for (at, i) in &all {
        let at = at.to_string();
        if let Some(p) = i.get(NM) {
            n.on = get(p, "WirelessEnabled").unwrap_or(false);
        }
        if let Some(d) = i.get(DEVICE) {
            let up = get(d, "State") == Some(100u32);
            n.wired |= up && get(d, "DeviceType") == Some(1u32);
            if let (Some(w), true) = (i.get(WIRELESS), n.device.is_empty() || up) {
                n.device = at.clone();
                n.connected = up;
                n.active = path(w, "ActiveAccessPoint");
                n.scanned = get(w, "LastScan").unwrap_or(0);
                in_range = get(w, "AccessPoints").unwrap_or_default();
            }
        }
        if let Some(p) = i.get(AP) {
            let num = |k: &str| get::<u32>(p, k).unwrap_or(0);
            let keys = num("WpaFlags") | num("RsnFlags");
            let lock = match keys {
                k if k & 0x100 != 0 => Lock::Psk,
                k if k & 0x400 != 0 => Lock::Sae,
                k if k & 0x200 != 0 => Lock::Login,
                // Enhanced Open encrypts without a password.
                k if k & 0x1800 != 0 => Lock::Open,
                _ if num("Flags") & 1 != 0 => Lock::Wep,
                _ => Lock::Open,
            };
            points.insert(at.clone(), Point { path: at.clone(), ssid: get(p, "Ssid").unwrap_or_default(), signal: get(p, "Strength").unwrap_or(0), lock });
        }
        if i.contains_key(SAVED) {
            let ssid = ssids.remove(&at).unwrap_or_else(|| {
                let v: Option<HashMap<String, Props>> = dbus::call(c, NM, &at, SAVED, "GetSettings", &()).ok().and_then(|m| m.body().deserialize().ok());
                v.and_then(|v| get::<Vec<u8>>(v.get("802-11-wireless")?, "ssid")).map_or(String::new(), |b| String::from_utf8_lossy(&b).into())
            });
            if !ssid.is_empty() {
                n.saved.push((ssid.clone(), at.clone()));
            }
            now.insert(at, ssid);
        }
    }
    *ssids = now;
    n.points = in_range.iter().filter_map(|p| points.remove(p.as_str())).filter(|p| p.ssid.iter().any(|b| *b != 0)).collect();
    n.points.sort_by(|a, b| b.signal.cmp(&a.signal).then(a.path.cmp(&b.path)));
    n.saved.sort();
    Some(n)
}
fn nm_changed(a: &mut App, n: Nm) {
    let s = &mut a.s.net;
    if s.nm.scanned != n.scanned {
        s.scanning = false;
    } else if s.nm == n {
        return;
    }
    s.wifi_on = n.on;
    s.wired = n.wired;
    let here = n.points.iter().find(|p| p.path == n.active && n.connected);
    s.ssid = here.map_or(String::new(), |p| String::from_utf8_lossy(&p.ssid).into());
    s.signal = here.map_or(0, |p| p.signal);
    s.networks.clear();
    // Strongest first, so the first access point of each name stands for it.
    for p in &n.points {
        let ssid = String::from_utf8_lossy(&p.ssid).to_string();
        if n.on && !s.networks.iter().any(|w| w.ssid == ssid) {
            s.networks.push(Wifi { active: ssid == s.ssid, known: n.saved.iter().any(|k| k.0 == ssid), signal: p.signal, secure: p.lock != Lock::Open, ssid });
        }
    }
    s.networks.sort_by_key(|w| (!w.active, !w.known));
    s.nm = n;
    redraw(a);
}
pub fn wifi_icon(signal: u8) -> &'static str {
    match signal {
        60.. => "wifi",
        25.. => "wifi_2_bar",
        _ => "wifi_1_bar",
    }
}

fn nm_task(a: &App, f: impl FnOnce(&Connection) -> zbus::Result<()> + Send + 'static) {
    if let Some(c) = a.s.dbus.system.clone() {
        a.bg(move || f(&c), |a, r| {
            if let Err(e) = r {
                eprintln!("NetworkManager: {e}");
                osd::toast(a, "Wi-Fi", "That did not work", true);
            }
            if let Some(w) = &a.s.net.wish {
                let _ = w.send(1);
            }
        });
    }
}
pub fn set_wifi(a: &mut App, on: bool) {
    nm_task(a, move |c| dbus::set(c, NM, NM_PATH, NM, "WirelessEnabled", on.into()).map(|_| ()));
}
/// Looks for networks again; `networks` fills in later
pub fn scan(a: &mut App) {
    let (Some(c), dev) = (a.s.dbus.system.clone(), a.s.net.nm.device.clone()) else { return };
    if dev.is_empty() || !a.s.net.wifi_on || a.s.net.scanning {
        return;
    }
    a.s.net.scanning = true;
    a.after(8000, |a| if std::mem::take(&mut a.s.net.scanning) { redraw(a) });
    // It refuses when it has just looked.
    a.bg(move || dbus::call(&c, NM, &dev, WIRELESS, "RequestScan", &(HashMap::<String, Value>::new(),)).is_ok(), |a, ok| if !ok {
        a.s.net.scanning = false;
        redraw(a);
    });
    redraw(a);
}
/// `password`: None for known and open networks
pub fn join(a: &mut App, ssid: &str, password: Option<&str>) {
    let Some(c) = a.s.dbus.system.clone() else { return };
    let s = &mut a.s.net;
    let saved = s.nm.saved.iter().find(|k| k.0 == ssid).map(|k| k.1.clone());
    let point = s.nm.points.iter().find(|p| String::from_utf8_lossy(&p.ssid) == ssid).cloned();
    s.join = Join { count: s.join.count + 1, ..Join::default() };
    s.joining = ssid.into();
    s.error.clear();
    let (n, dev, pw) = (s.join.count, s.nm.device.clone(), password.map(String::from));
    redraw(a);
    a.bg(move || activate(&c, &dev, saved, point, pw), move |a, r| {
        if a.s.net.join.count != n {
            return;
        }
        match r {
            Ok((active, added)) => (a.s.net.join.active, a.s.net.join.added) = (active, added),
            Err(e) => {
                eprintln!("NetworkManager: {e}");
                joined(a, false);
            }
        }
    });
    // NetworkManager gives up earlier than this by itself.
    a.after(90_000, move |a| if a.s.net.join.count == n && !a.s.net.joining.is_empty() { joined(a, false) });
}
type Set<'a> = HashMap<&'a str, HashMap<&'a str, Value<'a>>>;
/// Paths of the active connection, and of the saved one when it is new
fn activate(c: &Connection, dev: &str, saved: Option<String>, point: Option<Point>, pw: Option<String>) -> Result<(String, Option<String>), String> {
    let text = |e: zbus::Error| e.to_string();
    let of = |p: &str| ObjectPath::try_from(p.to_string()).map_err(|e| e.to_string());
    let lock = point.as_ref().map_or(Lock::Psk, |p| p.lock);
    if let Some(saved) = saved {
        if let Some(pw) = pw {
            let mut v: HashMap<String, Props> = dbus::call(c, NM, &saved, SAVED, "GetSettings", &()).map_err(text)?.body().deserialize().map_err(text)?;
            let key = if lock == Lock::Wep { "wep-key0" } else { "psk" };
            v.entry("802-11-wireless-security".into()).or_default().insert(key.into(), OwnedValue::try_from(Value::from(pw)).map_err(|e| e.to_string())?);
            dbus::call(c, NM, &saved, SAVED, "Update", &(v,)).map_err(text)?;
        }
        let m = dbus::call(c, NM, NM_PATH, NM, "ActivateConnection", &(of(&saved)?, of(dev)?, of("/")?)).map_err(text)?;
        return Ok((m.body().deserialize::<OwnedObjectPath>().map_err(text)?.to_string(), None));
    }
    let p = point.ok_or("the network is gone")?;
    let mut v: Set = HashMap::from([("802-11-wireless", HashMap::from([("ssid", Value::from(p.ssid.clone()))]))]);
    let safety = match (lock, pw) {
        (Lock::Login, _) => return Err("needs a user name".into()),
        (Lock::Open, _) => None,
        (_, None) => return Err("needs a password".into()),
        (Lock::Wep, Some(k)) => Some([("key-mgmt", Value::from("none")), ("wep-key0", Value::from(k))]),
        (l, Some(k)) => Some([("key-mgmt", Value::from(if l == Lock::Sae { "sae" } else { "wpa-psk" })), ("psk", Value::from(k))]),
    };
    if let Some(s) = safety {
        v.insert("802-11-wireless-security", HashMap::from(s));
    }
    let m = dbus::call(c, NM, NM_PATH, NM, "AddAndActivateConnection", &(v, of(dev)?, of(&p.path)?)).map_err(text)?;
    let (added, active): (OwnedObjectPath, OwnedObjectPath) = m.body().deserialize().map_err(text)?;
    Ok((active.to_string(), Some(added.to_string())))
}
/// The saved password of a network (empty for an open one) and its kind as QR codes name it
pub fn password(a: &App, ssid: &str, done: impl FnOnce(&mut App, Option<(String, &'static str)>) + Send + 'static) {
    let path = a.s.net.nm.saved.iter().find(|k| k.0 == ssid).map(|k| k.1.clone());
    let (Some(c), Some(path)) = (a.s.dbus.system.clone(), path) else { return };
    a.bg(move || {
        const SAFETY: &str = "802-11-wireless-security";
        let read = |m: zbus::Result<zbus::Message>| m.ok()?.body().deserialize::<HashMap<String, Props>>().ok();
        let set = read(dbus::call(&c, NM, &path, SAVED, "GetSettings", &()))?;
        let Some(kind) = set.get(SAFETY).map(|s| get::<String>(s, "key-mgmt").unwrap_or_default()) else { return Some((String::new(), "nopass")) };
        let keys = read(dbus::call(&c, NM, &path, SAVED, "GetSecrets", &(SAFETY,)))?;
        let key = |k: &str| get::<String>(keys.get(SAFETY)?, k);
        match kind.as_str() {
            "none" => Some((key("wep-key0")?, "WEP")),
            "wpa-psk" | "sae" => Some((key("psk")?, "WPA")),
            _ => None, // a user name and password belong to one person
        }
    }, done);
}
/// What phones read from a QR code to join
pub fn qr_text(ssid: &str, kind: &str, password: &str) -> String {
    let safe = |s: &str| s.chars().flat_map(|c| matches!(c, '\\' | ';' | ',' | ':' | '"').then_some('\\').into_iter().chain([c])).collect::<String>();
    if kind == "nopass" { format!("WIFI:T:nopass;S:{};;", safe(ssid)) } else { format!("WIFI:T:{kind};S:{};P:{};;", safe(ssid), safe(password)) }
}
#[cfg(test)]
mod tests {
    #[test]
    fn qr() {
        assert_eq!(super::qr_text("Ca;fe", "WPA", r#"a\b:"c"#), r#"WIFI:T:WPA;S:Ca\;fe;P:a\\b\:\"c;;"#);
        assert_eq!(super::qr_text("Open", "nopass", ""), "WIFI:T:nopass;S:Open;;");
    }
}
fn joined(a: &mut App, ok: bool) {
    let s = &mut a.s.net;
    let (ssid, j) = (std::mem::take(&mut s.joining), std::mem::take(&mut s.join));
    s.join.count = j.count;
    if !ok {
        // 7: no usable password
        let wrong = j.why == 7;
        s.error = if wrong { format!("Wrong password for “{ssid}”") } else { format!("Could not join “{ssid}”") };
        if let Some(p) = j.added {
            nm_task(a, move |c| dbus::call(c, NM, &p, SAVED, "Delete", &()).map(|_| ()));
        }
        if !(wrong && crate::control::ask(a, &ssid, true)) {
            let e = a.s.net.error.clone();
            osd::toast(a, "Wi-Fi", &e, true);
        }
    }
    redraw(a);
}
/// Disconnects, and stays so until a network is chosen
pub fn leave(a: &mut App) {
    let dev = a.s.net.nm.device.clone();
    nm_task(a, move |c| dbus::call(c, NM, &dev, DEVICE, "Disconnect", &()).map(|_| ()));
}
pub fn forget(a: &mut App, ssid: &str) {
    let l: Vec<String> = a.s.net.nm.saved.iter().filter(|k| k.0 == ssid).map(|k| k.1.clone()).collect();
    nm_task(a, move |c| l.iter().try_for_each(|p| dbus::call(c, NM, p, SAVED, "Delete", &()).map(|_| ())));
}

// ---- Bluetooth
fn read_bz(c: &Connection) -> Option<Bz> {
    // Asking a service that is off would start it.
    let there: bool = dbus::call(c, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner", &(BZ,)).ok()?.body().deserialize().ok()?;
    if !there {
        return None;
    }
    let all = dbus::objects(c, BZ, "/")?;
    let mut b = Bz::default();
    let mut adapters: Vec<_> = all.iter().filter_map(|(p, i)| Some((p.to_string(), i.get(ADAPTER)?))).collect();
    adapters.sort_by(|a, b| a.0.cmp(&b.0));
    let (path, ad) = adapters.into_iter().next()?;
    b.on = get(ad, "Powered").unwrap_or(false);
    b.blocked = get::<String>(ad, "PowerState").is_some_and(|s| s == "off-blocked");
    b.discovering = get(ad, "Discovering").unwrap_or(false);
    for (at, i) in &all {
        let Some(d) = i.get(BTDEV).filter(|_| at.starts_with(&path)) else { continue };
        let text = |k: &str| get::<String>(d, k).unwrap_or_default();
        let yes = |k: &str| get(d, k).unwrap_or(false);
        let address = text("Address");
        // Nameless ones are beacons and strangers' gadgets.
        let nameless = text("Name").is_empty() || text("Name").replace('-', ":").eq_ignore_ascii_case(&address);
        if nameless && !yes("Paired") && !yes("Connected") {
            continue;
        }
        let battery = i.get("org.bluez.Battery1").and_then(|b| get(b, "Percentage"));
        b.devices.push((Bt { name: if text("Alias").is_empty() { address.clone() } else { text("Alias") }, icon: text("Icon"), battery, paired: yes("Paired"), connected: yes("Connected"), address }, at.to_string()));
    }
    b.devices.sort_by_cached_key(|(d, _)| (!d.connected, !d.paired, d.name.to_lowercase(), d.address.clone()));
    b.adapter = path;
    Some(b)
}
fn bz_changed(a: &mut App, b: Bz) {
    let s = &mut a.s.net;
    if s.bz == b {
        return;
    }
    let started = b.on && !s.bt_on;
    s.bt_present = !b.adapter.is_empty();
    s.bt_on = b.on;
    s.discovering = b.discovering;
    s.devices = b.devices.iter().map(|d| d.0.clone()).collect();
    s.bz = b;
    if started {
        crate::control::bt_started(a);
    }
    redraw(a);
}
pub fn bt_icon(icon: &str) -> &'static str {
    let l = [("headset", "headphones"), ("headphone", "headphones"), ("audio", "speaker"), ("phone", "mobile"), ("keyboard", "keyboard"), ("mouse", "mouse"), ("gaming", "sports_esports"), ("computer", "computer")];
    l.iter().find(|k| icon.contains(k.0)).map_or("bluetooth", |k| k.1)
}
fn bz_task(a: &App, f: impl FnOnce(&Connection) -> zbus::Result<()> + Send + 'static) {
    if let Some(c) = a.s.dbus.system.clone() {
        a.bg(move || f(&c), |_, r| if let Err(e) = r { eprintln!("Bluetooth: {e}") });
    }
}
pub fn set_bt(a: &mut App, on: bool) {
    let (path, blocked) = (a.s.net.bz.adapter.clone(), a.s.net.bz.blocked);
    if path.is_empty() {
        return;
    }
    bz_task(a, move |c| {
        if on && blocked {
            output(&["rfkill", "unblock", "bluetooth"]);
        }
        dbus::set(c, BZ, &path, ADAPTER, "Powered", on.into()).map(|_| ())
    });
}
pub fn discover(a: &mut App, on: bool) {
    let path = a.s.net.bz.adapter.clone();
    if path.is_empty() || !a.s.net.bt_on {
        return;
    }
    bz_task(a, move |c| {
        let r = dbus::call(c, BZ, &path, ADAPTER, if on { "StartDiscovery" } else { "StopDiscovery" }, &());
        // Stopping fails when it wasn't us who started; nothing to do about that.
        if on { r.map(|_| ()) } else { Ok(()) }
    });
}
/// Connects (pairing first when needed) or disconnects
pub fn bt_connect(a: &mut App, address: &str, on: bool) {
    let Some((d, path)) = a.s.net.bz.devices.iter().find(|d| d.0.address == address).cloned() else { return };
    let Some(c) = a.s.dbus.system.clone() else { return };
    if a.s.net.bt_busy.contains(&d.address) {
        return;
    }
    a.s.net.bt_busy.push(d.address.clone());
    redraw(a);
    let (addr, name) = (d.address.clone(), d.name.clone());
    a.bg(move || {
        if !on {
            return dbus::call(&c, BZ, &path, BTDEV, "Disconnect", &()).map(|_| ()).map_err(|_| "Could not disconnect");
        }
        // bluetoothctl answers the pairing question; devices that show a code need a terminal.
        // Its own --timeout option would make it wait that long every time.
        if !d.paired && !output(&["timeout", "25", "bluetoothctl", "--agent", "NoInputNoOutput", "pair", &d.address]).0.contains("Pairing successful") {
            return Err("Pairing failed");
        }
        let _ = dbus::set(&c, BZ, &path, BTDEV, "Trusted", true.into());
        dbus::call(&c, BZ, &path, BTDEV, "Connect", &()).map(|_| ()).map_err(|_| "Could not connect")
    }, move |a, r| {
        a.s.net.bt_busy.retain(|b| *b != addr);
        if let Err(e) = r {
            osd::toast(a, e, &name, true);
        }
        redraw(a);
    });
}
pub fn bt_forget(a: &mut App, address: &str) {
    let path = a.s.net.bz.adapter.clone();
    if let Some((_, dev)) = a.s.net.bz.devices.iter().find(|d| d.0.address == address).cloned() {
        bz_task(a, move |c| {
            let dev = ObjectPath::try_from(dev)?;
            dbus::call(c, BZ, &path, ADAPTER, "RemoveDevice", &(dev,)).map(|_| ())
        });
    }
}
