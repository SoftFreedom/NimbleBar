//! The `icons` folder in the settings folder: pictures the user drops in.
//! A picture named after an app (`spotify.png`) is that app's icon with
//! nothing else to set; any other is there to choose from. Pictures chosen
//! from elsewhere are copied to `icons\chosen`, so that clearing out
//! Downloads doesn't lose them; those never go by their name.

/// The folder, in the settings folder.
pub const DIR: &str = "icons";
/// Inside it: copies of pictures chosen from somewhere else.
pub const CHOSEN: &str = "chosen";
/// The note that says what the folder is for.
pub const NOTE_FILE: &str = "Put your icons here.txt";
/// What the note says: the same file goes in the release zip.
pub const NOTE: &str = include_str!("../examples/icons/Put your icons here.txt");

const EXTENSIONS: [&str; 7] = ["png", "ico", "jpg", "jpeg", "bmp", "gif", "webp"];

/// The same kinds, for the file dialog.
pub fn dialog_pattern() -> String {
    EXTENSIONS.map(|e| format!("*.{e}")).join(";")
}

/// The name without its folder and extension.
pub fn stem(file: &str) -> &str {
    let name = file.rsplit(['\\', '/']).next().unwrap_or(file);
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

pub fn is_picture(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, x)| EXTENSIONS.iter().any(|e| x.eq_ignore_ascii_case(e)))
}

/// What names are compared by: letters and digits only, in lower case, so
/// `Visual Studio Code.png` and `visual-studio-code.png` are the same.
pub fn key(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The picture in `files` (names in the folder, sorted) named after an app
/// known by any of `names`: exe or shortcut files, with or without a path.
/// The names are tried in order.
pub fn named_after<'a>(files: &'a [String], names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .map(|n| key(stem(n)))
        .filter(|k| !k.is_empty())
        .find_map(|k| files.iter().find(|f| key(stem(f)) == k))
        .map(String::as_str)
}

/// A name for a copy of `file` that `taken` doesn't have yet:
/// `logo.png`, then `logo (2).png`.
pub fn free_name(file: &str, taken: impl Fn(&str) -> bool) -> String {
    let name = file.rsplit(['\\', '/']).next().unwrap_or(file);
    if !taken(name) {
        return name.to_string();
    }
    let ext = name.rsplit_once('.').map(|(_, x)| format!(".{x}")).unwrap_or_default();
    (2..).map(|n| format!("{} ({n}){ext}", stem(name))).find(|n| !taken(n)).unwrap_or_default()
}

/// The size to load a `w` by `h` picture at: its own, or fitted inside
/// `max` on a side.
pub fn fit(w: u32, h: u32, max: u32) -> (u32, u32) {
    let big = w.max(h);
    if big <= max {
        return (w, h);
    }
    let scale = |v: u32| ((v as u64 * max as u64 / big as u64) as u32).max(1);
    (scale(w), scale(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_picture_named_after_the_app_is_found() {
        let f = files(&["Spotify.PNG", "visual-studio-code.ico", "work.png"]);
        assert_eq!(named_after(&f, &[r"C:\Apps\spotify.exe"]), Some("Spotify.PNG"));
        // The shortcut's name counts as well as the exe's.
        assert_eq!(
            named_after(&f, &[r"C:\x\Code.exe", r"C:\Start\Visual Studio Code.lnk"]),
            Some("visual-studio-code.ico")
        );
        // Only the whole name: not every app with "work" in it.
        assert_eq!(named_after(&f, &["workbench.exe"]), None);
        assert_eq!(named_after(&f, &["", ".exe"]), None);
    }

    #[test]
    fn names_in_other_alphabets_match() {
        assert_eq!(named_after(&files(&["Почта.png"]), &["почта.exe"]), Some("Почта.png"));
    }

    #[test]
    fn only_pictures_count() {
        assert!(is_picture("a.PNG") && is_picture("b.webp"));
        assert!(!is_picture(NOTE_FILE) && !is_picture("png") && !is_picture("x.svg"));
    }

    #[test]
    fn copies_never_take_a_name_in_use() {
        assert_eq!(free_name(r"C:\Downloads\logo.png", |_| false), "logo.png");
        let have = ["logo.png", "logo (2).png"];
        assert_eq!(free_name("logo.png", |n| have.contains(&n)), "logo (3).png");
    }

    #[test]
    fn big_pictures_are_fitted() {
        assert_eq!(fit(256, 256, 512), (256, 256));
        assert_eq!(fit(2000, 1000, 512), (512, 256));
        assert_eq!(fit(10000, 1, 512), (512, 1));
    }
}
