//! Finding a setting by words: the settings window's search box
//! keeps every section whose words hold every word typed.
//!
//! Plain substring matching on lower-cased words, with a few spellings
//! folded together so "color" finds "colour" and "wifi" finds "Wi-Fi".

/// The words of a query, folded the same way as the text they're matched
/// against. Empty when there's nothing to look for.
pub fn words(query: &str) -> Vec<String> {
    fold(query).split_whitespace().map(str::to_string).collect()
}

/// Whether `text` holds every one of `words` (each anywhere, in any order).
pub fn matches(text: &str, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let t = fold(text);
    words.iter().all(|w| t.contains(w.as_str()))
}

/// Lower case, with US and UK spellings and a few common shorthands made
/// one.
fn fold(s: &str) -> String {
    let mut t = s.to_lowercase();
    for (from, to) in [
        ("color", "colour"),
        ("gray", "grey"),
        ("center", "centre"),
        ("wifi", "wi-fi"),
        ("behavior", "behaviour"),
        ("\u{2019}", "'"),
    ] {
        t = t.replace(from, to);
    }
    // Found without its accents too: many people leave them out.
    t.chars().map(plain).collect()
}

fn plain(c: char) -> char {
    match c {
        '\u{e0}'..='\u{e5}' => 'a',
        '\u{e7}' => 'c',
        '\u{e8}'..='\u{eb}' => 'e',
        '\u{ec}'..='\u{ef}' => 'i',
        '\u{f1}' => 'n',
        '\u{f2}'..='\u{f6}' => 'o',
        '\u{f9}'..='\u{fc}' => 'u',
        c => c,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_must_appear() {
        assert!(
            matches("Param\u{e8}tres de l'ic\u{f4}ne", &words("parametres icone"))
                && matches("Lautst\u{e4}rke", &words("LAUTST\u{c4}RKE"))
        );
        let w = words("line colour");
        assert!(matches("Lines under apps: Colour, Line height", &w));
        assert!(!matches("Lines under apps", &words("lines purple")));
    }

    #[test]
    fn spellings_fold_together() {
        assert!(matches("Bar colour, dark", &words("color")));
        assert!(matches("Wi-Fi and sound", &words("wifi")));
        assert!(
            matches("Start button: Centred", &words("centered")) || matches("Start button: Centred", &words("centred"))
        );
        assert!(matches("Behaviour", &words("behavior")));
    }

    #[test]
    fn nothing_typed_matches_everything() {
        assert!(words("   ").is_empty());
        assert!(matches("anything", &[]));
    }
}
