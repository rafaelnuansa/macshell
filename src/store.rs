//! settings.json: one object per part of the shell
use serde_json::{Value, json};
use std::{fs, path::PathBuf};

pub struct Store {
    pub dir: PathBuf,
    pub data: Value,
    broken: bool,
}
impl Store {
    pub fn load() -> Store {
        let dir = PathBuf::from(std::env::var("MACSHELL_STATE").unwrap_or_else(|_| format!("{}/.local/state/macshell", std::env::var("HOME").unwrap_or_default())));
        let _ = fs::create_dir_all(&dir);
        let mut s = Store { dir, data: json!({}), broken: false };
        s.reload();
        s
    }
    #[cfg(test)]
    pub fn empty() -> Store {
        Store { dir: PathBuf::new(), data: json!({}), broken: true }
    }
    pub fn reload(&mut self) {
        match fs::read_to_string(self.dir.join("settings.json")) {
            Err(_) => {}
            Ok(t) => match serde_json::from_str(&t) {
                Ok(v @ Value::Object(_)) => (self.data, self.broken) = (v, false),
                _ => {
                    // Never overwrite a file with a typo in it.
                    self.broken = true;
                    eprintln!("settings.json is not valid JSON; changes are not saved");
                }
            },
        }
    }
    pub fn get(&self, section: &str, key: &str) -> &Value {
        &self.data[section][key]
    }
    pub fn bool(&self, s: &str, k: &str, or: bool) -> bool {
        self.get(s, k).as_bool().unwrap_or(or)
    }
    pub fn num(&self, s: &str, k: &str, or: f64) -> f64 {
        self.get(s, k).as_f64().unwrap_or(or)
    }
    pub fn str<'a>(&'a self, s: &str, k: &str, or: &'a str) -> &'a str {
        self.get(s, k).as_str().unwrap_or(or)
    }
    /// Use `App::set`, which also saves and redraws.
    pub fn put(&mut self, section: &str, key: &str, value: Value) {
        if !self.data[section].is_object() {
            self.data[section] = json!({});
        }
        self.data[section][key] = value;
    }
    pub fn save(&self) {
        if self.broken {
            return;
        }
        let tmp = self.dir.join(".settings.json.new");
        if let Ok(t) = serde_json::to_string_pretty(&self.data) {
            let _ = fs::write(&tmp, t + "\n").and_then(|_| fs::rename(&tmp, self.dir.join("settings.json")));
        }
    }
}
