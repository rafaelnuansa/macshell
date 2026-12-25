//! The two buses, connected once, and watching signals
use crate::app::{App, Tx};
use zbus::{MatchRule, Message, blocking::{Connection, MessageIterator}};

#[derive(Default)]
pub struct State {
    pub session: Option<Connection>,
    pub system: Option<Connection>,
}
pub fn start(a: &mut App) {
    let show = |r: zbus::Result<Connection>| r.map_err(|e| eprintln!("D-Bus: {e}")).ok();
    a.s.dbus = State { session: show(Connection::session()), system: show(Connection::system()) };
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
