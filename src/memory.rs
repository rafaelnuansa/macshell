//! What the characters keep in mind: facts about the user, and the last talks. A file of its own
//! that only the user can read, not among the settings, which are copied and shared.
use crate::app::App;
use serde_json::{Value, json};
use std::{collections::HashMap, io::Write, os::unix::fs::OpenOptionsExt};

#[derive(Default)]
pub struct State {
    pub name: String,
    pub facts: Vec<String>,
    /// By character, oldest first: (by the user?, text)
    pub talks: HashMap<String, Vec<(bool, String)>>,
    loaded: bool,
}
const FACTS: usize = 40;
const LINES: usize = 40;

/// To be called before anything is looked up
pub fn load(a: &mut App) {
    if std::mem::replace(&mut a.s.memory.loaded, true) {
        return;
    }
    let v: Value = std::fs::read_to_string(a.store.dir.join("characters.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let m = &mut a.s.memory;
    m.name = v["name"].as_str().unwrap_or("").into();
    m.facts = v["facts"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).take(FACTS).collect();
    for (who, l) in v["talks"].as_object().into_iter().flatten() {
        let l = l.as_array().into_iter().flatten().filter_map(|x| Some((x[0].as_bool()?, x[1].as_str()?.into()))).collect();
        m.talks.insert(who.clone(), l);
    }
}
pub fn save(a: &mut App) {
    let m = &a.s.memory;
    let text = json!({ "name": m.name, "facts": m.facts, "talks": m.talks }).to_string();
    let (tmp, path) = (a.store.dir.join(".characters.json.new"), a.store.dir.join("characters.json"));
    let _ = std::fs::remove_file(&tmp);
    let r = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).and_then(|mut f| f.write_all(text.as_bytes())).and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = r {
        eprintln!("characters: {e}");
    }
}
pub fn note(a: &mut App, who: &str, mine: bool, text: &str) {
    let l = a.s.memory.talks.entry(who.into()).or_default();
    l.push((mine, text.into()));
    let extra = l.len().saturating_sub(LINES);
    l.drain(..extra);
    save(a);
}
pub fn learn(a: &mut App, fact: &str) {
    let fact: String = fact.trim().chars().take(200).collect();
    let l = &mut a.s.memory.facts;
    if fact.is_empty() || l.iter().any(|f| f.eq_ignore_ascii_case(&fact)) {
        return;
    }
    l.push(fact);
    let extra = l.len().saturating_sub(FACTS);
    l.drain(..extra);
    save(a);
}
pub fn forget(a: &mut App) {
    (a.s.memory.name, a.s.memory.facts) = (String::new(), vec![]);
    a.s.memory.talks.clear();
    save(a);
}
#[derive(Debug, PartialEq)]
pub enum Lesson {
    Name(String),
    Fact(String),
    Recall,
    Forget,
}
/// What a sentence teaches, or asks of the memory; in English or Indonesian
pub fn lesson(q: &str) -> Option<Lesson> {
    let q = q.trim().trim_end_matches(['.', '!', '?']);
    let low = q.to_lowercase();
    // Lower case may be longer in some scripts; then the end is not where we think.
    let after = |l: &[&str]| l.iter().find_map(|p| low.strip_prefix(p)).and_then(|r| q.get(q.len().checked_sub(r.len())?..)).map(str::trim).filter(|r| !r.is_empty());
    if ["what do you remember", "what do you know about me", "apa yang kamu ingat", "kamu ingat apa", "siapa aku", "siapa saya", "siapa namaku", "who am i", "what is my name"].iter().any(|p| low.starts_with(p)) {
        return Some(Lesson::Recall);
    }
    if ["forget everything", "lupakan semua", "hapus ingatan"].iter().any(|p| low.starts_with(p)) {
        return Some(Lesson::Forget);
    }
    if let Some(n) = after(&["my name is ", "call me ", "namaku ", "nama saya ", "nama aku ", "panggil aku ", "panggil saya "]) {
        return Some(Lesson::Name(n.split_whitespace().take(3).collect::<Vec<_>>().join(" ").chars().take(40).collect()));
    }
    if let Some(f) = after(&["remember that ", "remember ", "ingat bahwa ", "ingat kalau ", "ingat ya ", "ingat "]) {
        return Some(Lesson::Fact(f.into()));
    }
    ["i like ", "i love ", "i hate ", "i work ", "i live ", "my favourite ", "my favorite ", "aku suka ", "saya suka ", "aku benci ", "aku kerja ", "aku tinggal ", "saya tinggal ", "hobiku ", "ulang tahunku "].iter().any(|p| low.starts_with(p) && low.len() > p.len() && !low.ends_with(" you") && !low.ends_with(" kamu")).then(|| Lesson::Fact(q.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lessons() {
        assert_eq!(lesson("Namaku Budi Santoso."), Some(Lesson::Name("Budi Santoso".into())));
        assert_eq!(lesson("ingat bahwa besok ada Rapat"), Some(Lesson::Fact("besok ada Rapat".into())));
        assert_eq!(lesson("Aku suka kopi"), Some(Lesson::Fact("Aku suka kopi".into())));
        assert_eq!(lesson("siapa namaku?"), Some(Lesson::Recall));
        for q in ["aku suka kamu", "ingat", "ingatkan aku 5 menit lagi", "halo", ""] {
            assert_eq!(lesson(q), None, "{q}");
        }
    }
}
