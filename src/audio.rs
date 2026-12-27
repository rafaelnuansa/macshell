//! Volume, microphone and sound devices, through pactl
use crate::{app::{App, output}, dbus, ipc::Answer, osd};
use serde_json::Value;
use std::{io::{BufRead, BufReader}, os::unix::process::CommandExt, process::{Command, Stdio}, sync::mpsc, time::{Duration, Instant}};

#[derive(Default, Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String, // for the server
    pub label: String,
    pub current: bool,
    pub index: u64,
}
/// An app that plays or records
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Stream {
    pub id: u64,
    /// It records
    pub input: bool,
    pub name: String,
    /// What it plays, when it says so
    pub title: String,
    /// Names its icon may have
    pub icons: Vec<String>,
    pub volume: f32,
    pub muted: bool,
    device: u64,
}
#[derive(Default)]
pub struct State {
    pub volume: f32, // 0..1
    pub muted: bool,
    pub mic: f32,
    pub mic_muted: bool,
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
    pub apps: Vec<Stream>,
    app: Latest,
    defaults: (String, String),
    wish: Option<mpsc::Sender<u32>>,
    out: Latest,
    input: Latest,
    late: bool,
    app_late: bool,
}

/// One write at a time; of those that wait only the latest counts.
#[derive(Default)]
pub struct Latest {
    next: Option<Box<dyn FnOnce() + Send>>,
    busy: bool,
    at: Option<Instant>,
}
impl Latest {
    /// Just written: what the system reports may still be older.
    pub fn settling(&self) -> bool {
        self.busy || self.at.is_some_and(|t| t.elapsed() < Duration::from_millis(250))
    }
}
pub fn write(a: &mut App, of: fn(&mut App) -> &mut Latest, work: impl FnOnce() + Send + 'static) {
    of(a).next = Some(Box::new(work));
    push(a, of);
}
fn push(a: &mut App, of: fn(&mut App) -> &mut Latest) {
    let l = of(a);
    l.at = Some(Instant::now());
    if l.busy {
        return;
    }
    if let Some(w) = l.next.take() {
        l.busy = true;
        a.bg(w, move |a, _| {
            of(a).busy = false;
            push(a, of);
        });
    }
}

// What to read again
const OUT: u32 = 1;
const IN: u32 = 2;
const DEFAULTS: u32 = 4;
const APPS: u32 = 8;

/// Devices with volume and mute
type List = Vec<(Device, f32, bool)>;
#[derive(Default)]
struct News {
    defaults: Option<(String, String)>,
    outs: Option<List>,
    ins: Option<List>,
    apps: Option<Vec<Stream>>,
}

fn json(args: &[&str]) -> Option<Value> {
    // Some locales would put commas into its numbers.
    let mut v = vec!["env", "LC_ALL=C", "pactl", "-f", "json"];
    v.extend(args);
    let (t, ok) = output(&v);
    if ok { serde_json::from_str(&t).ok() } else { None }
}
fn level(d: &Value) -> f32 {
    let ch: Vec<f64> = d["volume"].as_object().into_iter().flatten().filter_map(|c| c.1["value"].as_f64()).collect();
    (ch.iter().sum::<f64>() / ch.len().max(1) as f64 / 65536.) as f32
}
fn streams(v: &Value, input: bool) -> Vec<Stream> {
    v.as_array().into_iter().flatten().filter_map(|d| {
        let p = |k: &str| d["properties"][k].as_str().unwrap_or("").to_string();
        let name = [p("application.name"), p("node.name"), p("media.name")].into_iter().find(|s| !s.is_empty())?;
        let title = p("media.name");
        // Level meters listen too, and short sounds of the desktop are gone at once.
        if title.contains("Peak detect") || name == "cava" || p("application.id") == "org.PulseAudio.pavucontrol" || p("media.role") == "event" {
            return None;
        }
        let plain = ["playback", "audiostream", "audio stream", "record", "recordstream"].contains(&title.to_lowercase().as_str()) || title == name;
        Some(Stream {
            id: d["index"].as_u64()?, input,
            title: if plain { String::new() } else { title },
            icons: [p("application.icon_name"), p("application.process.binary"), name.to_lowercase()].into_iter().filter(|s| !s.is_empty()).collect(),
            volume: level(d), muted: d["mute"] == true,
            device: d[if input { "source" } else { "sink" }].as_u64().unwrap_or(u64::MAX),
            name,
        })
    }).collect()
}
fn list(what: &str) -> Option<List> {
    let v = json(&["list", what])?;
    Some(v.as_array()?.iter().filter(|d| d["properties"]["device.class"] != "monitor").map(|d| {
        let s = |k: &str| d[k].as_str().unwrap_or("").to_string();
        let label = if s("description").is_empty() { s("name") } else { s("description") };
        (Device { name: s("name"), label, current: false, index: d["index"].as_u64().unwrap_or(0) }, level(d), d["mute"] == true)
    }).collect())
}

pub fn start(a: &mut App) {
    let wish = dbus::reader(&a.tx, 50, |bits| News {
        defaults: if bits & DEFAULTS != 0 { json(&["info"]).map(|v| (v["default_sink_name"].as_str().unwrap_or("").into(), v["default_source_name"].as_str().unwrap_or("").into())) } else { None },
        outs: if bits & OUT != 0 { list("sinks") } else { None },
        ins: if bits & IN != 0 { list("sources") } else { None },
        apps: if bits & APPS != 0 { Some([("sink-inputs", false), ("source-outputs", true)].iter().flat_map(|(w, i)| streams(&json(&["list", w]).unwrap_or_default(), *i)).collect()) } else { None },
    }, news);
    a.s.audio.wish = Some(wish.clone());
    std::thread::spawn(move || loop {
        let mut c = Command::new("pactl");
        c.arg("subscribe").env("LC_ALL", "C").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // Ends when this thread does, so with the shell.
        unsafe { c.pre_exec(|| { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM); Ok(()) }) };
        match c.spawn() {
            Ok(mut c) => {
                let _ = wish.send(OUT | IN | DEFAULTS | APPS);
                for l in BufReader::new(c.stdout.take().unwrap()).lines().map_while(Result::ok) {
                    let bits = match l.split(" on ").nth(1).and_then(|w| w.split(' ').next()) {
                        Some("sink") => OUT,
                        Some("source") => IN,
                        Some("sink-input" | "source-output") => APPS,
                        Some("server") => OUT | IN | DEFAULTS,
                        _ => continue,
                    };
                    if wish.send(bits).is_err() {
                        return;
                    }
                }
                let _ = c.wait();
            }
            Err(e) => return eprintln!("pactl: {e}"),
        }
        // The sound server restarts.
        std::thread::sleep(Duration::from_secs(2));
    });
}
fn wish(a: &App, bits: u32) {
    if let Some(w) = &a.s.audio.wish {
        let _ = w.send(bits);
    }
}
fn news(a: &mut App, mut n: News) {
    if let Some(mut l) = n.apps.take() {
        let s = &mut a.s.audio;
        if s.app.settling() {
            // The slider is ahead of what was read.
            for x in &mut l {
                if let Some(o) = s.apps.iter().find(|o| (o.id, o.input) == (x.id, x.input)) {
                    (x.volume, x.muted) = (o.volume, o.muted);
                }
            }
            if !s.app_late {
                s.app_late = true;
                a.after(300, |a| {
                    a.s.audio.app_late = false;
                    wish(a, APPS);
                });
            }
        }
        if a.s.audio.apps != l {
            a.s.audio.apps = l;
            redraw(a);
        }
    }
    let s = &mut a.s.audio;
    let before = (s.volume, s.muted, s.mic, s.mic_muted);
    let old = s.defaults.clone();
    if let Some(d) = n.defaults {
        s.defaults = d;
    }
    let (busy_out, busy_in) = (s.out.settling(), s.input.settling());
    let State { outputs, inputs, defaults, volume, muted, mic, mic_muted, .. } = s;
    let mut lists_changed = false;
    let mut take = |l: Option<List>, to: &mut Vec<Device>, name: &str, busy: bool, v: &mut f32, m: &mut bool| {
        let Some(l) = l else { return };
        let new: Vec<Device> = l.iter().map(|d| Device { current: d.0.name == name, ..d.0.clone() }).collect();
        lists_changed |= *to != new;
        *to = new;
        let d = l.iter().find(|d| d.0.name == name);
        if !busy {
            (*v, *m) = d.map_or((0., true), |d| (d.1, d.2));
        }
    };
    let (outs, ins) = (n.outs.is_some(), n.ins.is_some());
    take(n.outs, outputs, &defaults.0, busy_out, volume, muted);
    take(n.ins, inputs, &defaults.1, busy_in, mic, mic_muted);
    // Look again once our own change has settled.
    if (busy_out && outs || busy_in && ins) && !s.late {
        s.late = true;
        a.after(300, |a| {
            a.s.audio.late = false;
            wish(a, OUT | IN);
        });
    }
    let s = &a.s.audio;
    let now = (s.volume, s.muted, s.mic, s.mic_muted);
    let (same_out, same_in) = (old.0 == s.defaults.0, old.1 == s.defaults.1);
    let vol = (before.0 - now.0).abs() > 0.004 || before.1 != now.1;
    if vol && same_out {
        osd::volume(a);
    } else if before.3 != now.3 && same_in {
        // Not for the level: apps with automatic gain change it all the time.
        osd::mic(a);
    }
    if vol || lists_changed || before != now {
        redraw(a);
    }
}
fn redraw(a: &mut App) {
    for w in ["bar", "controlCenter", "settings"] {
        a.redraw(w);
    }
}

fn pactl(a: &mut App, of: fn(&mut App) -> &mut Latest, cmd: &'static str, dev: &'static str, v: f32) {
    let v = (v * 65536.).round().to_string();
    write(a, of, move || drop(output(&["pactl", cmd, dev, &v])));
}
fn limit(a: &App) -> f32 {
    (a.store.num("sound", "limit", 100.) as f32 / 100.).clamp(0.1, 1.5)
}
/// What the right end of a volume slider stands for: more than 1 when louder is allowed
pub fn full(a: &App) -> f32 {
    limit(a).max(1.)
}
pub fn set_volume(a: &mut App, v: f32, osd: bool) {
    let v = v.clamp(0., limit(a));
    a.s.audio.volume = v;
    pactl(a, |a| &mut a.s.audio.out, "set-sink-volume", "@DEFAULT_SINK@", v);
    if osd {
        osd::volume(a);
    }
    redraw(a);
}
pub fn set_mute(a: &mut App, on: bool, osd: bool) {
    a.s.audio.muted = on;
    a.s.audio.out.at = Some(Instant::now());
    a.bg(move || output(&["pactl", "set-sink-mute", "@DEFAULT_SINK@", if on { "1" } else { "0" }]), |_, _| {});
    if osd {
        osd::volume(a);
    }
    redraw(a);
}
/// Louder or quieter by this much. Louder also unmutes.
pub fn step(a: &mut App, by: f32) {
    if by > 0. && a.s.audio.muted {
        set_mute(a, false, false);
    }
    set_volume(a, a.s.audio.volume + by, true);
}
pub fn set_mic(a: &mut App, v: f32) {
    let v = v.clamp(0., 1.);
    a.s.audio.mic = v;
    pactl(a, |a| &mut a.s.audio.input, "set-source-volume", "@DEFAULT_SOURCE@", v);
    redraw(a);
}
pub fn set_mic_mute(a: &mut App, on: bool, osd: bool) {
    a.s.audio.mic_muted = on;
    a.s.audio.input.at = Some(Instant::now());
    a.bg(move || output(&["pactl", "set-source-mute", "@DEFAULT_SOURCE@", if on { "1" } else { "0" }]), |_, _| {});
    if osd {
        osd::mic(a);
    }
    redraw(a);
}
pub fn choose_output(a: &mut App, name: &str) {
    choose(a, "set-default-sink", name);
}
pub fn choose_input(a: &mut App, name: &str) {
    choose(a, "set-default-source", name);
}
fn choose(a: &mut App, cmd: &'static str, name: &str) {
    let n = name.to_string();
    a.bg(move || output(&["pactl", cmd, &n]), |a, _| wish(a, OUT | IN | DEFAULTS));
}

/// Runs pactl on one app: `set-sink-input-volume 12 0.5`, or the same of a recording
fn on_app(a: &mut App, s: (u64, bool), what: &str, v: String) {
    let kind = if s.1 { "source-output" } else { "sink-input" };
    let cmd = if what == "move" { format!("move-{kind}") } else { format!("set-{kind}-{what}") };
    let work = move || drop(output(&["pactl", &cmd, &s.0.to_string(), &v]));
    if what == "volume" { write(a, |a| &mut a.s.audio.app, work) } else { a.bg(work, |a, _| wish(a, APPS)) }
}
pub fn app_volume(a: &mut App, s: (u64, bool), v: f32) {
    let v = v.clamp(0., 1.);
    if let Some(x) = a.s.audio.apps.iter_mut().find(|x| (x.id, x.input) == s) {
        x.volume = v;
        if x.muted && v > 0. {
            app_mute(a, s, false);
        }
    }
    on_app(a, s, "volume", ((v * 65536.).round() as u32).to_string());
    redraw(a);
}
pub fn app_mute(a: &mut App, s: (u64, bool), on: bool) {
    if let Some(x) = a.s.audio.apps.iter_mut().find(|x| (x.id, x.input) == s) {
        x.muted = on;
    }
    on_app(a, s, "mute", if on { "1" } else { "0" }.into());
    redraw(a);
}
/// Plays it on, or records it from, another device. The sound server remembers that for the app.
pub fn app_device(a: &mut App, s: (u64, bool), device: &str) {
    on_app(a, s, "move", device.into());
}
/// Devices the app can use, and which one it does
pub fn devices_of(a: &App, s: &Stream) -> (Vec<Device>, Option<usize>) {
    let l = if s.input { &a.s.audio.inputs } else { &a.s.audio.outputs };
    (l.clone(), l.iter().position(|d| d.index == s.device))
}

/// For the default output
pub fn icon(a: &App) -> &'static str {
    let s = &a.s.audio;
    match (s.volume * 100.).round() as u32 {
        _ if s.muted => "volume_off",
        0 => "volume_off",
        ..34 => "volume_mute",
        ..67 => "volume_down",
        _ => "volume_up",
    }
}
pub fn device_icon(d: &Device) -> &'static str {
    let t = format!("{} {}", d.name, d.label).to_lowercase();
    let has = |l: &[&str]| l.iter().any(|w| t.contains(w));
    if has(&["headphone", "headset", "bluez", "buds", "airpods"]) {
        "headphones"
    } else if has(&["hdmi", "displayport"]) {
        "monitor"
    } else {
        "speaker"
    }
}
pub fn ipc(a: &mut App, args: &[&str]) -> Answer {
    match args {
        [way @ ("up" | "down"), n] => {
            // The setting goes before what the key says.
            let by = a.store.get("sound", "step").as_f64().filter(|n| *n > 0.).map_or(n.parse::<f32>().ok()?, |n| n as f32) / 100.;
            step(a, if *way == "up" { by } else { -by });
        }
        ["mute"] => set_mute(a, !a.s.audio.muted, true),
        ["micmute"] => set_mic_mute(a, !a.s.audio.mic_muted, true),
        ["nextOutput"] => {
            let l = &a.s.audio.outputs;
            let at = l.iter().position(|d| d.current).map_or(0, |i| i + 1);
            if let Some(d) = l.get(at % l.len().max(1)).cloned() {
                choose_output(a, &d.name);
                osd::show(a, osd::Osd { title: "Sound Output".into(), icon: device_icon(&d), status: d.label, end_icon: "", level: None, off: false, kind: "switches", force: false });
            }
        }
        _ => return None,
    }
    Some(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn apps() {
        let v = serde_json::json!([
            { "index": 7, "sink": 61, "mute": false, "volume": { "l": { "value": 32768 }, "r": { "value": 32768 } }, "properties": { "application.name": "Brave", "media.name": "Playback", "application.icon_name": "brave-browser" } },
            { "index": 8, "sink": 61, "properties": { "application.name": "Meter", "media.name": "Peak detect" } },
        ]);
        let l = streams(&v, false);
        assert_eq!((l.len(), l[0].volume, l[0].title.as_str(), l[0].device), (1, 0.5, "", 61));
        assert_eq!(l[0].icons, ["brave-browser", "brave"]);
        assert!(streams(&Value::Null, true).is_empty());
    }
}
