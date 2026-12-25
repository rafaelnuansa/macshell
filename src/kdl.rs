//! Reads niri's config, and writes the small files it includes from our state folder
use crate::app::{App, output};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Node {
    pub name: String,
    pub args: Vec<String>,
    pub props: Vec<(String, String)>,
    pub kids: Vec<Node>,
}
impl Node {
    /// The last child of this name, as later ones win
    pub fn kid(&self, name: &str) -> Option<&Node> {
        self.kids.iter().rev().find(|k| k.name == name)
    }
    pub fn arg(&self) -> &str {
        self.args.first().map_or("", |a| a)
    }
    pub fn prop(&self, name: &str) -> Option<&str> {
        self.props.iter().find(|p| p.0 == name).map(|p| p.1.as_str())
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let value = |v: &String| if v.parse::<f64>().is_ok() || v == "true" || v == "false" { v.clone() } else { quote(v) };
        write!(f, "{}", self.name)?;
        self.args.iter().try_for_each(|v| write!(f, " {}", value(v)))?;
        self.props.iter().try_for_each(|(k, v)| write!(f, " {k}={}", value(v)))?;
        if !self.kids.is_empty() {
            writeln!(f, " {{")?;
            self.kids.iter().try_for_each(|k| write!(f, "{k}"))?;
            write!(f, "}}")?;
        }
        writeln!(f)
    }
}

#[derive(PartialEq, Debug)]
enum Tok {
    Word(String),
    Text(String),
    Open,
    Close,
    Equal,
    End,
    Skip, // "/-": the next node does not count
}
fn tokens(s: &str) -> Vec<Tok> {
    let c: Vec<char> = s.chars().collect();
    let (mut v, mut i) = (vec![], 0);
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    while i < c.len() {
        match c[i] {
            '/' if at(i + 1) == '/' => while i < c.len() && c[i] != '\n' { i += 1 },
            '/' if at(i + 1) == '*' => {
                i += 2;
                while i < c.len() && !(c[i] == '*' && at(i + 1) == '/') { i += 1 }
                i += 2;
            }
            '/' if at(i + 1) == '-' => { v.push(Tok::Skip); i += 2 }
            '\\' => { while i < c.len() && c[i] != '\n' { i += 1 } i += 1 }
            '\n' | ';' => { v.push(Tok::End); i += 1 }
            '{' => { v.push(Tok::Open); i += 1 }
            '}' => { v.push(Tok::Close); i += 1 }
            '=' => { v.push(Tok::Equal); i += 1 }
            '"' => {
                let mut t = String::new();
                i += 1;
                while i < c.len() && c[i] != '"' {
                    if c[i] == '\\' {
                        i += 1;
                        t.push(match at(i) { 'n' => '\n', 't' => '\t', o => o });
                    } else {
                        t.push(c[i]);
                    }
                    i += 1;
                }
                i += 1;
                v.push(Tok::Text(t));
            }
            'r' if at(i + 1) == '"' || (at(i + 1) == '#' && matches!(at(i + 2), '#' | '"')) => {
                i += 1;
                let mut n = 0;
                while at(i) == '#' { n += 1; i += 1 }
                i += 1;
                let from = i;
                while i < c.len() && !(c[i] == '"' && (1..=n).all(|k| at(i + k) == '#')) { i += 1 }
                v.push(Tok::Text(c[from..i.min(c.len())].iter().collect()));
                i += 1 + n;
            }
            w if w.is_whitespace() => i += 1,
            _ => {
                let from = i;
                while i < c.len() && !c[i].is_whitespace() && !"{};=\"".contains(c[i]) { i += 1 }
                v.push(Tok::Word(c[from..i].iter().collect()));
            }
        }
    }
    v
}
fn nodes(t: &[Tok], i: &mut usize) -> Vec<Node> {
    let mut out = vec![];
    let mut skip = false;
    while *i < t.len() {
        match &t[*i] {
            Tok::Close => { *i += 1; break }
            Tok::Skip => { skip = true; *i += 1 }
            Tok::Word(n) | Tok::Text(n) => {
                let mut node = Node { name: n.clone(), ..Node::default() };
                *i += 1;
                while *i < t.len() {
                    match &t[*i] {
                        Tok::Word(a) | Tok::Text(a) => {
                            if let (Some(Tok::Equal), Some(Tok::Word(v) | Tok::Text(v))) = (t.get(*i + 1), t.get(*i + 2)) {
                                node.props.push((a.clone(), v.clone()));
                                *i += 3;
                            } else {
                                node.args.push(a.clone());
                                *i += 1;
                            }
                        }
                        Tok::Open => { *i += 1; node.kids = nodes(t, i); break }
                        Tok::Close => break,
                        Tok::End => { *i += 1; break }
                        _ => *i += 1,
                    }
                }
                if !std::mem::take(&mut skip) {
                    out.push(node);
                }
            }
            _ => *i += 1,
        }
    }
    out
}
pub fn parse(s: &str) -> Vec<Node> {
    nodes(&tokens(s), &mut 0)
}

/// The running config with everything it includes, in order
pub fn config() -> Vec<Node> {
    let p = std::env::var("NIRI_CONFIG").unwrap_or_else(|_| format!("{}/.config/niri/config.kdl", crate::sys::home()));
    read(Path::new(&p), 0)
}
fn read(p: &Path, depth: u32) -> Vec<Node> {
    let mut out = vec![];
    let Ok(t) = std::fs::read_to_string(p) else { return out };
    for n in parse(&t) {
        if n.name == "include" && depth < 8 {
            let f = n.arg().replacen("~/", &format!("{}/", crate::sys::home()), 1);
            out.extend(read(&p.parent().unwrap_or(Path::new("/")).join(f), depth + 1));
        } else {
            out.push(n);
        }
    }
    out
}
/// The last value set at this path, e.g. ["layout", "gaps"]
pub fn last<'a>(all: &'a [Node], path: &[&str]) -> Option<&'a Node> {
    all.iter().rev().filter(|n| n.name == path[0]).find_map(|n| path[1..].iter().try_fold(n, |n, p| n.kid(p)))
}
pub fn quote(s: &str) -> String {
    serde_json::Value::from(s).to_string()
}

/// Replaces a file niri includes, but only with something niri accepts; it reloads by itself.
/// `done` hears whether that worked.
pub fn write(a: &mut App, name: &str, text: String, done: fn(&mut App, bool)) {
    let to: PathBuf = a.store.dir.join(name);
    a.bg(move || {
        let tmp = to.with_extension("new");
        if std::fs::write(&tmp, text).is_err() {
            return false;
        }
        let (e, ok) = output(&["niri", "validate", "-c", &tmp.to_string_lossy()]);
        let ok = ok && std::fs::rename(&tmp, &to).is_ok();
        if !ok {
            eprintln!("niri does not accept {}: {e}", tmp.display());
            let _ = std::fs::remove_file(&tmp);
        }
        ok
    }, done);
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_niri_syntax() {
        let n = super::parse("a 1 b=\"x y\" { c; d r#\"^q\"r$\"# }\n/-skip { z; }\n// no\nbinds { Mod+T title=\"T\" { spawn \"sh\" \"-c\"; }; }");
        assert_eq!(n.len(), 2);
        assert_eq!((n[0].arg(), n[0].prop("b")), ("1", Some("x y")));
        assert_eq!(n[0].kid("d").unwrap().arg(), "^q\"r$");
        assert_eq!(super::last(&n, &["binds", "Mod+T", "spawn"]).unwrap().args, ["sh", "-c"]);
        assert_eq!(super::parse(&n[0].to_string())[0], n[0]);
    }
}
