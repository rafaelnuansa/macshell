//! The "enter your password to allow this" window: polkit's authentication agent. The password
//! goes to polkit's own helper, which checks it and tells polkit.
use crate::{app::{App, Spec, Tx}, dialogs::sheet, gfx::*, login::{self, Secret}, ui::*};
use smithay_client_toolkit::{seat::keyboard::Keysym as K, shell::wlr_layer::Anchor};
use std::{collections::HashMap, io::{BufRead, BufReader, Write}, os::unix::net::UnixStream, time::Duration};
use zbus::{Message, blocking::{Connection, MessageIterator}, message::Type, zvariant::{OwnedValue, Value}};

const PATH: &str = "/org/macshell/PolkitAgent";
const POLKIT: &str = "org.freedesktop.PolicyKit1";

struct Request {
    bus: Connection,
    call: Message,
    cookie: String,
    message: String,
    user: String,
}
#[derive(Default)]
pub struct State {
    /// The first one is on the screen.
    queue: Vec<Request>,
    typed: Secret,
    prompt: String,
    visible: bool,
    text: String,
    error: bool,
    busy: bool,
    /// The helper waits for an answer here
    helper: Option<UnixStream>,
    /// Which conversation; news from older ones is ignored
    turn: u64,
    wins: Vec<u32>,
}

pub fn start(a: &mut App) {
    let tx = a.tx.clone();
    std::thread::spawn(move || if let Err(e) = agent(&tx) {
        eprintln!("polkit: {e}");
    });
}

// ---- D-Bus
fn agent(tx: &Tx) -> zbus::Result<()> {
    let bus = Connection::system()?;
    let calls = MessageIterator::from(&bus);
    bus.call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "AddMatch", &(format!("type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{POLKIT}'"),))?;
    let mut owner = register(&bus);
    for m in calls.flatten() {
        let h = m.header();
        let member = h.member().map_or("", |m| m.as_str());
        if m.message_type() == Type::Signal && member == "NameOwnerChanged" {
            // polkit restarted and forgot us.
            if m.body().deserialize::<(String, String, String)>().is_ok_and(|n| n.0 == POLKIT && !n.2.is_empty() && Some(&n.2) != owner.as_ref()) {
                owner = register(&bus);
            }
            continue;
        }
        if m.message_type() != Type::MethodCall {
            continue;
        }
        // Nobody but polkit may ask for the password.
        if owner.is_none() || h.sender().map(|s| s.as_str()) != owner.as_deref() {
            let _ = bus.reply_error(&h, "org.freedesktop.DBus.Error.AccessDenied", &"not polkit");
            continue;
        }
        match member {
            "BeginAuthentication" => {
                type Args = (String, String, String, HashMap<String, String>, String, Vec<(String, HashMap<String, OwnedValue>)>);
                let Ok((_, message, _, _, cookie, who)) = m.body().deserialize::<Args>() else {
                    let _ = bus.reply_error(&h, "org.freedesktop.DBus.Error.InvalidArgs", &"");
                    continue;
                };
                let uids: Vec<u32> = who.iter().filter(|w| w.0 == "unix-user").filter_map(|w| u32::try_from(w.1.get("uid")?).ok()).collect();
                let me = unsafe { libc::getuid() };
                let uid = if uids.contains(&me) { Some(me) } else { uids.first().copied() };
                let Some(user) = uid.and_then(login::user) else {
                    let _ = bus.reply_error(&h, "org.freedesktop.PolicyKit1.Error.Failed", &"no user to ask");
                    continue;
                };
                let r = Request { bus: bus.clone(), call: m.clone(), cookie, message, user: user.name };
                tx.send(move |a| {
                    a.s.polkit.queue.push(r);
                    if a.s.polkit.queue.len() == 1 {
                        open(a);
                    }
                });
            }
            "CancelAuthentication" => {
                let _ = bus.reply(&h, &());
                if let Ok(cookie) = m.body().deserialize::<String>() {
                    tx.send(move |a| match a.s.polkit.queue.iter().position(|r| r.cookie == cookie) {
                        Some(0) => finish(a, false),
                        Some(i) => {
                            let r = a.s.polkit.queue.remove(i);
                            reply(r, false);
                        }
                        None => {}
                    });
                }
            }
            _ => {
                let _ = bus.reply_error(&h, "org.freedesktop.DBus.Error.UnknownMethod", &"");
            }
        }
    }
    Ok(())
}
/// Tells polkit about us; returns its address on the bus. A session has only one agent, and
/// the one before us may still be going away.
fn register(bus: &Connection) -> Option<String> {
    let (id, _) = login::session(bus)?;
    let subject = ("unix-session", HashMap::from([("session-id", Value::from(id))]));
    for _ in 0..5 {
        match bus.call_method(Some(POLKIT), "/org/freedesktop/PolicyKit1/Authority", Some("org.freedesktop.PolicyKit1.Authority"), "RegisterAuthenticationAgent", &(&subject, "en_US.UTF-8", PATH)) {
            Ok(m) => return m.header().sender().map(|s| s.to_string()),
            Err(e) if e.to_string().contains("already exists") => std::thread::sleep(Duration::from_secs(3)),
            Err(e) => {
                eprintln!("polkit: {e}");
                return None;
            }
        }
    }
    None
}
fn reply(r: Request, ok: bool) {
    let h = r.call.header();
    let sent = if ok { r.bus.reply(&h, &()) } else { r.bus.reply_error(&h, "org.freedesktop.PolicyKit1.Error.Cancelled", &"Dismissed") };
    if let Err(e) = sent {
        eprintln!("polkit: {e}");
    }
}

// ---- the helper
fn submit(a: &mut App) {
    let s = &mut a.s.polkit;
    let Some(q) = s.queue.first() else { return };
    if s.busy || s.typed.is_empty() {
        return;
    }
    (s.busy, s.error) = (true, false);
    s.text.clear();
    let (word, turn, tx) = (s.typed.take(), s.turn, a.tx.clone());
    // The helper starts only now: one that is cancelled would count as a wrong password.
    let known = s.helper.take();
    let (user, cookie) = (q.user.clone(), q.cookie.clone());
    std::thread::spawn(move || {
        let ok = converse(known, &user, &cookie, word, &tx, turn);
        tx.send(move |a| {
            if a.s.polkit.turn != turn {
                return;
            }
            match ok {
                Ok(None) => {} // asked for more
                Ok(Some(true)) => finish(a, true),
                Ok(Some(false)) => failed(a, "Wrong password. Try again."),
                Err(e) => failed(a, &format!("Could not check the password: {e}")),
            }
        });
    });
    a.redraw("polkit");
}
fn failed(a: &mut App, why: &str) {
    let s = &mut a.s.polkit;
    (s.busy, s.error, s.visible) = (false, true, false);
    s.prompt.clear();
    if s.text.is_empty() {
        s.text = why.into();
    }
    a.redraw("polkit");
}
fn socket() -> String {
    #[cfg(debug_assertions)]
    if let Ok(p) = std::env::var("MACSHELL_POLKIT_HELPER") {
        return p;
    }
    "/run/polkit/agent-helper.socket".into()
}
/// True or false when it's decided, None when the helper wants something else typed.
fn converse(known: Option<UnixStream>, user: &str, cookie: &str, word: Secret, tx: &Tx, turn: u64) -> std::io::Result<Option<bool>> {
    let mut word = Some(word);
    let mut send = |mut s: &UnixStream| -> std::io::Result<bool> {
        let Some(w) = word.take() else { return Ok(false) };
        s.write_all(w.bytes())?;
        s.write_all(b"\n")?;
        Ok(true)
    };
    let s = match known {
        Some(s) => {
            send(&s)?;
            s
        }
        None => {
            let mut s = UnixStream::connect(socket())?;
            s.write_all(format!("{user}\n{cookie}\n").as_bytes())?;
            s
        }
    };
    // It says nothing between a question and our answer, so no line is lost in this buffer.
    for l in BufReader::new(s.try_clone()?).lines() {
        let l = l?;
        let (what, text) = l.split_once(' ').unwrap_or((&l, ""));
        let text = unescape(text);
        match what {
            "SUCCESS" => return Ok(Some(true)),
            "FAILURE" => return Ok(Some(false)),
            "PAM_PROMPT_ECHO_OFF" if send(&s)? => {}
            "PAM_PROMPT_ECHO_OFF" | "PAM_PROMPT_ECHO_ON" => {
                let visible = what.ends_with("ON");
                tx.send(move |a| {
                    let p = &mut a.s.polkit;
                    if p.turn == turn {
                        (p.busy, p.visible, p.prompt, p.helper) = (false, visible, text.trim().trim_end_matches(':').into(), Some(s));
                        a.redraw("polkit");
                    }
                });
                return Ok(None);
            }
            "PAM_ERROR_MSG" | "PAM_TEXT_INFO" => {
                let error = what == "PAM_ERROR_MSG";
                tx.send(move |a| if a.s.polkit.turn == turn {
                    let p = &mut a.s.polkit;
                    p.text = format!("{}\n{}", p.text, text.trim()).trim().into();
                    p.error = error;
                    a.redraw("polkit");
                });
            }
            _ => {}
        }
    }
    Ok(Some(false))
}
/// The helper sends what g_strescape makes: \n, \", \\ and octal numbers.
fn unescape(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        if b[i] != b'\\' || i + 1 == b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let n = b[i + 1..].iter().take(3).take_while(|c| (b'0'..b'8').contains(c)).count();
        if n > 0 {
            out.push(b[i + 1..i + 1 + n].iter().fold(0u8, |v, c| v.wrapping_mul(8).wrapping_add(c - b'0')));
            i += 1 + n;
        } else {
            out.push(match b[i + 1] { b'n' => b'\n', b't' => b'\t', b'b' | b'f' | b'r' | b'v' => b' ', c => c });
            i += 2;
        }
    }
    String::from_utf8_lossy(&out).into()
}

// ---- the window
fn open(a: &mut App) {
    a.close_popup();
    for o in a.outs.clone() {
        let w = a.open(Spec { solid: Some(Col::BLACK.a(0.3)), size: (0, 0), anchor: Anchor::all(), ..Spec::layer("polkit-dim", &o.name, |_, _| {}) });
        a.s.polkit.wins.push(w);
    }
    let out = a.focused_output();
    let top = a.out(&out).h as f32 * 0.24 - PAD;
    let w = a.open(Spec { anchor: Anchor::TOP, margin: (top as i32, 0, 0, 0), ..Spec::layer("polkit", &out, view).keys(key) });
    a.s.polkit.wins.push(w);
}
/// Done with the first request; the next one gets a fresh window.
fn finish(a: &mut App, ok: bool) {
    let s = std::mem::take(&mut a.s.polkit);
    s.wins.iter().for_each(|w| a.close(*w));
    a.s.polkit = State { queue: s.queue, turn: s.turn + 1, ..State::default() };
    if a.s.polkit.queue.is_empty() {
        return;
    }
    let r = a.s.polkit.queue.remove(0);
    std::thread::spawn(move || reply(r, ok));
    if !a.s.polkit.queue.is_empty() {
        open(a);
    }
}
fn key(a: &mut App, _: u32, k: &Key) {
    match k.sym {
        K::Escape => finish(a, false),
        K::Return | K::KP_Enter if !k.repeat => submit(a),
        _ => if !a.s.polkit.busy {
            a.s.polkit.typed.key(k);
        },
    }
}
const PAD: f32 = 30.;
fn view(a: &mut App, ui: &mut Ui) {
    let s = &a.s.polkit;
    let Some(q) = s.queue.first() else { return };
    let (x, w) = (PAD + 20., 260.);
    // The height comes from the frame before; it is drawn again when it changed.
    sheet(ui, r(PAD, PAD, 300., ui.h - 2. * PAD));
    let (primary, dim) = (ui.th.primary, ui.th.dim());
    let mut y = PAD + 20.;
    ui.glyph_filled(r(x, y, w, 46.), "lock", 46., primary);
    y += 56.;
    y += ui.para(x, y, w, &q.message, font(13.).bold(), 6, Al::Center) + 10.;
    let (text, c) = if !s.text.is_empty() {
        (s.text.as_str(), if s.error { ui.th.red } else { dim })
    } else if s.busy {
        ("Checking…", dim)
    } else {
        ("Enter your password to allow this.", dim)
    };
    y += ui.para(x, y, w, text, font(12.).color(c), 4, Al::Center) + 10.;
    let shown = if s.visible { s.typed.text().to_string() } else { s.typed.dots() };
    let field = Input { at: shown.chars().count(), text: shown, ..Input::default() };
    let prompt = if s.prompt.is_empty() { "Password" } else { &s.prompt };
    ui.input(r(x, y, w, 34.), &field, prompt, !s.busy, |_| {});
    if a.wl.mods.caps_lock {
        ui.glyph(r(x + w - 28., y, 20., 34.), "keyboard_capslock", 16., dim);
    }
    y += 44.;
    let ready = !s.typed.is_empty() && !s.busy;
    ui.button(r(x, y, 126., 28.), "Cancel", false, true, |a| finish(a, false));
    ui.button(r(x + 134., y, 126., 28.), "Allow", true, ready, submit);
    ui.resize(300. + 2. * PAD, y + 28. + 20. + PAD);
}
