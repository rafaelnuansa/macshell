//! The login screen, talking to greetd: a length, then JSON, over $GREETD_SOCK.
//! `publish` is the other side: the desktop leaves its wallpaper and picture for it.
use crate::{app::{App, Spec, Tx}, apps::on_path, gfx::*, login::{self, Secret, User}, ui::*};
use serde_json::{Value, json};
use smithay_client_toolkit::{seat::keyboard::Keysym as K, shell::wlr_layer::{Anchor, KeyboardInteractivity}};
use std::{fs, io::{self, Read, Write}, os::unix::net::UnixStream, path::{Path, PathBuf}};

struct Session {
    id: String,
    name: String,
    exec: String,
    desktop: String, // "niri" or "ubuntu:GNOME"
}
#[derive(Default)]
pub struct State {
    users: Vec<User>,
    user: usize,
    sessions: Vec<Session>,
    session: usize,
    /// The list of sessions is open, with this one marked
    list: Option<usize>,
    /// Has the password field
    out: String,
    /// greetd waits for another answer here
    talk: Option<UnixStream>,
    last: Value,
}
const LAST: &str = "last.json"; // {"user": name, "sessions": {name: id}}

fn read(p: impl AsRef<Path>) -> String {
    fs::read_to_string(p).unwrap_or_default()
}
fn users() -> Vec<User> {
    #[allow(unused_mut)]
    let mut file = "/etc/passwd".to_string();
    #[cfg(debug_assertions)]
    if let Ok(f) = std::env::var("MACSHELL_PASSWD") {
        file = f;
    }
    let no = ["nologin", "false", ""];
    read(file).lines().filter_map(User::parse).filter(|u| (1000..=60000).contains(&u.uid) && !no.contains(&u.shell.rsplit('/').next().unwrap_or(""))).collect()
}
fn sessions() -> Vec<Session> {
    let mut v: Vec<Session> = vec![];
    for dir in ["/usr/local/share/wayland-sessions", "/usr/share/wayland-sessions"] {
        for f in fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
            let (text, id) = (read(&f), f.file_stem().unwrap_or_default().to_string_lossy().into_owned());
            let main = text.split("\n[").next().unwrap_or("");
            let get = |k: &str| main.lines().find_map(|l| l.strip_prefix(k)?.trim_start().strip_prefix('=')).unwrap_or("").trim().to_string();
            // Codes like %U make no sense here.
            let exec = get("Exec").split_whitespace().filter(|w| !w.starts_with('%')).collect::<Vec<_>>().join(" ");
            let there = |c: String| c.is_empty() || Path::new(&c).is_file() || on_path(&c);
            let usable = f.extension().is_some_and(|e| e == "desktop") && !exec.is_empty() && get("Hidden") != "true" && get("NoDisplay") != "true" && there(get("TryExec"));
            if usable && !v.iter().any(|s| s.id == id) {
                let name = Some(get("Name")).filter(|n| !n.is_empty()).unwrap_or(id.clone());
                let desktop = get("DesktopNames").trim_end_matches(';').replace(';', ":");
                v.push(Session { id, name, exec, desktop });
            }
        }
    }
    v.sort_by_key(|s| s.name.to_lowercase());
    v
}

pub fn start(a: &mut App) {
    let last: Value = serde_json::from_str(&read(a.store.dir.join(LAST))).unwrap_or_default();
    (a.s.greeter.users, a.s.greeter.sessions) = (users(), sessions());
    let n = a.s.greeter.users.iter().position(|u| last["user"] == u.name.as_str()).unwrap_or(0);
    a.s.greeter.last = last;
    login::begin(a);
    choose_user(a, n);
    if a.s.greeter.users.is_empty() {
        a.s.login.message = "There is no user to log in".into();
    } else if a.s.greeter.sessions.is_empty() {
        a.s.login.message = "No desktop is installed in /usr/share/wayland-sessions".into();
    }
}
pub fn outputs_changed(a: &mut App) {
    // The laptop's own screen when it is on
    let first = a.outs.iter().find(|o| o.name.starts_with("eDP")).or(a.outs.first()).map_or(String::new(), |o| o.name.clone());
    let gone: Vec<u32> = a.wins.iter().filter(|w| !a.outs.iter().any(|o| o.name == w.spec.output)).map(|w| w.id).collect();
    gone.into_iter().for_each(|w| a.close(w));
    a.s.greeter.out = first.clone();
    for o in a.outs.clone() {
        let keyboard = if o.name == first { KeyboardInteractivity::Exclusive } else { KeyboardInteractivity::None };
        match a.wins.iter().find(|w| w.spec.output == o.name).map(|w| w.id) {
            Some(w) => a.place(w, |s| s.keyboard = keyboard),
            None => {
                a.open(Spec { anchor: Anchor::all(), size: (0, 0), mods: Some(login::mods), keyboard, ..Spec::layer("greeter", &o.name, view).keys(key) });
            }
        }
    }
}

fn choose_user(a: &mut App, n: usize) {
    hang_up(a);
    let g = &mut a.s.greeter;
    let Some(u) = g.users.get(n) else { return };
    let find = |id: &str| g.sessions.iter().position(|s| s.id == id);
    g.session = g.last["sessions"][&u.name].as_str().and_then(find).or(find("niri")).unwrap_or(0);
    g.user = n;
    a.redraw("greeter");
}
/// Ends a half done login
fn hang_up(a: &mut App) {
    if let Some(mut t) = a.s.greeter.talk.take() {
        std::thread::spawn(move || ask(&mut t, &json!({ "type": "cancel_session" })));
    }
    let l = &mut a.s.login;
    l.typed.clear();
    l.message.clear();
    l.prompt.clear();
    l.visible = false;
}

fn key(a: &mut App, _: u32, k: &Key) {
    let g = &mut a.s.greeter;
    let n = g.sessions.len();
    let step = match k.sym {
        K::Up | K::Left => -1,
        K::Down | K::Right => 1,
        _ => 0,
    };
    let enter = matches!(k.sym, K::Return | K::KP_Enter | K::space);
    a.redraw("greeter");
    let g = &mut a.s.greeter;
    if let Some(at) = g.list {
        match k.sym {
            _ if step != 0 => g.list = Some((at as i32 + step).rem_euclid(n as i32) as usize),
            _ if enter => (g.session, g.list) = (at, None),
            K::Escape | K::Tab => g.list = None,
            _ => {}
        }
        return;
    }
    let extra = (n > 1) as usize;
    if a.s.login.focus == 4 && (enter || step != 0) {
        g.list = Some(g.session);
    } else if a.s.login.focus == 0 && step != 0 {
        let users = g.users.len() as i32;
        if users > 1 && !a.s.login.busy {
            let to = (g.user as i32 + step).rem_euclid(users) as usize;
            choose_user(a, to);
        }
    } else if k.sym == K::Escape && !a.s.login.busy {
        hang_up(a);
        a.s.login.focus = 0;
    } else if login::key(a, k, extra) {
        submit(a);
    }
}

// ---- greetd
enum Step {
    /// Something else has to be typed
    Ask(UnixStream, String, bool),
    Started,
    Failed(String),
}
fn send(s: &mut UnixStream, body: &[u8]) -> io::Result<Value> {
    s.write_all(&(body.len() as u32).to_ne_bytes())?;
    s.write_all(body)?;
    let mut n = [0; 4];
    s.read_exact(&mut n)?;
    let mut b = vec![0; (u32::from_ne_bytes(n) as usize).min(1 << 20)];
    s.read_exact(&mut b)?;
    Ok(serde_json::from_slice(&b)?)
}
fn ask(s: &mut UnixStream, v: &Value) -> io::Result<Value> {
    send(s, v.to_string().as_bytes())
}
/// Written by hand, as serde would leave copies of the password in memory.
fn answer(s: &mut UnixStream, word: Secret) -> io::Result<Value> {
    let mut b = Vec::with_capacity(word.bytes().len() * 2 + 80);
    b.extend_from_slice(br#"{"type":"post_auth_message_response","response":""#);
    for c in word.bytes() {
        if matches!(c, b'"' | b'\\') {
            b.push(b'\\');
        }
        b.push(*c);
    }
    b.extend_from_slice(b"\"}");
    let r = send(s, &b);
    login::wipe(&mut b);
    r
}

fn submit(a: &mut App) {
    if a.s.login.busy {
        return;
    }
    let g = &mut a.s.greeter;
    let (Some(u), Some(s)) = (g.users.get(g.user), g.sessions.get(g.session)) else { return };
    let (user, exec, talk, tx) = (u.name.clone(), s.exec.clone(), g.talk.take(), a.tx.clone());
    let env = vec!["XDG_SESSION_TYPE=wayland".to_string(), format!("XDG_CURRENT_DESKTOP={}", s.desktop), format!("XDG_SESSION_DESKTOP={}", s.id), format!("DESKTOP_SESSION={}", s.id)];
    let l = &mut a.s.login;
    let word = l.typed.take();
    l.busy = true;
    l.message.clear();
    // Without a password greetd is asked all the same: some users have none.
    let word = (talk.is_some() || !word.is_empty()).then_some(word);
    a.redraw("greeter");
    a.bg(move || converse(talk, &user, &exec, &env, word, &tx).unwrap_or_else(|e| Step::Failed(format!("The login service (greetd) does not answer: {e}"))), |a, r| {
        let l = &mut a.s.login;
        (l.busy, l.visible) = (false, false);
        l.prompt.clear();
        match r {
            Step::Ask(t, prompt, visible) => {
                (l.prompt, l.visible) = (prompt, visible);
                a.s.greeter.talk = Some(t);
            }
            Step::Failed(m) => login::fail(a, &m),
            Step::Started => {
                l.busy = true;
                remember(a);
                // greetd waits for us, and then for our niri, to end.
                a.exit = true;
            }
        }
        a.redraw("greeter");
    });
}
fn converse(talk: Option<UnixStream>, user: &str, exec: &str, env: &[String], mut word: Option<Secret>, tx: &Tx) -> io::Result<Step> {
    let (mut s, mut r) = match talk {
        Some(mut s) => {
            let r = answer(&mut s, word.take().unwrap_or_default())?;
            (s, r)
        }
        None => {
            let path = std::env::var("GREETD_SOCK").map_err(|_| io::Error::other("GREETD_SOCK is not set"))?;
            let mut s = UnixStream::connect(path)?;
            // Something may be left from a greeter that crashed.
            ask(&mut s, &json!({ "type": "cancel_session" }))?;
            let r = ask(&mut s, &json!({ "type": "create_session", "username": user }))?;
            (s, r)
        }
    };
    let mut notes: Vec<String> = vec![];
    let mut starting = false;
    loop {
        let text = |k: &str| r[k].as_str().unwrap_or("").trim().to_string();
        match (text("type").as_str(), text("auth_message_type").as_str()) {
            ("success", _) if starting => return Ok(Step::Started),
            ("success", _) => {
                starting = true;
                r = ask(&mut s, &json!({ "type": "start_session", "cmd": [exec], "env": env }))?;
            }
            ("auth_message", "secret") if word.is_some() => r = answer(&mut s, word.take().unwrap())?,
            ("auth_message", kind @ ("secret" | "visible")) => {
                let prompt = text("auth_message").trim_end_matches(':').to_string();
                return Ok(Step::Ask(s, prompt, kind == "visible"));
            }
            ("auth_message", _) => {
                notes.push(text("auth_message"));
                let m = notes.join("\n");
                tx.send(move |a| {
                    a.s.login.message = m;
                    a.redraw("greeter");
                });
                r = ask(&mut s, &json!({ "type": "post_auth_message_response", "response": null }))?;
            }
            (_, _) => {
                let why = text("description");
                let _ = ask(&mut s, &json!({ "type": "cancel_session" }));
                return Ok(Step::Failed(match text("error_type").as_str() {
                    "auth_error" if notes.is_empty() => "Wrong password".into(),
                    "auth_error" => notes.join("\n"),
                    _ if starting => format!("The desktop did not start: {why}"),
                    _ => format!("Could not log in: {why}"),
                }));
            }
        }
    }
}
fn remember(a: &mut App) {
    let g = &mut a.s.greeter;
    let (u, s) = (g.users[g.user].name.clone(), g.sessions[g.session].id.clone());
    let mut all = g.last["sessions"].as_object().cloned().unwrap_or_default();
    all.insert(u.clone(), s.into());
    let tmp = a.store.dir.join(".last.new");
    let text = json!({ "user": u, "sessions": all }).to_string();
    if let Err(e) = fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, a.store.dir.join(LAST))) {
        eprintln!("greeter: {e}");
    }
}

// ---- look
fn view(a: &mut App, ui: &mut Ui) {
    let dir = a.store.dir.to_string_lossy().into_owned();
    login::scene(a, ui, &format!("{dir}/wallpaper.jpg"));
    if ui.out != a.s.greeter.out {
        return;
    }
    let (y, face) = login::top(a, ui);
    let g = &a.s.greeter;
    // The chosen one in the middle of at most seven
    let (n, at) = (g.users.len(), g.user);
    let first = at.saturating_sub(3).min(n.saturating_sub(7));
    let shown = n.min(7);
    let cell = (face * 0.8 + 52.).max(110.);
    let mut x = ui.w / 2. - shown as f32 * cell / 2.;
    for (i, u) in g.users.iter().enumerate().skip(first).take(shown) {
        let b = r(x, y - 6., cell, face + 34.);
        x += cell;
        let on = i == at;
        let over = !on && ui.click(b, move |a| if !a.s.login.busy { choose_user(a, i) });
        let (d, o) = if on { (face, 1.) } else { (face * 0.76, if over { 0.9 } else { 0.6 }) };
        let file = [format!("{dir}/face-{}.png", u.name), format!("/var/lib/AccountsService/icons/{}", u.name)].into_iter().find(|f| Path::new(f).exists()).unwrap_or_default();
        login::avatar(ui, r(b.cx() - d / 2., y + (face - d) / 2., d, d), &u.full, &file, o);
        let w = if n == 1 { ui.w } else { cell - 6. };
        ui.text(r(b.cx() - w / 2., y + face + 8., w, 20.), &u.full, if on { font(if face > 70. { 18. } else { 14. }).semi() } else { font(12.) }.color(Col::WHITE.a(o)), Al::Center);
    }
    login::form(a, ui, submit);
    if a.s.greeter.sessions.len() > 1 {
        chooser(a, ui);
    }
}
fn chooser(a: &mut App, ui: &mut Ui) {
    let g = &a.s.greeter;
    let f = font(13.).medium().color(Col::WHITE);
    let name = g.sessions[g.session].name.clone();
    let w = ui.width(&name, f).min(220.);
    let b = r(22., ui.h - 52., w + 46., 30.);
    let list = g.list;
    if list.is_some() {
        // A click elsewhere closes it.
        ui.press(ui.all(), |a, _| {
            a.s.greeter.list = None;
            a.redraw("greeter");
        });
    }
    let over = ui.click(b, |a| {
        a.s.greeter.list = Some(a.s.greeter.session);
        a.s.login.focus = 4;
        a.redraw("greeter");
    });
    let on = a.s.login.focus == 4;
    ui.c.rect(b, 15., Col::WHITE.a(if on || over { 0.28 } else { 0.18 }));
    ui.c.border(b, 15., 1., Col::WHITE.a(if on { 0.5 } else { 0.2 }));
    ui.text(r(b.x + 14., b.y, w + 1., b.h), &name, f, Al::Left);
    ui.glyph(r(b.right() - 28., b.y, 18., b.h), "unfold_more", 16., Col::WHITE.a(0.8));
    let Some(mark) = list else { return };
    let names: Vec<String> = a.s.greeter.sessions.iter().map(|s| s.name.clone()).collect();
    let w = names.iter().map(|n| ui.width(n, f)).fold(140., f32::max).min(320.) + 50.;
    let h = names.len() as f32 * 28. + 12.;
    let p = r(b.x, b.y - h - 8., w, h);
    ui.c.shadow(p, 12., 22., 8., 0.4);
    ui.c.rect(p, 12., Col(0.16, 0.16, 0.18, 0.97));
    ui.c.border(p, 12., 1., Col::WHITE.a(0.17));
    for (i, n) in names.iter().enumerate() {
        let row = r(p.x + 6., p.y + 6. + i as f32 * 28., w - 12., 28.);
        ui.enter(row, move |a, on| if on && a.s.greeter.list.is_some() {
            a.s.greeter.list = Some(i);
            a.redraw("greeter");
        });
        ui.click(row, move |a| {
            (a.s.greeter.session, a.s.greeter.list) = (i, None);
            a.s.login.focus = 0;
            a.redraw("greeter");
        });
        if i == mark {
            ui.c.rect(row, 7., ui.th.primary);
        }
        if i == a.s.greeter.session {
            ui.glyph(r(row.x + 5., row.y, 18., 28.), "check", 15., ui.th.on);
        }
        ui.text(r(row.x + 27., row.y, row.w - 34., 28.), n, f, Al::Left);
    }
}

// ---- the desktop's side
/// Leaves wallpaper, picture, font, clock and battery style where the login screen may read them.
/// Does nothing where greeter/install.sh didn't run.
pub fn publish(a: &App) {
    #[allow(unused_mut)]
    let mut dir = PathBuf::from("/var/cache/macshell-greeter");
    #[cfg(debug_assertions)]
    if let Ok(d) = std::env::var("MACSHELL_GREETER_DIR") {
        dir = d.into();
    }
    let Some(user) = login::user(unsafe { libc::getuid() }).filter(|_| dir.is_dir() && !a.greeter) else { return };
    let look = json!({ "clock": { "hours24": a.store.bool("clock", "hours24", true) }, "look": { "style": crate::styles::of(&a.store).id, "theme": a.store.get("look", "theme"), "accent": a.store.get("look", "accent"), "customBase": a.store.get("look", "customBase"), "customInk": a.store.get("look", "customInk"), "corners": a.store.get("look", "corners"), "reduceMotion": a.theme.calm, "font": a.store.get("look", "font"), "glyphs": a.store.get("look", "glyphs") }, "login": a.store.data["login"], "battery": a.store.data["battery"], "lock": { "message": a.store.get("lock", "message") } });
    let (paper, face) = (login::background(a), format!("{}/.face", crate::sys::home()));
    // One after the other: they share temporary files.
    static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    std::thread::spawn(move || {
        let _busy = BUSY.lock();
        let done = put(&dir, "settings.json", look.to_string().as_bytes())
            .and_then(|_| picture(&dir, &paper, "wallpaper.jpg", 2560, image::ImageFormat::Jpeg))
            .and_then(|_| picture(&dir, &face, &format!("face-{}.png", user.name), 256, image::ImageFormat::Png));
        if let Err(e) = done {
            eprintln!("greeter: {}: {e}", dir.display());
        }
    });
}
/// Never follows a link that somebody left there
fn put(dir: &Path, name: &str, data: &[u8]) -> io::Result<()> {
    let tmp = dir.join(format!(".{name}.new"));
    let _ = fs::remove_file(&tmp);
    fs::File::create_new(&tmp)?.write_all(data)?;
    fs::rename(&tmp, dir.join(name))
}
/// Made anew only when the source is newer or another file
fn picture(dir: &Path, from: &str, name: &str, max: u32, kind: image::ImageFormat) -> io::Result<()> {
    use std::hash::{Hash, Hasher};
    let Ok(m) = fs::metadata(from) else { return Ok(()) };
    let mut h = std::hash::DefaultHasher::new();
    (from, m.modified()?, m.len()).hash(&mut h);
    let (mark, id) = (format!(".{name}.id"), format!("{:x}", h.finish()));
    if dir.join(name).exists() && read(dir.join(&mark)) == id {
        return Ok(());
    }
    let Some(mut p) = load(Path::new(from), max, max, false) else { return Ok(()) };
    swap(&mut p);
    let (w, h) = (p.width(), p.height());
    let img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_raw(w, h, p.take()).unwrap());
    let mut out = io::Cursor::new(vec![]);
    let img = if kind == image::ImageFormat::Jpeg { img.into_rgb8().into() } else { img };
    img.write_to(&mut out, kind).map_err(io::Error::other)?;
    put(dir, name, out.get_ref())?;
    put(dir, &mark, id.as_bytes())
}
