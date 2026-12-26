//! The lock screen. The compositor keeps everything covered until we say otherwise, also when
//! this process dies; a marker file makes the next one show the form again.
use crate::{app::App, ipc::Answer, login::{self, Secret}, ui::*, gfx::*};
use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::client::{Connection, Proxy, QueueHandle},
};
use serde_json::json;
use std::{fs, io::Write, os::fd::OwnedFd as StdFd, panic, path::PathBuf};
use wayland_protocols::ext::idle_notify::v1::client::{ext_idle_notification_v1::{self, ExtIdleNotificationV1}, ext_idle_notifier_v1::ExtIdleNotifierV1};
use zbus::zvariant::OwnedFd;

#[derive(Default)]
pub struct State {
    user: String,
    name: String,
    face: String,
    /// Window and the id of its output
    wins: Vec<(u32, u32)>,
    /// The compositor confirmed it
    secure: bool,
    /// The password was right before that
    passed: bool,
    tries: u32,
    /// Holds sleep back while it is open
    delay: Option<StdFd>,
    notifier: Option<ExtIdleNotifierV1>,
    idle: Vec<ExtIdleNotificationV1>,
    blank: Option<ExtIdleNotificationV1>,
}
fn marker() -> PathBuf {
    let e = |k| std::env::var(k).unwrap_or_default();
    format!("{}/macshell-{}.locked", e("XDG_RUNTIME_DIR"), e("WAYLAND_DISPLAY")).into()
}

pub fn start(a: &mut App) {
    if let Some(u) = login::user(unsafe { libc::getuid() }) {
        (a.s.lock.user, a.s.lock.name) = (u.name, u.full);
    }
    a.s.lock.face = format!("{}/.face", crate::sys::home());
    a.s.lock.notifier = a.wl.registry.bind_one(&a.wl.qh, 1..=1, Idle::Lock).ok();
    if marker().exists() {
        lock(a);
    }
    settings_changed(a);
    hold(a);
    let Some(c) = a.s.dbus.system.clone() else { return };
    crate::dbus::watch(&c, &a.tx, "type='signal',sender='org.freedesktop.login1',interface='org.freedesktop.login1.Manager',member='PrepareForSleep'", |tx, m| {
        let before: bool = m.body().deserialize().unwrap_or(true);
        tx.send(move |a| if before { sleeping(a) } else { woke(a) })
    });
    let tx = a.tx.clone();
    std::thread::spawn(move || if let Some((_, path)) = login::session(&c) {
        crate::dbus::watch(&c, &tx, &format!("type='signal',sender='org.freedesktop.login1',interface='org.freedesktop.login1.Session',member='Lock',path='{path}'"), |tx, _| tx.send(lock));
    });
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        ["lock"] => lock(a),
        ["status"] => return Some(if a.wl.lock.is_none() { "unlocked" } else if a.s.lock.secure { "locked" } else { "locking" }.into()),
        _ => return None,
    }
    Some(String::new())
}

pub fn lock(a: &mut App) {
    if a.wl.lock.is_some() {
        return;
    }
    if let Err(e) = fs::File::create(marker()) {
        eprintln!("lock: {}: {e}", marker().display());
    }
    a.close_popup();
    login::begin(a);
    (a.s.lock.secure, a.s.lock.passed) = (false, false);
    match a.wl.locks.lock(&a.wl.qh) {
        Ok(l) => {
            a.wl.lock = Some(l);
            outputs_changed(a);
            // Locked and nobody there: turn the screen off.
            a.s.lock.blank = notify(a, 30_000, Idle::Blank);
        }
        Err(e) => {
            eprintln!("lock: {e}");
            gone(a);
        }
    }
}
/// One surface for each output, also for those that come later
pub fn outputs_changed(a: &mut App) {
    if a.wl.lock.is_none() {
        return;
    }
    let old = std::mem::take(&mut a.s.lock.wins);
    let (keep, lost): (Vec<_>, Vec<_>) = old.into_iter().partition(|w| a.outs.iter().any(|o| o.id == w.1));
    lost.iter().for_each(|w| a.close(w.0));
    a.s.lock.wins = keep;
    for o in a.outs.clone() {
        if !a.s.lock.wins.iter().any(|w| w.1 == o.id) {
            let w = a.open_lock(&o.name, view, key);
            if let Some(w) = a.win(w) {
                w.spec.mods = Some(login::mods);
            }
            a.s.lock.wins.push((w, o.id));
        }
    }
    crate::wave::update(a);
}
/// Everything is covered now.
pub fn locked(a: &mut App) {
    a.s.lock.secure = true;
    a.s.lock.delay = None;
    if a.s.lock.passed {
        unlock(a);
    }
}
/// Another program has the lock, or a dead one until the compositor noticed.
pub fn refused(a: &mut App) {
    if let Some(l) = a.wl.lock.take() {
        l.unlock(); // only does something after `locked`, as the protocol wants
    }
    if a.s.lock.tries < 10 {
        close(a);
        a.s.lock.tries += 1;
        a.after(500, lock);
    } else {
        eprintln!("lock: refused by the compositor");
        gone(a);
    }
}
fn unlock(a: &mut App) {
    let Some(l) = &a.wl.lock else { return };
    if !l.is_locked() {
        a.s.lock.passed = true;
        return;
    }
    l.unlock();
    a.wl.lock = None;
    gone(a);
}
fn gone(a: &mut App) {
    close(a);
    crate::wave::update(a);
    a.s.lock.tries = 0;
    // First the compositor, then the marker: dying in between only locks again.
    let _ = a.wl.conn.flush();
    let _ = fs::remove_file(marker());
    hold(a);
}
fn close(a: &mut App) {
    a.s.lock.secure = false;
    for (w, _) in std::mem::take(&mut a.s.lock.wins) {
        a.close(w);
    }
    if let Some(b) = a.s.lock.blank.take() {
        b.destroy();
    }
    login::end(a);
}

fn submit(a: &mut App) {
    let s = &mut a.s.login;
    if s.busy || s.typed.is_empty() {
        return;
    }
    s.busy = true;
    s.message.clear();
    let (word, user, tx) = (s.typed.take(), a.s.lock.user.clone(), a.tx.clone());
    let t = std::thread::Builder::new().spawn(move || {
        let r = panic::catch_unwind(|| pam::check(&user, &word)).unwrap_or_else(|_| Err(pam::BROKEN.into()));
        drop(word);
        tx.send(move |a| match r {
            Ok(()) => unlock(a),
            Err(m) => login::fail(a, &m),
        });
    });
    if t.is_err() {
        login::fail(a, pam::BROKEN);
    }
    a.redraw("lock");
}
fn key(a: &mut App, _: u32, k: &Key) {
    if login::key(a, k, 0) {
        submit(a);
    }
}
fn view(a: &mut App, ui: &mut Ui) {
    draw(a, ui, submit);
}
/// The whole screen; also for a look at it without locking
pub fn draw(a: &mut App, ui: &mut Ui, submit: fn(&mut App)) {
    let picture = login::background(a);
    login::scene(a, ui, &picture);
    let (y, d) = login::top(a, ui);
    login::avatar(ui, r((ui.w / 2. - d / 2.).round(), y, d, d), &a.s.lock.name, &a.s.lock.face, 1.);
    ui.text(r(0., y + d + 8., ui.w, 20.), &a.s.lock.name, font(if d > 70. { 18. } else { 14. }).semi().color(Col::WHITE), Al::Center);
    login::form(a, ui, submit);
}

// ---- sleep
fn sleeping(a: &mut App) {
    if a.s.lock.secure {
        a.s.lock.delay = None;
    } else {
        lock(a); // `locked` lets go
    }
}
fn woke(a: &mut App) {
    if a.wl.lock.is_some() {
        login::tick(a);
    }
    hold(a);
}
/// Asks logind to wait for the lock screen before it sleeps. Once locked there's no need.
fn hold(a: &mut App) {
    let (None, false, Some(c)) = (&a.s.lock.delay, a.s.lock.secure, a.s.dbus.system.clone()) else { return };
    a.bg(move || -> zbus::Result<StdFd> {
        let m = c.call_method(Some(login::LOGIND), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"), "Inhibit", &("sleep", "macshell", "Lock the screen first", "delay"))?;
        Ok(m.body().deserialize::<OwnedFd>()?.into())
    }, |a, r| match r {
        Ok(fd) => a.s.lock.delay = (!a.s.lock.secure).then_some(fd),
        Err(e) => eprintln!("lock: holding back sleep: {e}"),
    });
}

// ---- idle
#[derive(Clone, Copy)]
enum Idle {
    Lock,
    Sleep,
    Blank,
}
impl Dispatch2<ExtIdleNotifierV1, App> for Idle {
    fn event(&self, _: &mut App, _: &ExtIdleNotifierV1, _: <ExtIdleNotifierV1 as Proxy>::Event, _: &Connection, _: &QueueHandle<App>) {}
}
impl Dispatch2<ExtIdleNotificationV1, App> for Idle {
    fn event(&self, a: &mut App, _: &ExtIdleNotificationV1, e: ext_idle_notification_v1::Event, _: &Connection, _: &QueueHandle<App>) {
        let idle = matches!(e, ext_idle_notification_v1::Event::Idled);
        match self {
            Idle::Lock if idle => lock(a),
            Idle::Sleep if idle => crate::sys::power(a, "suspend"),
            Idle::Blank => a.niri(if idle { "PowerOffMonitors" } else { "PowerOnMonitors" }, json!(null)),
            _ => {}
        }
    }
}
fn notify(a: &App, ms: u32, what: Idle) -> Option<ExtIdleNotificationV1> {
    let seat = a.wl.seat.clone().or_else(|| a.wl.seats.seats().next())?;
    Some(a.s.lock.notifier.as_ref()?.get_idle_notification(ms, &seat, &a.wl.qh, what))
}
/// `lock.after`, `lock.blank` and `lock.sleep`: minutes, 0 is never
pub fn settings_changed(a: &mut App) {
    a.s.lock.idle.drain(..).for_each(|n| n.destroy());
    for (k, what) in [("after", Idle::Lock), ("blank", Idle::Blank), ("sleep", Idle::Sleep)] {
        let min = a.store.num("lock", k, 0.);
        if min > 0. {
            a.s.lock.idle.extend(notify(a, (min * 60_000.) as u32, what));
        }
    }
}

/// The system's normal login rules
mod pam {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_int, c_void};

    pub const BROKEN: &str = "Could not check the password";
    #[repr(C)]
    struct Message {
        style: c_int,
        text: *const c_char,
    }
    #[repr(C)]
    struct Response {
        text: *mut c_char,
        code: c_int, // unused, 0
    }
    #[repr(C)]
    struct Conv {
        talk: extern "C" fn(c_int, *const *const Message, *mut *mut Response, *mut c_void) -> c_int,
        data: *mut c_void,
    }
    #[link(name = "pam")]
    unsafe extern "C" {
        fn pam_start(service: *const c_char, user: *const c_char, conv: *const Conv, h: *mut *mut c_void) -> c_int;
        #[cfg(debug_assertions)]
        fn pam_start_confdir(service: *const c_char, user: *const c_char, conv: *const Conv, dir: *const c_char, h: *mut *mut c_void) -> c_int;
        fn pam_authenticate(h: *mut c_void, flags: c_int) -> c_int;
        fn pam_end(h: *mut c_void, status: c_int) -> c_int;
    }
    struct Talk<'a> {
        word: &'a Secret,
        notes: Vec<u8>,
    }
    /// PAM frees the answers, so they come from malloc.
    extern "C" fn talk(n: c_int, msgs: *const *const Message, out: *mut *mut Response, data: *mut c_void) -> c_int {
        unsafe {
            let t = &mut *(data as *mut Talk);
            let n = n.max(0) as usize;
            let all = libc::calloc(n.max(1), size_of::<Response>()) as *mut Response;
            if all.is_null() {
                return 5; // PAM_BUF_ERR
            }
            for i in 0..n {
                let m = &**msgs.add(i);
                match m.style {
                    1 | 2 => {
                        let b = t.word.bytes();
                        let p = libc::calloc(b.len() + 1, 1) as *mut u8;
                        if !p.is_null() {
                            std::ptr::copy_nonoverlapping(b.as_ptr(), p, b.len());
                        }
                        (*all.add(i)).text = p.cast();
                    }
                    // E.g. "The account is locked due to 3 failed logins."
                    _ => if !m.text.is_null() {
                        let _ = writeln!(t.notes, "{}", CStr::from_ptr(m.text).to_string_lossy().trim());
                    },
                }
            }
            *out = all;
        }
        0
    }
    pub fn check(user: &str, word: &Secret) -> Result<(), String> {
        let broken = || BROKEN.to_string();
        let user = CString::new(user).ok().filter(|u| !u.is_empty()).ok_or_else(broken)?;
        let mut t = Talk { word, notes: vec![] };
        let conv = Conv { talk, data: (&raw mut t).cast() };
        let mut h = std::ptr::null_mut();
        let r = unsafe {
            let r = open(user.as_ptr(), &conv, &mut h);
            if r != 0 || h.is_null() {
                return Err(broken());
            }
            let r = pam_authenticate(h, 0);
            pam_end(h, r);
            r
        };
        let notes = String::from_utf8_lossy(&t.notes).trim().to_string();
        match r {
            0 => Ok(()),
            _ if !notes.is_empty() => Err(notes),
            11 => Err("Too many attempts. Try again later.".into()),
            7 | 10 => Err("Wrong password".into()),
            _ => Err(broken()),
        }
    }
    unsafe fn open(user: *const c_char, conv: *const Conv, h: *mut *mut c_void) -> c_int {
        // Tests bring their own rules. Not in release builds, where this would be a way in.
        #[cfg(debug_assertions)]
        if let Some(d) = std::env::var("MACSHELL_PAM_DIR").ok().and_then(|d| CString::new(d).ok()) {
            return unsafe { pam_start_confdir(c"login".as_ptr(), user, conv, d.as_ptr(), h) };
        }
        unsafe { pam_start(c"login".as_ptr(), user, conv, h) }
    }
}
