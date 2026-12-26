//! What a character says when the words it knows by itself are not enough: a language model on
//! this computer (Ollama), or one of the services with free use. All speak OpenAI's way.
use crate::{app::App, bar, media, weather};
use serde_json::{Value, json};
use std::{io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf, process::{Command, Stdio}};

pub struct Service {
    pub id: &'static str,
    pub name: &'static str,
    url: &'static str,
    pub model: &'static str,
    /// Where one gets a key; empty: needs none
    pub site: &'static str,
}
pub const SERVICES: [Service; 6] = [
    Service { id: "off", name: "Off", url: "", model: "", site: "" },
    Service { id: "ollama", name: "This computer (Ollama)", url: "http://127.0.0.1:11434/v1", model: "gemma3:1b", site: "" },
    Service { id: "openrouter", name: "OpenRouter", url: "https://openrouter.ai/api/v1", model: "openrouter/free", site: "https://openrouter.ai/settings/keys" },
    Service { id: "groq", name: "Groq", url: "https://api.groq.com/openai/v1", model: "openai/gpt-oss-20b", site: "https://console.groq.com/keys" },
    Service { id: "gemini", name: "Google Gemini", url: "https://generativelanguage.googleapis.com/v1beta/openai", model: "gemini-3.5-flash-lite", site: "https://aistudio.google.com/apikey" },
    Service { id: "own", name: "Own address", url: "", model: "", site: "" },
];
/// Light enough for a laptop without a strong GPU; the size is the download
pub const LOCAL: [(&str, &str); 4] = [("gemma3:1b", "Gemma 3 1B – 0.8 GB, fastest"), ("qwen2.5:1.5b", "Qwen 2.5 1.5B – 1 GB"), ("llama3.2:3b", "Llama 3.2 3B – 2 GB"), ("gemma3:4b", "Gemma 3 4B – 3.3 GB, best answers")];

pub fn service(a: &App) -> &'static Service {
    let id = a.store.str("anime", "brain", "off");
    SERVICES.iter().find(|s| s.id == id).unwrap_or(&SERVICES[0])
}
pub fn model(a: &App) -> String {
    let s = service(a);
    a.store.get("anime", "models")[s.id].as_str().unwrap_or(s.model).to_string()
}
pub fn set_model(a: &mut App, name: &str) {
    let mut m = a.store.get("anime", "models").as_object().cloned().unwrap_or_default();
    m.insert(service(a).id.into(), name.trim().into());
    a.set("anime", "models", m.into());
}

// ---- keys
/// Not in the settings, which are copied and shared: a file only its owner can read, with the
/// line curl sends.
fn key_file(a: &App, id: &str) -> PathBuf {
    a.store.dir.join(format!("chat-{id}.key"))
}
pub fn has_key(a: &App, id: &str) -> bool {
    key_file(a, id).exists()
}
pub fn set_key(a: &mut App, id: &str, key: &str) {
    let (p, key) = (key_file(a, id), key.trim());
    let r = if key.is_empty() {
        std::fs::remove_file(&p)
    } else if !key.bytes().all(|b| b.is_ascii_graphic()) {
        return crate::osd::toast(a, "Not a key", "It has no spaces or special characters", true);
    } else {
        // Anew, so that the rights are ours whatever was there before
        let _ = std::fs::remove_file(&p);
        std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&p).and_then(|mut f| writeln!(f, "Authorization: Bearer {key}"))
    };
    match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => crate::osd::toast(a, "Could not save the key", &e.to_string(), true),
        _ => a.redraw("settings"),
    }
}

// ---- asking
/// What it may do. The model ends its answer with one of these in brackets; nothing else is done.
const DEEDS: &str = "[open APP] opens an app, [settings] opens the settings, [dark] or [light] changes the look, [play] plays or pauses music, [next] is the next song, [louder] or [quieter] changes the volume, [remind MINUTES TEXT] sets a reminder, [remember FACT] keeps a lasting fact the user told about themselves";
#[derive(Debug, PartialEq)]
pub enum Deed {
    Open(String),
    Settings,
    Light(bool),
    Play,
    Next,
    Volume(bool),
    Remind(u64, String),
    Remember(String),
}
fn deed(s: &str) -> Option<Deed> {
    let (verb, rest) = s.trim().split_once(' ').unwrap_or((s.trim(), ""));
    let rest = rest.trim();
    Some(match (verb.to_lowercase().as_str(), rest) {
        ("open", x) if !x.is_empty() => Deed::Open(x.to_lowercase()),
        ("settings", _) => Deed::Settings,
        ("dark", _) => Deed::Light(false),
        ("light", _) => Deed::Light(true),
        ("remember", x) if !x.is_empty() => Deed::Remember(x.into()),
        ("play", _) => Deed::Play,
        ("next", _) => Deed::Next,
        ("louder", _) => Deed::Volume(true),
        ("quieter", _) => Deed::Volume(false),
        ("remind", x) => {
            let (n, text) = x.split_once(' ')?;
            Deed::Remind(n.parse().ok().filter(|n| (1..=1440).contains(n))?, text.trim().into())
        }
        _ => return None,
    })
}
fn words(q: &str) -> Vec<String> {
    q.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}
/// A wish that needs no model to be understood, in English or Indonesian
pub fn asked(q: &str) -> Option<Deed> {
    let l = words(q);
    let has = |w: &[&str]| l.iter().any(|x| w.contains(&x.as_str()));
    if has(&["remind", "ingatkan", "ingetin", "ingatin"]) {
        let n: u64 = l.iter().find_map(|w| w.parse().ok())?;
        let n = n.checked_mul(if has(&["hour", "hours", "jam"]) { 60 } else { 1 }).filter(|n| (1..=1440).contains(n))?;
        let text = [" to ", " untuk ", " buat "].iter().find_map(|s| q.split_once(s)).map_or(q, |x| x.1);
        return Some(Deed::Remind(n, text.trim().into()));
    }
    let low = q.trim().to_lowercase();
    let low = ["please ", "tolong ", "can you "].iter().find_map(|p| low.strip_prefix(p)).unwrap_or(&low);
    if let Some(rest) = ["open ", "start ", "launch ", "run ", "buka ", "bukain ", "jalankan "].iter().find_map(|v| low.strip_prefix(v)) {
        let rest = rest.trim_end_matches(['.', '!', '?']);
        let rest = [" please", " dong", " ya"].iter().find_map(|e| rest.strip_suffix(e)).unwrap_or(rest).trim();
        let rest = rest.strip_prefix("the ").unwrap_or(rest);
        return match rest {
            "" => None,
            "settings" | "setting" | "setelan" | "pengaturan" => Some(Deed::Settings),
            _ => Some(Deed::Open(rest.into())),
        };
    }
    let change = has(&["mode", "theme", "tema", "make", "switch", "ganti", "ubah"]);
    let song = has(&["song", "music", "track", "lagu", "musik"]);
    let sound = has(&["volume", "sound", "suara"]);
    Some(match () {
        _ if change && has(&["dark", "gelap"]) => Deed::Light(false),
        _ if change && has(&["light", "terang"]) => Deed::Light(true),
        _ if song && has(&["next", "skip", "berikutnya", "selanjutnya"]) => Deed::Next,
        _ if song && has(&["play", "pause", "stop", "putar", "puter", "jeda", "hentikan", "lanjutkan"]) => Deed::Play,
        _ if sound && has(&["up", "louder", "naikkan", "naikin", "besarkan", "kerasin", "gedein"]) => Deed::Volume(true),
        _ if sound && has(&["down", "quieter", "lower", "turunkan", "turunin", "kecilkan", "kecilin"]) => Deed::Volume(false),
        _ => return None,
    })
}
/// They speak Indonesian unless English is chosen.
pub fn id(a: &App) -> bool {
    a.store.str("anime", "language", "id") == "id"
}
pub fn tr(a: &App, en: &'static str, indonesian: &'static str) -> &'static str {
    if id(a) { indonesian } else { en }
}
/// Small models answer in English unless told which language it is.
pub fn indonesian(q: &str) -> bool {
    const COMMON: [&str; 38] = ["aku", "saya", "kamu", "yang", "apa", "siapa", "dong", "ini", "itu", "mau", "gimana", "bagaimana", "kenapa", "tidak", "gak", "nggak", "bisa", "halo", "lagi", "jam", "berapa", "ada", "dan", "untuk", "buka", "tolong", "ingatkan", "selamat", "terima", "makasih", "ganti", "ubah", "lagu", "putar", "bukain", "suara", "cuaca", "kabar"];
    words(q).iter().any(|w| COMMON.contains(&w.as_str()))
}
/// The words for the user, and the first thing to do
fn read(text: &str) -> (String, Option<Deed>) {
    // Some models think aloud first.
    let text = text.rsplit("</think>").next().unwrap_or("");
    let (mut out, mut act, mut rest) = (String::new(), None, text);
    while let Some((before, after)) = rest.split_once('[') {
        let Some((inner, tail)) = after.split_once(']') else { break };
        out.push_str(before);
        match deed(inner) {
            Some(d) => act = act.or(Some(d)),
            None => out.extend(["[", inner, "]"]),
        }
        rest = tail;
    }
    out.push_str(rest);
    let out = out.replace(['*', '`', '#'], "").split_whitespace().collect::<Vec<_>>().join(" ");
    (out.chars().take(700).collect(), act)
}
/// Does it; what there is to say about it
pub fn act(a: &mut App, d: Deed) -> Option<String> {
    match d {
        Deed::Open(n) => return Some(crate::chibi::open_app(a, &n)),
        Deed::Remember(f) => crate::memory::learn(a, &f),
        Deed::Settings => _ = crate::ipc::shell(a, &["settings", "open"]),
        Deed::Light(on) => crate::sys::set_light(a, on),
        Deed::Play => media::play_pause(a),
        Deed::Next => media::next(a),
        Deed::Volume(up) => crate::audio::step(a, if up { 0.1 } else { -0.1 }),
        // shortcut: gone when the shell starts again; keep them in a file if that is missed
        Deed::Remind(n, text) => _ = a.after(n * 60_000, move |a| crate::notify::own(a, tr(a, "Reminder", "Pengingat"), &text)),
    }
    None
}
fn about(a: &App, name: &str, q: &str) -> String {
    let b = &a.s.battery;
    let mut s = format!("You are {name}, a small cheerful desktop character who keeps the user company. Stay in character as {name}. Answer in one or two short sentences, without markdown. It is {}.", bar::time("%A, %-d %B %Y, %H:%M", None));
    if b.present {
        s += &format!(" The battery is at {}%{}.", b.level, if b.plugged { ", plugged in" } else { "" });
    }
    if let Some(p) = media::active(a).filter(|p| p.playing) {
        s += &format!(" Playing now: {} by {}.", p.title, p.artist);
    }
    if let Some(w) = &a.s.weather.now {
        s += &format!(" Outside it is {}.", weather::degrees(a, w.temp));
    }
    if name == "Mochi" {
        s += " You are like a playful little sister: a homebody who loves snacks, naps and games.";
    }
    let m = &a.s.memory;
    if !m.name.is_empty() {
        s += &format!(" The user's name is {}.", m.name);
    }
    if !m.facts.is_empty() {
        s += &format!(" You remember about the user: {}.", m.facts.join("; "));
    }
    // Small models would also do what nobody asked for.
    if service(a).id != "ollama" {
        s += &format!(" Only when it fits what the user just said, add one of these at the very end: {DEEDS}.");
    }
    s + if id(a) || indonesian(q) { " Always answer in Indonesian (Bahasa Indonesia), casual and friendly, without a translation." } else { " Answer in the language of the user." }
}
/// Sends the talk so far, (own words?, text), and gives the answer to `done`.
pub fn ask(a: &mut App, name: &str, talk: &[(bool, String)], done: impl FnOnce(&mut App, String) + Send + 'static) {
    let s = service(a);
    let own = a.store.str("anime", "url", "").trim().trim_end_matches('/').to_string();
    let url = if s.id == "own" { own } else { s.url.into() };
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return done(a, tr(a, "I have no address to ask. See Settings, Characters.", "Alamat AI-nya belum diisi. Lihat Settings, Characters.").into());
    }
    let mut l = vec![json!({ "role": "system", "content": about(a, name, talk.last().map_or("", |t| t.1.as_str())) })];
    l.extend(talk.iter().rev().take(9).rev().map(|(mine, t)| json!({ "role": if *mine { "user" } else { "assistant" }, "content": t })));
    let mut body = json!({ "model": model(a), "messages": l, "max_tokens": 500, "temperature": 0.8 });
    // Those that think would take long over small talk.
    match s.id {
        "groq" | "gemini" => body["reasoning_effort"] = "low".into(),
        "openrouter" => body["reasoning"] = json!({ "effort": "low" }),
        _ => {}
    }
    let key = Some(key_file(a, s.id)).filter(|p| p.exists());
    if key.is_none() && !s.site.is_empty() {
        return done(a, tr(a, "I need a key for that first. See Settings, Characters.", "Aku butuh kunci API dulu. Lihat Settings, Characters.").into());
    }
    let here = s.id == "ollama";
    a.bg(move || post(&format!("{url}/chat/completions"), key, &body), move |a, r| {
        let text = match r {
            Ok(t) => {
                let (t, d) = read(&t);
                let d = d.filter(|_| !here);
                let nothing = if d.is_some() { tr(a, "Done!", "Beres!") } else { tr(a, "I lost my thread. Say that again?", "Aku tadi melamun. Ulangi dong?") };
                if let Some(d) = d {
                    act(a, d);
                }
                if t.is_empty() { nothing.into() } else { t }
            }
            Err(0) if here => tr(a, "Ollama is not running. See Settings, Characters.", "Ollama belum jalan. Lihat Settings, Characters.").into(),
            Err(0) => tr(a, "I can't reach the service. Are we online?", "Layanannya tidak bisa dihubungi. Internetnya nyala?").into(),
            // Gemini calls a wrong key a bad request.
            Err(n) if matches!(n, 401 | 403) || n == 400 && s.id == "gemini" => tr(a, "My key does not work. See Settings, Characters.", "Kunci API-nya tidak berlaku. Lihat Settings, Characters.").into(),
            Err(404) if here => tr(a, "I don't have this model yet. See Settings, Characters.", "Modelnya belum diunduh. Lihat Settings, Characters.").into(),
            Err(429) => tr(a, "I used up my free questions. Let's wait a little.", "Jatah gratisnya habis. Tunggu sebentar ya.").into(),
            Err(n) => format!("{} {n}.", tr(a, "The service gave error", "Layanannya memberi kesalahan")),
        };
        done(a, text);
    });
}
/// The answer, or the HTTP status; 0 without a connection
fn post(url: &str, key: Option<PathBuf>, body: &Value) -> Result<String, u32> {
    let mut c = Command::new("curl");
    // A model that is not in memory yet takes a while.
    c.args(["-s", "--proto", "=http,https", "--max-time", "120", "--max-filesize", "2000000", "-w", "\n%{http_code}", "-H", "Content-Type: application/json", "--data-binary", "@-"]);
    if let Some(k) = key {
        c.arg("-H").arg(format!("@{}", k.display()));
    }
    let mut c = c.args(["--", url]).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|_| 0u32)?;
    let _ = c.stdin.take().unwrap().write_all(body.to_string().as_bytes());
    let out = c.wait_with_output().map_err(|_| 0u32)?.stdout;
    let out = String::from_utf8_lossy(&out);
    let (text, code) = out.rsplit_once('\n').ok_or(0u32)?;
    let code: u32 = code.trim().parse().unwrap_or(0);
    let v: Value = serde_json::from_str(text).unwrap_or_default();
    match v["choices"][0]["message"]["content"].as_str() {
        t if code == 200 => Ok(t.unwrap_or("").into()),
        _ => Err(code),
    }
}
/// Installs Ollama where it is missing, and gets the model, in a terminal that asks.
pub fn install(a: &mut App) {
    let m = model(a);
    // It goes into a command.
    if !m.bytes().all(|b| b.is_ascii_alphanumeric() || b".:-_/".contains(&b)) || m.starts_with('-') {
        return crate::osd::toast(a, "Not a model", &m, true);
    }
    let cmd = format!("set -e; command -v ollama >/dev/null || sudo pacman -S --needed ollama; curl -s -o /dev/null http://127.0.0.1:11434 || {{ sudo systemctl enable --now ollama; sleep 2; }}; ollama pull {m}; echo; echo 'Ready. Press Enter.'; read _");
    a.niri_spawn(&["alacritty", "-e", "sh", "-c", &format!("({cmd}) || {{ echo; echo 'That did not work. Press Enter.'; read _; }}")]);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wishes() {
        for (q, d) in [
            ("open Firefox", Deed::Open("firefox".into())), ("tolong buka pengaturan dong", Deed::Settings), ("ingatkan aku 10 menit lagi untuk minum", Deed::Remind(10, "minum".into())),
            ("remind me in 2 hours to call", Deed::Remind(120, "call".into())), ("ganti ke mode gelap", Deed::Light(false)), ("lagu berikutnya", Deed::Next), ("kecilin suaranya, volume", Deed::Volume(false)),
        ] {
            assert_eq!(asked(q), Some(d), "{q}");
        }
        for q in ["open", "opener", "the sky is dark", "do you play guitar?", "remind me", "remind me in 99999999999999999 hours", ""] {
            assert_eq!(asked(q), None, "{q}");
        }
        assert!(indonesian("aku capek") && !indonesian("I am tired"));
    }
    #[test]
    fn answers() {
        assert_eq!(read("<think>hm</think>Sure! *Opening* it. [open Firefox]"), ("Sure! Opening it.".into(), Some(Deed::Open("firefox".into()))));
        assert_eq!(read("[remind 10 drink water] Ok"), ("Ok".into(), Some(Deed::Remind(10, "drink water".into()))));
        // Not ours, or out of bounds: it is just text.
        for t in ["see [1] and [rm -rf /]", "[remind 99999 x]", "[open]", "a [ b"] {
            assert_eq!(read(t), (t.into(), None));
        }
    }
}
