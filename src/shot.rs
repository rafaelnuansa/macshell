//! Screenshots and screen recordings: taking, saving, copying. `view` has the windows.
//! grim takes the picture, wf-recorder the video.
mod view;

use crate::{app::{App, Spec, Tx, output, run}, bar, gfx::*, ipc::Answer, niri, sys, ui::Tween};
use serde_json::{Value, json};
use smithay_client_toolkit::{reexports::calloop::RegistrationToken, shell::wlr_layer::Anchor};
use std::{fs, io::Read, os::unix::process::CommandExt, path::{Path, PathBuf}, process::{Command, Stdio}, sync::Arc, time::{Duration, Instant}};
use tiny_skia::{IntSize, Pixmap};

#[derive(Default)]
pub struct State {
    /// Where the capture happens
    out: String,
    /// The screen as it was when the shortcut was pressed
    frozen: Option<Arc<Pixmap>>,
    /// The same, darker: a drag only copies from the two, which keeps it smooth.
    dark: Option<Pixmap>,
    grabbing: bool,
    /// The selection stays for the next time.
    sel: R,
    mode: Mode,
    /// Drag and release, no toolbar
    quick: bool,
    menu: bool,
    drag: Option<view::Drag>,
    pressed: Option<Instant>,
    fade: Option<Tween>,
    hint: u32,
    count: Option<Count>,
    rec: Option<Rec>,
    thumb: Option<view::Thumb>,
    /// niri tells about window captures itself; its notifications are not shown until then.
    pub mute_niri: Option<Instant>,
}
#[derive(Clone, Copy, PartialEq, Default)]
enum Mode {
    Screen,
    Window,
    #[default]
    Area,
    RecScreen,
    RecArea,
}
impl Mode {
    fn rec(self) -> bool {
        matches!(self, Mode::RecScreen | Mode::RecArea)
    }
    fn area(self) -> bool {
        matches!(self, Mode::Area | Mode::RecArea)
    }
}
struct Count {
    left: u64,
    timer: Option<RegistrationToken>,
    then: Box<dyn FnOnce(&mut App)>,
}
struct Rec {
    pid: i32,
    path: PathBuf,
    since: Instant,
    stopping: bool,
}

struct Options {
    delay: u64,
    save: bool,
    audio: String,
    thumbnail: bool,
    pointer: bool,
    shadow: bool,
    sound: bool,
}
fn options(a: &App) -> Options {
    let o = a.store.get("screenshot", "options");
    let on = |k: &str, or| o[k].as_bool().unwrap_or(or);
    Options { delay: o["delay"].as_u64().unwrap_or(0), save: on("save", true), audio: o["audio"].as_str().unwrap_or("none").into(), thumbnail: on("thumbnail", true), pointer: on("pointer", false), shadow: on("shadow", true), sound: on("sound", true) }
}
fn set_option(a: &mut App, key: &str, value: Value) {
    let mut o = a.store.get("screenshot", "options").clone();
    if !o.is_object() {
        o = json!({});
    }
    o[key] = value;
    a.set("screenshot", "options", o);
}

/// For pictures that go to the clipboard only
fn scratch() -> PathBuf {
    let env = |k: &str, or: &str| std::env::var(k).unwrap_or(or.into());
    format!("{}/macshell-shots-{}", env("XDG_RUNTIME_DIR", "/tmp"), env("WAYLAND_DISPLAY", "wayland-1").replace('/', "_")).into()
}
pub fn start(_: &mut App) {
    use std::os::unix::fs::DirBuilderExt;
    let _ = fs::remove_dir_all(scratch());
    let _ = fs::DirBuilder::new().mode(0o700).create(scratch());
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        // While recording or counting down, these stop that instead.
        ["toolbar"] => begin(a, None, false),
        ["area"] => begin(a, Some(Mode::Area), true),
        ["record"] => begin(a, Some(Mode::RecScreen), false),
        ["screen"] => {
            a.s.shot.out = a.focused_output();
            grab(a, |a, i| save_image(a, i, None));
        }
        ["window"] => {
            a.s.shot.out = a.focused_output();
            match a.focused_window().map(|w| w.id) {
                Some(id) => save_window(a, id),
                None => toast("No window to capture", ""),
            }
        }
        ["stop"] => {
            if a.s.shot.rec.is_none() {
                return Some("NOT_RECORDING".into());
            }
            stop_recording(a);
        }
        ["status"] => return Some(if a.s.shot.rec.is_some() { "recording" } else if a.find("Screenshot").is_some() { "open" } else { "idle" }.into()),
        _ => return None,
    }
    Some("SUCCESS".into())
}

fn toast(title: &str, body: &str) {
    let body = body.trim().replace('&', "&amp;").replace('<', "&lt;");
    run(&["notify-send", "-a", "macshell", "-i", "camera-photo", "--", title, &body]);
}

// ---- the way to a capture
fn begin(a: &mut App, mode: Option<Mode>, quick: bool) {
    if a.s.shot.rec.is_some() {
        return stop_recording(a);
    }
    if let Some(mut c) = a.s.shot.count.take() {
        a.cancel(&mut c.timer);
        return view::close(a, "Screenshot:countdown");
    }
    if a.find("Screenshot").is_some() {
        return close(a);
    }
    if a.s.shot.grabbing {
        return;
    }
    a.s.shot.out = a.focused_output();
    a.s.shot.grabbing = true;
    grab(a, move |a, img| a.bg(move || {
        let mut dark = (*img).clone();
        dark.data_mut().chunks_exact_mut(4).for_each(|c| c[..3].iter_mut().for_each(|c| *c = (*c as u16 * 148 >> 8) as u8));
        (img, dark)
    }, move |a, (img, dark)| {
        // An open menu is in the picture, but it must not hold the keyboard.
        a.close_popup();
        let o = a.out(&a.s.shot.out);
        let s = &mut a.s.shot;
        (s.frozen, s.dark) = (Some(img), Some(dark));
        s.quick = quick;
        // Never ready to record again; that has to be a choice each time.
        s.mode = mode.unwrap_or(if s.mode.rec() { Mode::Area } else { s.mode });
        if quick || s.sel.right() > o.w as f32 || s.sel.bottom() > o.h as f32 {
            s.sel = R::default();
        }
        (s.menu, s.drag, s.fade) = (false, None, None);
        s.grabbing = false;
        view::open(a);
    }));
}
fn close(a: &mut App) {
    (a.s.shot.frozen, a.s.shot.dark) = (None, None);
    view::close(a, "Screenshot");
}
/// Takes a picture of the whole output.
fn grab(a: &mut App, done: impl FnOnce(&mut App, Arc<Pixmap>) + Send + 'static) {
    // A menu or Spotlight that asked for this is not part of the picture. Waited for only once:
    // a window that gets no more frames would never finish fading.
    if a.fading() {
        a.after(240, move |a| shoot(a, done));
    } else {
        shoot(a, done);
    }
}
fn shoot(a: &mut App, done: impl FnOnce(&mut App, Arc<Pixmap>) + Send + 'static) {
    let mut args = vec!["-t".into(), "ppm".into(), "-o".into(), a.s.shot.out.clone()];
    if options(a).pointer {
        args.push("-c".into());
    }
    args.push("-".into());
    a.bg(move || {
        let o = Command::new("grim").args(args).output().map_err(|e| e.to_string())?;
        ppm(&o.stdout).ok_or_else(|| String::from_utf8_lossy(&o.stderr).to_string())
    }, |a, r| {
        match r {
            Ok(i) => done(a, Arc::new(i)),
            Err(e) => {
                a.s.shot.grabbing = false;
                toast("Screenshot failed", &e);
            }
        }
    });
}
/// "P6\nWIDTH HEIGHT\n255\n" and RGB
fn ppm(d: &[u8]) -> Option<Pixmap> {
    let mut at = 0;
    let mut word = || {
        let n = d[at..].iter().position(|c| c.is_ascii_whitespace())?;
        let w = std::str::from_utf8(&d[at..at + n]).ok()?;
        at += n + 1;
        Some(w)
    };
    if word()? != "P6" {
        return None;
    }
    let (w, h): (u32, u32) = (word()?.parse().ok()?, word()?.parse().ok()?);
    word()?;
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    d[at..].chunks_exact(3).for_each(|c| v.extend_from_slice(&[c[2], c[1], c[0], 255]));
    Pixmap::from_vec(v, IntSize::from_wh(w, h)?)
}

fn capture(a: &mut App) {
    let s = &a.s.shot;
    if s.mode.area() && !view::selected(s) {
        return;
    }
    let (mode, delay) = (s.mode, options(a).delay);
    let region = mode.area().then(|| r(s.sel.x.round(), s.sel.y.round(), s.sel.w.round(), s.sel.h.round()));
    let frozen = a.s.shot.frozen.take();
    close(a);
    match mode {
        Mode::Window => {
            a.s.shot.hint = view::hint(a);
            a.bg(|| niri::request(&json!("PickWindow")).and_then(|v| v["PickedWindow"]["id"].as_u64()), move |a, id| {
                a.close(a.s.shot.hint);
                if let Some(id) = id {
                    after(a, delay, move |a| save_window(a, id));
                }
            });
        }
        Mode::Screen | Mode::Area if delay == 0 => if let Some(i) = frozen { save_image(a, i, region) },
        // The overlay needs a moment to leave the screen before anything live is captured.
        _ => after(a, delay, move |a| {
            a.after(120, move |a| if mode.rec() { record(a, region) } else { grab(a, move |a, i| save_image(a, i, region)) });
        }),
    }
}
/// Counts down on the screen first.
fn after(a: &mut App, seconds: u64, then: impl FnOnce(&mut App) + 'static) {
    if seconds == 0 {
        return then(a);
    }
    let timer = Some(a.after(1000, tick));
    a.s.shot.count = Some(Count { left: seconds, timer, then: Box::new(then) });
    view::countdown(a);
}
fn tick(a: &mut App) {
    let Some(mut c) = a.s.shot.count.take() else { return };
    c.left -= 1;
    if c.left == 0 {
        view::close(a, "Screenshot:countdown");
        return (c.then)(a);
    }
    c.timer = Some(a.after(1000, tick));
    a.s.shot.count = Some(c);
    a.redraw("Screenshot:countdown");
}

// ---- pictures
fn target(a: &App) -> PathBuf {
    let dir = if options(a).save { PathBuf::from(sys::home()).join("Pictures/Screenshots") } else { scratch() };
    dir.join(format!("Screenshot {}.png", bar::time("%Y-%m-%d at %H.%M.%S", None)))
}
fn scale(a: &App, out: &str) -> f32 {
    a.wins.iter().find(|w| w.spec.name == "bar" && w.spec.output == out).map_or(1., |w| w.scale)
}
fn write(path: &Path, data: &[u8], size: (u32, u32), color: image::ExtendedColorType) -> Result<(), String> {
    use image::{ImageEncoder, codecs::png::*};
    let _ = fs::create_dir_all(path.parent().unwrap());
    let f = fs::File::create(path).map_err(|e| e.to_string())?;
    PngEncoder::new_with_quality(std::io::BufWriter::new(f), CompressionType::Fast, FilterType::Adaptive).write_image(data, size.0, size.1, color).map_err(|e| e.to_string())
}
/// `region` in the logical pixels of the output
fn save_image(a: &mut App, img: Arc<Pixmap>, region: Option<R>) {
    let (path, o, px) = (target(a), a.out(&a.s.shot.out), view::preview_size(scale(a, &a.s.shot.out)));
    a.bg(move || {
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let b = region.unwrap_or(r(0., 0., o.w as f32, o.h as f32));
        let (kx, ky) = (iw / o.w as f32, ih / o.h as f32);
        let (x, y) = ((b.x * kx).round().min(iw - 1.) as usize, (b.y * ky).round().min(ih - 1.) as usize);
        let (x2, y2) = (((b.right() * kx).round().min(iw) as usize).max(x + 1), ((b.bottom() * ky).round().min(ih) as usize).max(y + 1));
        let mut rgb = Vec::with_capacity((x2 - x) * (y2 - y) * 3);
        for row in img.data().chunks_exact(iw as usize * 4).take(y2).skip(y) {
            row[x * 4..x2 * 4].chunks_exact(4).for_each(|c| rgb.extend_from_slice(&[c[2], c[1], c[0]]));
        }
        drop(img);
        let size = ((x2 - x) as u32, (y2 - y) as u32);
        write(&path, &rgb, size, image::ExtendedColorType::Rgb8)?;
        let all = image::DynamicImage::ImageRgb8(image::RgbImage::from_raw(size.0, size.1, rgb).unwrap());
        Ok((path, small(all, px)))
    }, saved);
}
fn small(i: image::DynamicImage, px: (u32, u32)) -> Pixmap {
    let i = if i.width() > px.0 || i.height() > px.1 { i.thumbnail(px.0, px.1) } else { i };
    from_rgba(i.into_rgba8())
}
fn save_window(a: &mut App, id: u64) {
    let (path, o) = (target(a), options(a));
    let space = a.s.niri.windows.iter().find(|w| w.id == id).and_then(|w| w.workspace);
    let out = a.s.niri.spaces.iter().find(|s| Some(s.id) == space).map_or(a.s.shot.out.clone(), |s| s.output.clone());
    let k = scale(a, &out);
    a.s.shot.mute_niri = Some(Instant::now() + Duration::from_secs(5));
    a.bg(move || {
        let raw = scratch().join(format!("window-{id}.png"));
        niri::request(&json!({ "Action": { "ScreenshotWindow": { "id": id, "write_to_disk": true, "show_pointer": o.pointer, "path": raw } } })).ok_or("niri refused")?;
        // niri answers before the file is on disk.
        let img = (0..100).find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            load(&raw, u32::MAX, u32::MAX, false)
        });
        let _ = fs::remove_file(&raw);
        let mut img = img.ok_or("The picture of the window never arrived")?;
        round_corners(&mut img, 16. * k);
        if o.shadow {
            img = with_shadow(&img).ok_or("The picture is too large")?;
        }
        let size = (img.width(), img.height());
        swap(&mut img);
        let rgba = image::RgbaImage::from_raw(size.0, size.1, img.take_demultiplied()).unwrap();
        write(&path, &rgba, size, image::ExtendedColorType::Rgba8)?;
        Ok((path, small(rgba.into(), view::preview_size(k))))
    }, saved);
}
/// niri hands back square corners.
fn round_corners(p: &mut Pixmap, rad: f32) {
    let (w, h) = (p.width() as usize, p.height() as usize);
    let n = (rad.ceil() as usize).min(w / 2).min(h / 2);
    let data = p.data_mut();
    for y in 0..n {
        for x in 0..n {
            let d = (rad - x as f32 - 0.5).hypot(rad - y as f32 - 0.5);
            let k = (rad - d + 0.5).clamp(0., 1.);
            for (x, y) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                data[(y * w + x) * 4..][..4].iter_mut().for_each(|c| *c = (*c as f32 * k) as u8);
            }
        }
    }
}
fn with_shadow(img: &Pixmap) -> Option<Pixmap> {
    const PAD: u32 = 64;
    const DROP: usize = 22;
    let mut p = Pixmap::new(img.width() + 2 * PAD, img.height() + 2 * PAD)?;
    let (w, iw, pad) = (p.width() as usize * 4, img.width() as usize * 4, PAD as usize);
    let rows = |dy: usize| move |y: usize| (y + pad + dy) * w + pad * 4;
    for (y, row) in img.data().chunks_exact(iw).enumerate() {
        let at = rows(DROP)(y);
        for (d, s) in p.data_mut()[at..at + iw].chunks_exact_mut(4).zip(row.chunks_exact(4)) {
            d[3] = (s[3] as u32 * 55 / 100) as u8;
        }
    }
    blur(&mut p, 24);
    for (y, row) in img.data().chunks_exact(iw).enumerate() {
        let at = rows(0)(y);
        for (d, s) in p.data_mut()[at..at + iw].chunks_exact_mut(4).zip(row.chunks_exact(4)) {
            let k = 255 - s[3] as u32;
            d.iter_mut().zip(s).for_each(|(d, s)| *d = (*s as u32 + *d as u32 * k / 255).min(255) as u8);
        }
    }
    Some(p)
}
fn saved(a: &mut App, r: Result<(PathBuf, Pixmap), String>) {
    let (path, preview) = match r {
        Ok(r) => r,
        Err(e) => return toast("Screenshot failed", &e),
    };
    let o = options(a);
    copy(&path, false);
    if o.sound {
        run(&["pw-play", "/usr/share/sounds/freedesktop/stereo/camera-shutter.oga"]);
    }
    if o.thumbnail {
        view::show_thumb(a, path, Some(preview), false);
    } else {
        toast(if o.save { "Screenshot saved and copied" } else { "Screenshot copied" }, "");
    }
}

// ---- what the thumbnail's buttons do
fn copy(path: &Path, video: bool) {
    let p = path.to_string_lossy();
    if video {
        let url: String = p.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        run(&["wl-copy", "-t", "text/uri-list", &format!("file://{url}")]);
    } else {
        run(&["sh", "-c", "exec wl-copy -t image/png < \"$1\"", "sh", &p]);
    }
}
fn markup(a: &mut App, path: &Path) {
    let p = path.to_string_lossy();
    a.niri_spawn(&["satty", "--filename", &p, "--output-filename", &p, "--copy-command", "wl-copy", "--early-exit", "--initial-tool", "arrow"]);
}
fn copy_text(a: &mut App, path: &Path) {
    // More threads only make it slower.
    let p = path.to_string_lossy().to_string();
    a.bg(move || output(&["env", "OMP_THREAD_LIMIT=1", "tesseract", &p, "-", "-l", "eng+ind"]), |_, (text, ok)| match text.trim() {
        _ if !ok => toast("Text recognition failed", ""),
        "" => toast("No text found", ""),
        t => {
            run(&["wl-copy", "--", t]);
            toast("Text copied", t);
        }
    });
}
fn trash(a: &mut App, path: &Path) {
    let p = path.to_path_buf();
    a.bg(move || if !output(&["gio", "trash", &p.to_string_lossy()]).1 {
        // The runtime directory has no trash.
        let _ = fs::remove_file(p);
    }, |_, _| {});
}

// ---- recording
fn record(a: &mut App, region: Option<R>) {
    let dir = PathBuf::from(sys::home()).join("Videos/Screen Recordings");
    let _ = fs::create_dir_all(&dir);
    let path = dir.join(format!("Screen Recording {}.mp4", bar::time("%Y-%m-%d at %H.%M.%S", None)));
    let mut c = Command::new("wf-recorder");
    c.arg("-y").arg("-f").arg(&path);
    // yuv420p needs even sides.
    c.args(["-c", "libx264", "-x", "yuv420p", "-p", "preset=veryfast", "-p", "crf=20", "-F", "crop=trunc(iw/2)*2:trunc(ih/2)*2"]);
    let out = a.s.shot.out.clone();
    match region {
        Some(b) => {
            let at = a.wl_output(&out).and_then(|o| a.wl.outputs.info(&o)?.logical_position).unwrap_or_default();
            c.arg("-g").arg(format!("{},{} {}x{}", at.0 + b.x as i32, at.1 + b.y as i32, b.w, b.h));
        }
        None => { c.arg("-o").arg(&out); }
    }
    match options(a).audio.as_str() {
        "none" => {}
        k => { c.args(["--audio-backend=pulse", if k == "mic" { "--audio=@DEFAULT_SOURCE@" } else { "--audio=@DEFAULT_MONITOR@" }]); }
    }
    // The file gets finished even when the shell ends.
    unsafe { c.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGINT); Ok(()) }) };
    let mut child = match c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() {
        Ok(c) => c,
        Err(e) => return toast("Recording failed", &format!("wf-recorder: {e}")),
    };
    a.s.shot.rec = Some(Rec { pid: child.id() as i32, path, since: Instant::now(), stopping: false });
    let tx: Tx = a.tx.clone();
    std::thread::spawn(move || {
        let mut log = vec![];
        let _ = child.stderr.take().unwrap().read_to_end(&mut log);
        let _ = child.wait();
        tx.send(move |a| recorded(a, &String::from_utf8_lossy(&log)));
    });
    view::pill(a);
}
/// wf-recorder writes a picture only when the screen changes, drops the last one, and notices
/// SIGINT only with the next. So the screen changes a few times first, in a way nobody sees.
fn stop_recording(a: &mut App) {
    if let Some(r) = a.s.shot.rec.as_mut().filter(|r| !r.stopping) {
        r.stopping = true;
        flash(a, false);
    }
}
fn flash(a: &mut App, last: bool) {
    let out = a.s.shot.out.clone();
    let w = a.open(Spec { solid: Some(Col::BLACK.a(0.004)), size: (0, 0), anchor: Anchor::all(), ..Spec::layer("Screenshot:end", &out, |_, _| {}) });
    a.after(100, move |a| {
        if let Some(r) = a.s.shot.rec.as_ref().filter(|_| last) {
            unsafe { libc::kill(r.pid, libc::SIGINT) };
        }
        a.close(w);
        if !last {
            a.after(100, |a| flash(a, true));
        }
    });
}
fn recorded(a: &mut App, log: &str) {
    view::close(a, "Screenshot:recording");
    let Some(rec) = a.s.shot.rec.take() else { return };
    if !rec.stopping {
        let n = log.char_indices().rev().nth(600).map_or(0, |c| c.0);
        return toast("Recording stopped unexpectedly", &log[n..]);
    }
    let px = view::preview_size(scale(a, &a.s.shot.out));
    a.bg(move || {
        let still = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&rec.path).args(["-frames:v", "1", "-f", "image2pipe", "-c:v", "png", "-"]).stdin(Stdio::null()).output();
        (rec.path, still.ok().and_then(|o| decode(&o.stdout, px.0, px.1, false)))
    }, |a, (path, still)| match still {
        None => toast("The recording could not be read", &path.to_string_lossy()),
        still if options(a).thumbnail => view::show_thumb(a, path, still, true),
        _ => toast("Recording saved", &path.to_string_lossy()),
    });
}
