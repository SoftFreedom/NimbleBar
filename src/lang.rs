//! The language NimbleBar speaks. The English is in the code, where it is
//! used; `assets/languages/` has a file for every other language, and
//! `build.rs` puts them in the program as one block of text each. Only the
//! parts of the block that are looked at are ever loaded.
//!
//! - `t!("Text")` is a text in the language in use.
//! - `tf!("{n} windows", n = 3)` is one with something filled in.
//! - `n!("Text")` marks a text in a table, for [`tr`] when it's shown.
//! - `said!("...", ...)` is a text for the log and the user both: English
//!   with `{}`, the language in use with `{:#}` (which `tf!` uses).
//!
//! A `~` ends the English: what follows tells two uses of one word apart, and
//! tells a translator which it is. `t!("Open~a network without a password")`.
//!
//! Never put a text shown to the user into the settings, or compare it.

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// One language file, as `build.rs` found it.
pub struct Language {
    /// What the settings file says: `de`, `pt-BR`.
    pub code: &'static str,
    /// Its own name for itself.
    pub name: &'static str,
    /// The beginnings of Windows' language names it is for, with spaces.
    pub windows: &'static str,
    /// The font its letters need, or none for Segoe UI.
    pub font: &'static str,
    text: &'static str,
    /// Where each translation starts, in the order of the English.
    at: &'static [u32],
}

include!(concat!(env!("OUT_DIR"), "/lang_tables.rs"));

/// The place in [`LANGUAGES`] of the one in use, and one past its end for
/// English.
#[cfg(not(test))]
static NOW: AtomicUsize = AtomicUsize::new(usize::MAX);

// Each test has a thread, and so a language, of its own.
#[cfg(test)]
thread_local!(static NOW: AtomicUsize = const { AtomicUsize::new(usize::MAX) });

#[cfg(not(test))]
fn with_now<R>(f: impl FnOnce(&AtomicUsize) -> R) -> R {
    f(&NOW)
}

#[cfg(test)]
fn with_now<R>(f: impl FnOnce(&AtomicUsize) -> R) -> R {
    NOW.with(f)
}

fn now() -> Option<&'static Language> {
    LANGUAGES.get(with_now(|n| n.load(Relaxed)))
}

/// The language in use, as the settings file names it.
pub fn code() -> &'static str {
    now().map_or("en", |l| l.code)
}

/// The font for text in the language in use.
pub fn font() -> &'static str {
    now().map(|l| l.font).filter(|f| !f.is_empty()).unwrap_or("Segoe UI")
}

/// Every choice there is: code and its own name.
pub fn choices() -> impl Iterator<Item = (&'static str, &'static str)> {
    let mut v: Vec<_> = LANGUAGES.iter().map(|l| (l.code, l.name)).chain([("en", "English")]).collect();
    v.sort_by_key(|(_, name)| name.to_lowercase());
    v.into_iter()
}

/// Speak the language `chosen` in the settings, or for none the first of
/// Windows' (`windows`, best first) that there is. Whether that is another
/// one than before.
pub fn speak(chosen: &str, windows: &[String]) -> bool {
    let to = pick(chosen, windows).unwrap_or(usize::MAX);
    with_now(|n| n.swap(to, Relaxed)) != to
}

fn pick(chosen: &str, windows: &[String]) -> Option<usize> {
    let known = |c: &str| LANGUAGES.iter().position(|l| l.code.eq_ignore_ascii_case(c));
    if chosen.eq_ignore_ascii_case("en") {
        return None;
    }
    if let Some(n) = known(chosen) {
        return Some(n);
    }
    for w in windows {
        let is = |start: &str| {
            w.get(..start.len()).is_some_and(|s| s.eq_ignore_ascii_case(start))
                && matches!(w.as_bytes().get(start.len()), None | Some(b'-'))
        };
        if is("en") {
            return None;
        }
        if let Some(n) = LANGUAGES.iter().position(|l| l.windows.split_whitespace().any(is)) {
            return Some(n);
        }
    }
    None
}

fn key(n: usize) -> &'static str {
    &KEY_TEXT[KEY_AT[n] as usize..KEY_AT[n + 1] as usize]
}

/// `english`, one of the marked texts, in the language in use. English if it
/// has no translation.
pub fn tr(english: &'static str) -> &'static str {
    if let Some(l) = now() {
        let (mut lo, mut hi) = (0, KEY_AT.len() - 1);
        while lo < hi {
            let mid = (lo + hi) / 2;
            match key(mid).cmp(english) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => {
                    let s = &l.text[l.at[mid] as usize..l.at[mid + 1] as usize];
                    if !s.is_empty() {
                        return s;
                    }
                    break;
                }
            }
        }
    }
    english.split_once('~').map_or(english, |(e, _)| e)
}

/// `text` with each `{name}` replaced. `here`: what is filled in is asked
/// for in the language in use.
pub fn fill(text: &str, args: &[(&str, &dyn fmt::Display)], here: bool) -> String {
    let mut out = String::with_capacity(text.len() + 16 * args.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, left)) = after.split_once('}') else {
            rest = after;
            break;
        };
        if let Some((_, v)) = args.iter().find(|(k, _)| *k == name) {
            out += &if here { format!("{v:#}") } else { format!("{v}") };
        }
        rest = left;
    }
    out + rest
}

/// A text for the log (in English) and for the user (in their language).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    english: String,
    here: String,
}

impl Said {
    pub fn new(key: &'static str, args: &[(&str, &dyn fmt::Display)]) -> Said {
        Said {
            english: fill(key.split_once('~').map_or(key, |(e, _)| e), args, false),
            here: fill(tr(key), args, true),
        }
    }

    /// Several as one, with `between` them.
    pub fn joined(all: &[Said], between: &str) -> Said {
        let join = |f: fn(&Said) -> &str| all.iter().map(f).collect::<Vec<_>>().join(between);
        Said { english: join(|s| &s.english), here: join(|s| &s.here) }
    }

    pub fn is_empty(&self) -> bool {
        self.english.is_empty()
    }

    #[cfg(test)]
    pub fn contains(&self, english: &str) -> bool {
        self.english.contains(english)
    }

    /// In the language in use.
    pub fn here(&self) -> String {
        self.here.clone()
    }
}

impl fmt::Display for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if f.alternate() { &self.here } else { &self.english })
    }
}

impl std::error::Error for Said {}

/// Words that are the same in every language: Windows' own, or a name.
impl From<String> for Said {
    fn from(s: String) -> Said {
        Said { english: s.clone(), here: s }
    }
}

#[macro_export]
macro_rules! t {
    ($text:literal) => {
        $crate::lang::tr($text)
    };
}

#[macro_export]
macro_rules! n {
    ($text:literal) => {
        $text
    };
}

#[macro_export]
macro_rules! tf {
    ($text:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::lang::fill($crate::lang::tr($text), &[$((stringify!($name), &$value as &dyn std::fmt::Display)),*], true)
    };
}

#[macro_export]
macro_rules! said {
    ($text:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::lang::Said::new($text, &[$((stringify!($name), &$value as &dyn std::fmt::Display)),*])
    };
}

#[cfg(test)]
#[path = "lang_file.rs"]
mod file;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;

    fn at(p: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join(p)
    }

    /// Every language has every text, once, with the same places to fill in,
    /// and no text that NimbleBar no longer has.
    #[test]
    fn every_language_is_complete() {
        let english: BTreeSet<String> = file::english(&at("src")).into_iter().collect();
        let mut wrong = Vec::new();
        for p in file::files(&at("assets/languages")) {
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            let f = file::parse(&std::fs::read_to_string(&p).unwrap()).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(f.head("code"), name, "the file's name is its code");
            assert!(!f.head("name").is_empty() && !f.head("windows").is_empty(), "{name}: name and windows are needed");
            let mut seen = BTreeSet::new();
            for (e, t) in &f.words {
                if !seen.insert(e.clone()) {
                    wrong.push(format!("{name}: twice: {e}"));
                }
                if !english.contains(e) {
                    wrong.push(format!("{name}: not in NimbleBar: {e}"));
                }
                if file::places(e) != file::places(t) {
                    wrong.push(format!("{name}: other {{places}}: {e} / {t}"));
                }
                if e.matches('\0').count() != t.matches('\0').count() || t.contains('~') {
                    wrong.push(format!("{name}: a character that can't be there: {t}"));
                }
            }
            wrong.extend(english.difference(&seen).map(|e| format!("{name}: missing: {}", e.replace('\n', "\\n"))));
        }
        assert!(wrong.is_empty(), "{} to put right in assets/languages:\n{}", wrong.len(), wrong.join("\n"));
    }

    #[test]
    fn marked_texts_are_found() {
        let src = concat!(
            "a(",
            "t",
            "!(\"One \\\"two\\\"\\n\"), // ",
            "t",
            "!(\"no\")\n \"",
            "t",
            "!(no)\" ",
            "tf",
            "!(\n \"{n} \\\n    left\", n = 1) format!(\"no\") '\"' ",
            "n",
            "!(\"\\u{201c}x\") asser",
            "t",
            "!(\"no\")"
        );
        assert_eq!(file::marked(src), ["One \"two\"\n", "{n} left", "\u{201c}x"]);
    }

    #[test]
    fn windows_languages() {
        let pick = |c: &str, w: &[&str]| {
            super::pick(c, &w.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map_or("en", |n| LANGUAGES[n].code)
        };
        for l in LANGUAGES {
            assert_eq!(pick(l.code, &["en-US"]), l.code);
            assert_eq!(pick("", &[l.windows.split(' ').next().unwrap()]), l.code);
        }
        assert_eq!(pick("en", &["de-DE"]), "en");
        assert_eq!(pick("", &["de-AT", "en-US"]), "de");
        assert_eq!(pick("", &["pt-PT"]), "pt-BR");
        // Simplified and traditional Chinese aren't the same writing.
        assert_eq!((pick("", &["zh-CN"]), pick("", &["zh-Hans-SG"]), pick("", &["zh-TW"])), ("zh-CN", "zh-CN", "en"));
        // None of its own: the next that Windows itself would use.
        assert_eq!(
            (pick("", &["it-IT", "en-US", "de-DE"]), pick("", &["it-IT", "de-DE"]), pick("", &["dead"])),
            ("en", "de", "en")
        );
        // A settings file from a NimbleBar with more languages.
        assert_eq!(pick("xx", &["fr-CA"]), "fr");
    }

    #[test]
    fn filling_in() {
        assert_eq!(fill("{a} of {b}{a}", &[("a", &1), ("b", &"x{a}")], true), "1 of x{a}1");
        let inner = Said { english: "no".into(), here: "nein".into() };
        let e = std::io::Error::other(inner.clone());
        assert_eq!((fill("{e}", &[("e", &e)], false), fill("{e}", &[("e", &e)], true)), ("no".into(), "nein".into()));
        assert_eq!(format!("{inner} {inner:#}"), "no nein");
    }
}
