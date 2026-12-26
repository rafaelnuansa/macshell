//! The characters on the desktop, and what they talk with
use super::Page;
use crate::{app::App, brain, chibi, desktop as desk, sys};

pub fn page(p: &mut Page) {
    p.group("Put one on the desktop");
    let l = desk::cast("chibi");
    let names = l.iter().map(|w| w.name.to_string()).collect();
    let who = l.clone();
    p.tiles("Characters", names, None, (76., 100.), move |a, ui, b, i| {
        ui.c.rect(b, 10., ui.th.ink.a(0.07));
        chibi::draw(a, ui, b.inset(3.), who[i].id, u64::MAX, true);
    }, move |a, i| desk::add(a, "chibi", l[i].id)).words("anime chibi naruto one piece luffy add widget");
    p.button("Own picture", "Choose…", |a| super::ask(a, false, |a, path| desk::add(a, "chibi", &path))).note("Any other character; best a PNG without background").words("anime png image file");
    p.link("Those on the desktop", "Desktop", |a| super::go(a, "desktop")).note("Who they are, and when they show");
    p.group("How they are");
    p.choice("They speak", "anime.language", "id", &[("id", "Bahasa Indonesia"), ("en", "English")]).words("language bahasa indonesia english");
    p.choice("Talk by themselves", "anime.chatter", "some", &[("off", "Never"), ("some", "Now and then"), ("often", "Often")]).words("anime chibi speak").note("Click one to pat it, or right-click it and choose Talk");
    p.choice("Take a walk", "anime.walk", "some", &[("off", "Never"), ("some", "Now and then"), ("often", "Often")]).words("walk move stroll").note("Along their screen, clear of other widgets; not while widgets are kept in place");
    p.switch("Sleep at night", "anime.sleep", true).words("anime chibi").note("From 23:00 to 6:00, unless music plays");

    crate::memory::load(p.a);
    p.group("What they remember");
    let name = p.a.s.memory.name.clone();
    p.field("Your name", &name, "How they call you", |a, t| {
        a.s.memory.name = t.trim().chars().take(40).collect();
        crate::memory::save(a);
    }).words("memory learn remember");
    for (n, f) in p.a.s.memory.facts.clone().into_iter().enumerate() {
        p.button(f, "Forget", move |a| {
            if n < a.s.memory.facts.len() {
                a.s.memory.facts.remove(n);
            }
            crate::memory::save(a);
            a.redraw("settings");
        });
    }
    p.button("Everything, with the talks", "Forget", |a| {
        crate::memory::forget(a);
        a.redraw("settings");
    }).words("memory clear delete");
    p.foot("Tell them “my name is …”, “I like …” or “remember that …”. It is kept in a file only you can read.");
    p.group("Language model");
    let s = brain::service(p.a);
    let names: Vec<_> = brain::SERVICES.iter().map(|s| (s.id, s.name)).collect();
    p.choice("Answers come from", "anime.brain", "off", &names).words("ai agent llm ollama gemini groq openrouter chat local free").note("Off: they know the time, the weather, music, the battery and your apps");
    if s.id == "off" {
        return;
    }
    let model = brain::model(p.a);
    if s.id == "ollama" {
        let at = brain::LOCAL.iter().position(|m| m.0 == model);
        p.choice_by("Model", brain::LOCAL.iter().map(|m| m.1.to_string()).collect(), at, |a, i| brain::set_model(a, brain::LOCAL[i].0)).words("ai llm gemma qwen llama");
        p.field("Another model", if at.is_none() { &model } else { "" }, "As on ollama.com/library", |a, t| if !t.trim().is_empty() { brain::set_model(a, &t) }).under();
        p.button("Ollama and the model", "Install…", brain::install).note("Opens a terminal that asks for your password where it is needed").words("ai llm download local");
    } else {
        if s.id == "own" {
            let url = p.a.store.str("anime", "url", "").to_string();
            p.field("Address", &url, "http://127.0.0.1:8080/v1", |a, t| a.set("anime", "url", t.trim().into())).note("Anything that speaks as OpenAI does, such as llama.cpp or LM Studio");
        }
        p.field("Model", &model, "Name of the model", |a, t| brain::set_model(a, &t));
        let there = brain::has_key(p.a, s.id);
        p.field("Key", "", if there { "Saved" } else { "Paste it here" }, move |a, t| if !t.trim().is_empty() { brain::set_key(a, s.id, &t) }).secret().note("In a file only you can read, not among the settings").words("api token password");
        if there {
            p.button("Saved key", "Remove", move |a| brain::set_key(a, s.id, "")).under();
        } else if !s.site.is_empty() {
            p.button("A free key", "Get One…", move |a| sys::open_path(a, s.site)).under().note("Opens the site in the browser");
        }
    }
    p.button("Try it", "Ask", |a: &mut App| {
        crate::osd::toast(a, "Asking…", "", false);
        brain::ask(a, "Aiko", &[(true, brain::tr(a, "Say hello in one short sentence.", "Sapa aku dalam satu kalimat pendek.").into())], |a, t| crate::notify::own(a, "Aiko", &t));
    }).words("ai test");
    p.foot(if s.id == "ollama" {
        "Nothing leaves this computer. The model stays in memory for five minutes after an answer."
    } else {
        "What you type goes to this service, with what they remember about you, the time, the weather, the battery and the song that plays. The free use has limits and may be used to improve their models."
    });
}
