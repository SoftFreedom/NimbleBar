//! The language files (`assets/languages/*.txt`) and the English words in
//! the source they translate. Shared with `build.rs`, which makes the tables
//! of `lang.rs` out of both, so it uses nothing but the standard library.

use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub struct File {
    /// `code`, `name`, `windows` and `font`.
    pub head: Vec<(String, String)>,
    /// English and its translation, in the file's order.
    pub words: Vec<(String, String)>,
}

impl File {
    pub fn head(&self, key: &str) -> &str {
        self.head.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v)
    }
}

/// A file starts with `key: value` lines up to the first empty one. After it,
/// each entry is two lines, the English and the translation, with empty
/// lines between entries. `#` starts a comment, `\n` in a line is a line
/// break.
pub fn parse(text: &str) -> Result<File, String> {
    let mut f = File::default();
    let mut lines = text.trim_start_matches('\u{FEFF}').lines().enumerate().filter(|(_, l)| !l.starts_with('#'));
    for (n, l) in lines.by_ref().skip_while(|(_, l)| l.trim().is_empty()) {
        if l.trim().is_empty() {
            break;
        }
        let (k, v) = l.split_once(':').ok_or_else(|| format!("line {}: expected `key: value`", n + 1))?;
        f.head.push((k.trim().into(), v.trim().into()));
    }
    let mut english: Option<(usize, &str)> = None;
    for (n, l) in lines {
        match (english.take(), l.trim().is_empty()) {
            (None, true) => {}
            (None, false) => english = Some((n, l)),
            (Some((at, e)), true) => return Err(format!("line {}: no translation under \"{e}\"", at + 1)),
            (Some((_, e)), false) => f.words.push((e.trim().replace("\\n", "\n"), l.trim().replace("\\n", "\n"))),
        }
    }
    match english {
        Some((n, e)) => Err(format!("line {}: no translation under \"{e}\"", n + 1)),
        None => Ok(f),
    }
}

/// Every `.txt` file of `folder`, by name.
pub fn files(folder: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    v.sort();
    v
}

/// The English words of every source file under `folder`, sorted, each once.
pub fn english(folder: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(d) = folders.pop() {
        for p in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() {
                folders.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.extend(marked(&std::fs::read_to_string(&p).unwrap_or_default()));
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The texts in `t!("...")`, `tf!("...", ...)`, `said!("...", ...)` and
/// `n!("...")`, except in comments.
pub fn marked(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line_start in code_starts(source) {
        let rest = &source[line_start..];
        for m in ["t!(", "tf!(", "said!(", "n!("] {
            let Some(after) = rest.strip_prefix(m) else { continue };
            let whole = !source[..line_start].ends_with(|c: char| c.is_alphanumeric() || c == '_');
            if let Some(text) = after.trim_start().strip_prefix('"').filter(|_| whole) {
                out.push(unescape(text));
            }
        }
    }
    out
}

/// Every place in the source that is neither in a comment nor in a string.
fn code_starts(s: &str) -> Vec<usize> {
    let b = s.as_bytes();
    let (mut i, mut out) = (0, Vec::new());
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => i += s[i..].find('\n').unwrap_or(s.len() - i),
            b'r' if raw(&b[i..]).is_some() && !(i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) => {
                let hashes = raw(&b[i..]).unwrap_or(0);
                let end = format!("\"{}", "#".repeat(hashes));
                let from = i + hashes + 2;
                i = from + s[from..].find(&end).map_or(s.len() - from, |n| n + end.len());
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            // '"' and '\"' are characters, not the start of a string.
            b'\'' if b.get(i + 1) == Some(&b'"') && b.get(i + 2) == Some(&b'\'') => i += 3,
            b'\'' if b.get(i + 1) == Some(&b'\\') => i += 3,
            c => {
                if c.is_ascii_alphabetic() {
                    out.push(i);
                }
                i += 1;
            }
        }
    }
    out
}

/// `r"` or `r#"`, and how many `#` it has.
fn raw(b: &[u8]) -> Option<usize> {
    let n = b[1..].iter().take_while(|c| **c == b'#').count();
    (b.get(n + 1) == Some(&b'"')).then_some(n)
}

/// A string literal from after its opening quote to its end.
fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars();
    while let Some(ch) = c.next() {
        match ch {
            '"' => break,
            '\\' => match c.next() {
                Some('n') => out.push('\n'),
                Some('u') => {
                    let hex: String = c.by_ref().skip(1).take_while(|c| *c != '}').collect();
                    out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
                }
                // A line break in the source, with the spaces after it.
                Some('\n') | Some('\r') => {
                    let left = c.as_str().trim_start();
                    c = left.chars();
                }
                Some(o) => out.push(o),
                None => break,
            },
            o => out.push(o),
        }
    }
    out
}

/// The `{names}` of a text, sorted.
pub fn places(s: &str) -> Vec<&str> {
    let mut v: Vec<&str> = s.split('{').skip(1).filter_map(|p| p.split_once('}')).map(|(n, _)| n).collect();
    v.sort();
    v
}
