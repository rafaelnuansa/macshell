//! The two buses, connected once, and watching signals
use crate::app::{App, Tx};
use std::{collections::HashMap, sync::mpsc, time::Duration};
use zbus::{MatchRule, Message, blocking::{Connection, MessageIterator, connection::Builder}, zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Value}};

#[derive(Default)]
pub struct State {
    pub session: Option<Connection>,
    pub system: Option<Connection>,
}
pub fn start(a: &mut App) {
    let show = |r: zbus::Result<Connection>| r.map_err(|e| eprintln!("D-Bus: {e}")).ok();
    a.s.dbus = State { session: show(session()), system: show(Connection::system()) };
}
/// Apps answer here, and one that hangs must not hang us.
fn session() -> zbus::Result<Connection> {
    Builder::session()?.method_timeout(Duration::from_secs(5)).build()
}
/// Runs `f` on its own thread for every signal that matches, until it returns false.
/// `rule`: e.g. "type='signal',interface='org.freedesktop.UPower'"
pub fn watch(c: &Connection, tx: &Tx, rule: &str, f: impl Fn(&Tx, &Message) -> bool + Send + 'static) {
    let (c, tx, rule) = (c.clone(), tx.clone(), rule.to_string());
    std::thread::spawn(move || {
        let rule = MatchRule::try_from(rule.as_str()).expect("match rule").to_owned();
        match MessageIterator::for_match_rule(rule, &c, Some(64)) {
            Ok(it) => for m in it.flatten() {
                if !f(&tx, &m) {
                    break;
                }
            },
            Err(e) => eprintln!("D-Bus: {e}"),
        }
    });
}

pub type Props = HashMap<String, OwnedValue>;
/// Path, interface, properties
pub type Objects = HashMap<OwnedObjectPath, HashMap<String, Props>>;
pub fn call<B: zbus::export::serde::Serialize + DynamicType>(c: &Connection, to: &str, path: &str, iface: &str, method: &str, body: &B) -> zbus::Result<Message> {
    c.call_method(Some(to), path, Some(iface), method, body)
}
pub fn objects(c: &Connection, service: &str, root: &str) -> Option<Objects> {
    call(c, service, root, "org.freedesktop.DBus.ObjectManager", "GetManagedObjects", &()).ok()?.body().deserialize().ok()
}
pub fn all(c: &Connection, to: &str, path: &str, iface: &str) -> Option<Props> {
    call(c, to, path, "org.freedesktop.DBus.Properties", "GetAll", &(iface,)).ok()?.body().deserialize().ok()
}
pub fn set(c: &Connection, to: &str, path: &str, iface: &str, key: &str, v: Value) -> zbus::Result<Message> {
    call(c, to, path, "org.freedesktop.DBus.Properties", "Set", &(iface, key, v))
}
pub fn get<T: TryFrom<OwnedValue>>(p: &Props, key: &str) -> Option<T> {
    T::try_from(p.get(key)?.try_clone().ok()?).ok()
}
/// Interface and new values of a PropertiesChanged signal
pub fn changed(m: &Message) -> Option<(String, Props)> {
    let (i, p, _): (String, Props, Vec<String>) = m.body().deserialize().ok()?;
    Some((i, p))
}
/// A thread that reads something anew when told to. Many wishes within `ms` become one read,
/// which gets their bits.
pub fn reader<T: Send + 'static>(tx: &Tx, ms: u64, mut read: impl FnMut(u32) -> T + Send + 'static, done: fn(&mut App, T)) -> mpsc::Sender<u32> {
    let (wish, rx) = mpsc::channel::<u32>();
    let tx = tx.clone();
    std::thread::spawn(move || {
        while let Ok(mut bits) = rx.recv() {
            std::thread::sleep(Duration::from_millis(ms));
            bits |= rx.try_iter().fold(0, |a, b| a | b);
            let v = read(bits);
            if !tx.send(move |a| done(a, v)) {
                break;
            }
        }
    });
    wish
}
