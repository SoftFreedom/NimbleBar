//! Puts the git commit into the build, so the log says which build is running,
//! and turns the Material Design Icons name list (`assets/mdi/_variables.scss`)
//! into a sorted Rust table for `src/mdi.rs`, without the icons that are left
//! out of NimbleBar's copy of the font (`assets/mdi/removed-icons.txt`), and
//! tells the linker which Windows libraries to load only when they are used.
use std::fmt::Write as _;

#[path = "src/lang_file.rs"]
#[allow(dead_code)]
mod lang_file;

fn main() {
    let commit = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into());
    println!("cargo:rustc-env=NIMBLEBAR_COMMIT={commit}");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs/heads");

    // Windows' HTTP client and hashing are used only by an encrypted Home
    // Assistant connection and the updater, and UI Automation only when a
    // screen reader asks. Loaded at their first use, they cost nobody else
    // anything.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:winhttp.dll");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:bcrypt.dll");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:uiautomationcore.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
        // The guardian uses none of them, and the linker would say so.
        println!("cargo:rustc-link-arg-bins=/IGNORE:4199");
        println!("cargo:rustc-link-arg-bins={}", icon().display());
    }

    // Lines look like `  "lightbulb-off": F0E4F,`.
    let scss = "assets/mdi/_variables.scss";
    println!("cargo:rerun-if-changed={scss}");
    let text = std::fs::read_to_string(scss).expect("assets/mdi/_variables.scss");
    // Other companies' logos: not in the font NimbleBar carries, so not in
    // its list of names either.
    let removed_file = "assets/mdi/removed-icons.txt";
    println!("cargo:rerun-if-changed={removed_file}");
    let removed_text = std::fs::read_to_string(removed_file).expect("assets/mdi/removed-icons.txt");
    let removed: std::collections::HashSet<&str> =
        removed_text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let mut icons: Vec<(String, u32)> = text
        .lines()
        .filter_map(|l| {
            let l = l.trim().strip_prefix('"')?;
            let (name, rest) = l.split_once("\":")?;
            let hex = rest.trim().trim_end_matches(',');
            Some((name.to_string(), u32::from_str_radix(hex, 16).ok()?))
        })
        .filter(|(name, _)| !removed.contains(name.as_str()))
        .collect();
    icons.sort();
    icons.dedup_by(|a, b| a.0 == b.0);
    assert!(icons.len() > 7000, "MDI name list looks wrong: {} names", icons.len());
    let mut out = String::from(
        "/// Material Design Icons: (name, code point), sorted by name.\npub static NAMES: &[(&str, u32)] = &[\n",
    );
    for (n, c) in &icons {
        let _ = writeln!(out, "    (\"{n}\", 0x{c:X}),");
    }
    out.push_str("];\n");
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("mdi_names.rs");
    std::fs::write(dest, out).unwrap();
    languages();
}

/// The programs' icon as a compiled resource file, which Microsoft's linker
/// takes as it is: no resource compiler is needed. The icon is number 1.
fn icon() -> std::path::PathBuf {
    let file = "assets/nimblebar.ico";
    println!("cargo:rerun-if-changed={file}");
    let ico = std::fs::read(file).expect(file);
    // One resource: its header, then the data, both filled up to four bytes.
    fn add(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes());
        for n in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0x1010, 0, 0, 0, 0, 0u16] {
            out.extend(n.to_le_bytes());
        }
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let mut out = Vec::new();
    // The empty resource every such file starts with.
    out.extend([0, 0, 0, 0, 32, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]);
    out.resize(32, 0);
    // The list of sizes is the file's own, with each picture's number in
    // place of where it starts.
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut list = ico[..6].to_vec();
    for i in 0..count {
        let e = &ico[6 + 16 * i as usize..][..16];
        let n = |at: usize| u32::from_le_bytes(e[at..at + 4].try_into().unwrap()) as usize;
        add(&mut out, 3, i + 1, &ico[n(12)..][..n(8)]);
        list.extend(&e[..12]);
        list.extend((i + 1).to_le_bytes());
    }
    add(&mut out, 14, 1, &list);
    let dest = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&dest, out).unwrap();
    dest
}

/// The tables of `src/lang.rs`: the English found in the source, and every
/// language file's translations in the same order.
fn languages() {
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let folder = std::path::Path::new("assets/languages");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=assets/languages");
    let keys = lang_file::english(std::path::Path::new("src"));
    // One text, and where each part of it starts.
    let block = |file: &str, parts: &[&str]| {
        let mut at = vec![0];
        at.extend(parts.iter().scan(0, |sum, p| {
            *sum += p.len();
            Some(*sum)
        }));
        std::fs::write(out.join(file), parts.concat()).expect("OUT_DIR");
        (format!("include_str!(concat!(env!(\"OUT_DIR\"), \"/{file}\"))"), format!("{at:?}"))
    };
    let (text, at) = block("lang_keys.txt", &keys.iter().map(String::as_str).collect::<Vec<_>>());
    let mut rs = format!(
        "static KEY_TEXT: &str = {text};\nstatic KEY_AT: &[u32] = &{at};\npub static LANGUAGES: &[Language] = &[\n"
    );
    for p in lang_file::files(folder) {
        let f = lang_file::parse(&std::fs::read_to_string(&p).expect("a language file"))
            .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let words: std::collections::HashMap<&str, &str> =
            f.words.iter().map(|(e, t)| (e.as_str(), t.as_str())).collect();
        let translated: Vec<&str> = keys.iter().map(|k| words.get(k.as_str()).copied().unwrap_or("")).collect();
        let (text, at) = block(&format!("lang_{}.txt", f.head("code")), &translated);
        let _ = writeln!(
            rs,
            "    Language {{ code: {:?}, name: {:?}, windows: {:?}, font: {:?}, text: {text}, at: &{at} }},",
            f.head("code"),
            f.head("name"),
            f.head("windows"),
            f.head("font")
        );
    }
    rs.push_str("];\n");
    std::fs::write(out.join("lang_tables.rs"), rs).expect("OUT_DIR");
}
