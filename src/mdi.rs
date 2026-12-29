//! Material Design Icons, the icon set Home Assistant names icons from, and
//! so do NimbleBar's own smart home buttons. The font (`assets/mdi/`, Apache 2.0) is
//! built into the exe and loaded privately by `win::surface::load_mdi_font`.
//! NimbleBar carries it without other companies' logos (`assets/mdi/README.md`);
//! this is the name table, generated from the font's own list by `build.rs`,
//! and the logos' names are not in it.

include!(concat!(env!("OUT_DIR"), "/mdi_names.rs"));

/// The font's family name, for `CreateFontW`.
pub const FAMILY: &str = "Material Design Icons";

/// The code point for an icon name (`lightbulb-off`, also `mdi:lightbulb-off`).
pub fn codepoint(name: &str) -> Option<u32> {
    let n = name.trim();
    let n = n.strip_prefix("mdi:").unwrap_or(n).to_ascii_lowercase();
    NAMES.binary_search_by(|(k, _)| (*k).cmp(n.as_str())).ok().map(|i| NAMES[i].1)
}

/// The icon as text to draw with the MDI font (a surrogate pair in UTF-16).
pub fn glyph(name: &str) -> Option<String> {
    codepoint(name).and_then(char::from_u32).map(String::from)
}

/// Icon names for the settings window's picker: every word of `query`
/// (split on spaces and hyphens) must appear in the name. The exact name
/// comes first, then names starting with the first word, then the rest,
/// shorter names before longer ones. At most `limit`.
pub fn search(query: &str, limit: usize) -> Vec<&'static str> {
    let q = query.trim().to_ascii_lowercase();
    let q = q.strip_prefix("mdi:").unwrap_or(&q);
    let words: Vec<&str> = q.split([' ', '-']).filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, &'static str)> = NAMES
        .iter()
        .map(|(n, _)| *n)
        .filter(|n| words.iter().all(|w| n.contains(w)))
        .map(|n| {
            (
                if n == q {
                    0
                } else if n.starts_with(words[0]) {
                    1
                } else {
                    2
                },
                n,
            )
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.len().cmp(&b.1.len())).then(a.1.cmp(b.1)));
    hits.into_iter().take(limit).map(|(_, n)| n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_ranks_exact_then_prefix() {
        let r = search("light switch", 50);
        assert_eq!(r.first(), Some(&"light-switch"));
        assert!(r.contains(&"light-switch-off"));
        let r = search("lightbulb", 5);
        assert_eq!(r[0], "lightbulb");
        assert!(r.iter().all(|n| n.starts_with("lightbulb")));
        assert!(search("  ", 5).is_empty());
        assert_eq!(search("spotlight", 3)[0], "spotlight");
    }

    #[test]
    fn names_resolve() {
        assert_eq!(codepoint("lightbulb-off"), Some(0xF0E4F));
        assert_eq!(codepoint("light-switch"), Some(0xF097E));
        assert_eq!(codepoint("spotlight-beam"), Some(0xF04C9));
        assert_eq!(codepoint("mdi:Power-Plug"), Some(0xF06A5));
        assert_eq!(codepoint("no-such-icon"), None);
        assert_eq!(glyph("snowflake").map(|g| g.encode_utf16().count()), Some(2));
    }

    #[test]
    fn table_is_sorted_and_whole() {
        assert!(NAMES.len() > 7000);
        assert!(NAMES.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn other_companies_logos_are_not_offered() {
        // Left out of the font NimbleBar carries, so not in the list. This
        // guards the copy given to everyone. In a build of your own, putting
        // a logo back is fine: change this test to match.
        for logo in ["github", "spotify", "microsoft-windows", "apple", "home-assistant", "pokeball"] {
            assert_eq!(codepoint(logo), None, "{logo}");
            assert!(!search(logo, 50).contains(&logo), "{logo}");
        }
        assert_eq!(NAMES.len(), 7175);
    }
}
