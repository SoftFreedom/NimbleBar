//! The Wi-Fi panel's list: hovering over the Wi-Fi button shows the
//! networks, and one can be switched to or joined there. Pure: `win::wifi`
//! reads Windows' Native Wi-Fi API and hands the raw networks and profiles
//! here, and gives Windows the profile made here for a new network.

/// What it takes to join a network.
use crate::lang::Said;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lock {
    /// No password, and nothing encrypted.
    Open,
    /// WEP. Its key can be worked out in minutes, and a wrong one goes
    /// unnoticed: the network is joined and nothing comes through.
    Wep,
    /// The first WPA with a password, encrypting with TKIP or AES.
    WpaTkip,
    WpaAes,
    /// WPA2 with a password, encrypting with the older TKIP.
    Wpa2Tkip,
    /// Left to Windows: a company account, or an unusual kind.
    #[default]
    Other,
    /// WPA2 with a password.
    Wpa2,
    /// WPA3 with a password.
    Wpa3,
}

impl Lock {
    pub fn asks(self) -> bool {
        !matches!(self, Lock::Open | Lock::Other)
    }

    /// Too old to protect much: Windows calls these not secure.
    pub fn weak(self) -> bool {
        matches!(self, Lock::Wep | Lock::WpaTkip | Lock::WpaAes | Lock::Wpa2Tkip)
    }
}

/// A Wi-Fi password while it is typed and handed to Windows. It has no way
/// to be printed, copied or saved, never moves in memory, and is overwritten
/// when it goes.
pub struct Secret {
    text: Box<[u8; Secret::MOST]>,
    len: usize,
}

impl Default for Secret {
    fn default() -> Self {
        Secret { text: Box::new([0; Secret::MOST]), len: 0 }
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Secret {
    /// A key written out in hexadecimal is the longest there is.
    pub const MOST: usize = 64;

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Add a typed character. Wi-Fi passwords have only the letters, digits
    /// and signs of a plain English keyboard; anything else isn't taken.
    pub fn push(&mut self, c: u16) -> bool {
        let ok = (0x20..=0x7E).contains(&c) && self.len < Self::MOST;
        if ok {
            self.text[self.len] = c as u8;
            self.len += 1;
        }
        ok
    }

    pub fn pop(&mut self) {
        if self.len > 0 {
            self.len -= 1;
            wipe(&mut self.text[self.len..=self.len]);
        }
    }

    pub fn clear(&mut self) {
        wipe(&mut self.text[..]);
        self.len = 0;
    }

    /// The key itself in hexadecimal, rather than a password it's made from.
    fn is_key(&self) -> bool {
        self.len == Self::MOST && self.is_hex()
    }

    fn is_hex(&self) -> bool {
        self.text[..self.len].iter().all(u8::is_ascii_hexdigit)
    }

    /// Whether it can be a password of this kind of network.
    pub fn fits(&self, lock: Lock) -> bool {
        match lock {
            Lock::Open | Lock::Other => false,
            Lock::Wep => matches!(self.len, 5 | 13) || (matches!(self.len, 10 | 26) && self.is_hex()),
            Lock::Wpa3 => (8..=63).contains(&self.len),
            Lock::WpaTkip | Lock::WpaAes | Lock::Wpa2Tkip | Lock::Wpa2 => (8..=63).contains(&self.len) || self.is_key(),
        }
    }
}

/// Overwrite with zeros in a way the compiler can't leave out.
fn wipe<T: Default>(v: &mut [T]) {
    for x in v {
        unsafe { std::ptr::write_volatile(x, T::default()) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}

/// A network's profile as Windows takes it, ending in a zero. It holds the
/// password, so it is overwritten when it goes.
pub struct Profile(Vec<u16>);

impl Drop for Profile {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

impl Profile {
    /// More than the longest profile takes: the text must not move while
    /// it grows, which would leave a copy of the password behind.
    const ROOM: usize = 4096;

    pub fn as_ptr(&self) -> *const u16 {
        self.0.as_ptr()
    }

    fn put(&mut self, text: &str) {
        self.0.extend(text.encode_utf16());
    }

    /// Text between tags.
    fn put_text(&mut self, c: u8) {
        match c {
            b'&' => self.put("&amp;"),
            b'<' => self.put("&lt;"),
            b'>' => self.put("&gt;"),
            _ => self.0.push(c as u16),
        }
    }

    /// The profile named `name` for the network `ssid`. Windows joins it by
    /// itself from then on, but not an open one, or one with WEP, which
    /// proves nothing: any other network can carry the same name.
    pub fn new(name: &str, ssid: &[u8], lock: Lock, secret: &Secret) -> Option<Profile> {
        let (auth, cipher) = match lock {
            Lock::Open => ("open", "none"),
            Lock::Wep => ("open", "WEP"),
            Lock::WpaTkip => ("WPAPSK", "TKIP"),
            Lock::WpaAes => ("WPAPSK", "AES"),
            Lock::Wpa2Tkip => ("WPA2PSK", "TKIP"),
            Lock::Wpa2 => ("WPA2PSK", "AES"),
            Lock::Wpa3 => ("WPA3SAE", "AES"),
            Lock::Other => return None,
        };
        if !joinable(name) || ssid.is_empty() || ssid.len() > 32 || (lock.asks() && !secret.fits(lock)) {
            return None;
        }
        let mut p = Profile(Vec::with_capacity(Self::ROOM));
        p.put(
            "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>",
        );
        p.put(&name.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
        p.put("</name><SSIDConfig><SSID><hex>");
        for b in ssid {
            p.put(&format!("{b:02X}"));
        }
        p.put("</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>");
        p.put(if matches!(lock, Lock::Open | Lock::Wep) { "manual" } else { "auto" });
        p.put("</connectionMode><MSM><security><authEncryption><authentication>");
        p.put(auth);
        p.put("</authentication><encryption>");
        p.put(cipher);
        p.put("</encryption><useOneX>false</useOneX></authEncryption>");
        if lock.asks() {
            p.put("<sharedKey><keyType>");
            p.put(if lock == Lock::Wep || secret.is_key() { "networkKey" } else { "passPhrase" });
            p.put("</keyType><protected>false</protected><keyMaterial>");
            for &c in &secret.text[..secret.len] {
                p.put_text(c);
            }
            p.put("</keyMaterial></sharedKey>");
        }
        p.put("</security></MSM></WLANProfile>");
        p.0.push(0);
        debug_assert!(p.0.capacity() == Self::ROOM);
        Some(p)
    }
}

/// Whether a network's name can name its profile too.
pub fn joinable(name: &str) -> bool {
    !name.trim().is_empty()
        && name == name.trim()
        && !name.chars().any(|c| c.is_control() || matches!(c, '\u{FFFD}'..='\u{FFFF}'))
}

/// Why a network wasn't joined, for the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// Windows suspects or knows it's the password.
    Password,
    /// It may be the password: WPA3 never says so.
    MaybePassword,
    /// Out of range, or no answer.
    NoAnswer,
    /// Windows' own words for the rest.
    Windows(Said),
}

impl Why {
    pub fn words(&self) -> Said {
        match self {
            Why::Password => said!("Wrong password"),
            Why::MaybePassword => said!("Not joined: check the password"),
            Why::NoAnswer => said!("No answer from this network"),
            Why::Windows(w) if w.is_empty() => said!("Windows couldn't connect"),
            Why::Windows(w) => w.clone(),
        }
    }

    /// Whether to ask for the password again.
    pub fn about_password(&self) -> bool {
        matches!(self, Why::Password | Why::MaybePassword)
    }
}

/// Windows' reason codes (`wlanapi.h`), read for a network of kind `lock`.
/// `words` is Windows' own text for the code.
pub fn why(code: u32, lock: Lock, words: String) -> Why {
    const NO_ANSWER: [u32; 3] = [0x2_800B, 0x3_8002, 0x3_8003];
    match code {
        // Key mismatch; a mismatch suspected; the key exchange timed out,
        // which is what a wrong WPA2 password looks like from here; a key
        // of a wrong length or with characters no key has.
        0x2_800D | 0x4_8014 | 0x4_8004 | 0x4_8005 | 0x4_0003 | 0x4_0004 | 0x4_0016 | 0x4_0017 => Why::Password,
        // WPA3 checks the password as part of joining.
        0x3_8002 if lock == Lock::Wpa3 => Why::MaybePassword,
        c if NO_ANSWER.contains(&c) => Why::NoAnswer,
        // Any other failure of the security step.
        0x4_8000..=0x4_FFFF if lock.asks() => Why::MaybePassword,
        _ => Why::Windows(words.split_whitespace().collect::<Vec<_>>().join(" ").into()),
    }
}

/// A name for the profile that no saved one has: Windows gives a second
/// network of the same name a number too.
pub fn free_name(ssid: &str, taken: &[String]) -> String {
    let used = |n: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(n));
    std::iter::once(ssid.to_string()).chain((2..).map(|n| format!("{ssid} {n}"))).find(|n| !used(n)).unwrap_or_default()
}

/// One network in range, as Windows lists it (one entry per network and
/// profile, so the same name can come more than once).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    pub ssid: String,
    /// 0..=100.
    pub signal: u8,
    pub secured: bool,
    pub lock: Lock,
    /// The name as the network sends it, which needn't be text.
    pub raw: Vec<u8>,
    /// The saved profile it would connect with, if Windows has one.
    pub profile: Option<String>,
    pub connected: bool,
}

/// What the panel shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// A Wi-Fi adapter is there.
    pub adapter: bool,
    /// Networks in range, the connected one first, then by signal.
    pub networks: Vec<Seen>,
    /// Saved networks that aren't in range, by name.
    pub known: Vec<String>,
}

impl State {
    /// The profile of a row in the panel: a network in range, or a saved
    /// one that isn't.
    pub fn saved(&self, row: Row) -> Option<&str> {
        match row {
            Row::InRange(n) => self.networks.get(n)?.profile.as_deref(),
            Row::Known(k) => self.known.get(k).map(String::as_str),
        }
    }
}

/// A network's place in [`State`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    InRange(usize),
    Known(usize),
}

/// One row per network name: the connected entry, else the one with a
/// profile, else the strongest. Hidden networks (no name) are left out.
pub fn build(seen: Vec<Seen>, profiles: Vec<String>) -> State {
    let mut networks: Vec<Seen> = Vec::new();
    for s in seen.into_iter().filter(|s| !s.ssid.is_empty()) {
        match networks.iter_mut().find(|n| n.ssid == s.ssid) {
            Some(n) => {
                n.connected |= s.connected;
                n.signal = n.signal.max(s.signal);
                // An open network that borrows a locked one's name must not
                // stand for it.
                n.secured |= s.secured;
                if s.lock > n.lock {
                    n.lock = s.lock;
                    n.raw = s.raw;
                }
                if n.profile.is_none() {
                    n.profile = s.profile;
                }
            }
            None => networks.push(s),
        }
    }
    networks.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then(b.signal.cmp(&a.signal))
            .then(a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    let mut known: Vec<String> = profiles
        .into_iter()
        .filter(|p| !networks.iter().any(|n| n.profile.as_deref() == Some(p.as_str()) || n.ssid == *p))
        .collect();
    known.sort_by_key(|k| k.to_lowercase());
    known.dedup();
    State { adapter: true, networks, known }
}

/// Signal as Windows' four bars: 1 to 4.
pub fn bars(signal: u8) -> u8 {
    match signal {
        0..=24 => 1,
        25..=49 => 2,
        50..=74 => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(ssid: &str, signal: u8, profile: Option<&str>, connected: bool) -> Seen {
        Seen {
            ssid: ssid.into(),
            signal,
            secured: true,
            lock: Lock::Wpa2,
            raw: ssid.into(),
            profile: profile.map(str::to_string),
            connected,
        }
    }

    #[test]
    fn one_row_per_name_connected_first() {
        let st = build(
            vec![
                s("Cafe", 90, None, false),
                s("Home", 40, Some("Home"), true),
                s("Home", 70, None, false),
                s("", 99, None, false),
                s("Neighbour", 60, None, false),
            ],
            vec!["Home".into(), "Office".into(), "Airport".into()],
        );
        let names: Vec<&str> = st.networks.iter().map(|n| n.ssid.as_str()).collect();
        assert_eq!(names, ["Home", "Cafe", "Neighbour"]);
        assert_eq!(st.networks[0].signal, 70);
        assert_eq!(st.networks[0].profile.as_deref(), Some("Home"));
        assert_eq!(st.known, ["Airport", "Office"]);
        assert_eq!((bars(10), bars(49), bars(74), bars(100)), (1, 2, 3, 4));
    }

    fn secret(text: &str) -> Secret {
        let mut s = Secret::default();
        for c in text.encode_utf16() {
            s.push(c);
        }
        s
    }

    fn text(p: &Profile) -> String {
        String::from_utf16(&p.0).unwrap()
    }

    #[test]
    fn an_open_network_with_a_locked_ones_name_doesnt_replace_it() {
        let open = Seen { lock: Lock::Open, secured: false, ..s("Home", 99, None, false) };
        for list in [vec![open.clone(), s("Home", 40, None, false)], vec![s("Home", 40, None, false), open]] {
            let st = build(list, Vec::new());
            assert_eq!((st.networks.len(), st.networks[0].lock, st.networks[0].secured), (1, Lock::Wpa2, true));
        }
    }

    #[test]
    fn a_password_takes_what_a_password_can_have() {
        let mut p = secret("pass word~é\u{1}\n");
        assert_eq!(p.len(), 10);
        assert!(p.fits(Lock::Wpa2) && p.fits(Lock::Wpa3) && !p.fits(Lock::Open) && !p.fits(Lock::Other));
        for _ in 0..3 {
            p.pop();
        }
        assert!(!p.fits(Lock::Wpa2), "seven is too short");
        assert!(p.text[7..].iter().all(|b| *b == 0));
        p.clear();
        p.pop();
        assert!(p.is_empty() && p.text.iter().all(|b| *b == 0));
        // 64 digits are the key itself, which WPA3 doesn't have.
        let key = secret(&"0a".repeat(40));
        assert_eq!(key.len(), 64);
        assert!(key.fits(Lock::Wpa2) && !key.fits(Lock::Wpa3));
        assert!(!secret(&"xy".repeat(32)).fits(Lock::Wpa2));
        for lock in [Lock::WpaTkip, Lock::WpaAes, Lock::Wpa2Tkip] {
            assert!(key.fits(lock) && secret("12345678").fits(lock) && !secret("1234567").fits(lock));
        }
        // WEP's keys have four lengths, two of them in hexadecimal.
        let wep: Vec<usize> = (0..=64).filter(|n| secret(&"a".repeat(*n)).fits(Lock::Wep)).collect();
        assert_eq!(wep, [5, 10, 13, 26]);
        let wep: Vec<usize> = (0..=64).filter(|n| secret(&"x".repeat(*n)).fits(Lock::Wep)).collect();
        assert_eq!(wep, [5, 13]);
    }

    #[test]
    fn a_weaker_network_doesnt_stand_for_a_stronger_one() {
        let of = |lock| Seen { lock, ..s("Home", 50, None, false) };
        for (weak, strong) in [
            (Lock::Open, Lock::Wep),
            (Lock::Wep, Lock::WpaTkip),
            (Lock::Wpa2Tkip, Lock::Other),
            (Lock::Wep, Lock::Wpa2),
            (Lock::Wpa2, Lock::Wpa3),
        ] {
            assert_eq!(build(vec![of(strong), of(weak)], Vec::new()).networks[0].lock, strong);
            assert_eq!(build(vec![of(weak), of(strong)], Vec::new()).networks[0].lock, strong);
        }
    }

    #[test]
    fn the_profile_windows_is_given() {
        let p = Profile::new("Tom & <Co>", "Tom & <Co>".as_bytes(), Lock::Wpa3, &secret("a<b>&\"c' d")).unwrap();
        let t = text(&p);
        assert!(t.contains("<name>Tom &amp; &lt;Co&gt;</name><SSIDConfig><SSID><hex>546F6D2026203C436F3E</hex>"));
        assert!(t.contains("<authentication>WPA3SAE</authentication><encryption>AES</encryption>"));
        assert!(t.contains(
            "<keyType>passPhrase</keyType><protected>false</protected><keyMaterial>a&lt;b&gt;&amp;\"c' d</keyMaterial>"
        ));
        assert!(t.contains("<connectionMode>auto</connectionMode>") && t.ends_with("</WLANProfile>\0"));
        // An open one: nothing secret in it, and joined only when asked.
        let t = text(&Profile::new("Cafe", b"Cafe", Lock::Open, &Secret::default()).unwrap());
        assert!(
            t.contains("<authentication>open</authentication><encryption>none</encryption>")
                && t.contains("manual")
                && !t.contains("sharedKey")
        );
        let key = text(&Profile::new("Home", b"Home", Lock::Wpa2, &secret(&"0a".repeat(32))).unwrap());
        assert!(key.contains("<keyType>networkKey</keyType>"));
        // WEP: always a key, and joined only when asked.
        let wep = text(&Profile::new("Old", b"Old", Lock::Wep, &secret("ab<de")).unwrap());
        assert!(
            wep.contains("<authentication>open</authentication><encryption>WEP</encryption>") && wep.contains("manual")
        );
        assert!(wep.contains("<keyType>networkKey</keyType><protected>false</protected><keyMaterial>ab&lt;de<"));
        for (lock, want) in [
            (Lock::WpaTkip, ">WPAPSK</authentication><encryption>TKIP<"),
            (Lock::WpaAes, ">WPAPSK</authentication><encryption>AES<"),
            (Lock::Wpa2Tkip, ">WPA2PSK</authentication><encryption>TKIP<"),
        ] {
            let t = text(&Profile::new("Old", b"Old", lock, &secret("long enough")).unwrap());
            assert!(t.contains(want) && t.contains("passPhrase") && t.contains(">auto<"), "{lock:?}");
        }
    }

    #[test]
    fn the_longest_profile_stays_where_it_was_made() {
        let name = "&".repeat(32);
        let p = Profile::new(&name, name.as_bytes(), Lock::Wpa2, &secret(&"&".repeat(63))).unwrap();
        assert_eq!(p.0.capacity(), Profile::ROOM);
    }

    #[test]
    fn no_profile_for_what_cant_have_one() {
        let ok = secret("long enough");
        for (name, ssid, lock) in [
            ("Work", &b"Work"[..], Lock::Other),
            ("", b"", Lock::Wpa2),
            ("a\u{7}", b"a\x07", Lock::Wpa2),
            (" x", b" x", Lock::Open),
            ("bad\u{FFFD}", b"bad\xFF", Lock::Open),
            ("x", &[b'x'; 33], Lock::Open),
        ] {
            assert!(Profile::new(name, ssid, lock, &ok).is_none(), "{name:?}");
        }
        assert!(Profile::new("Home", b"Home", Lock::Wpa2, &secret("short")).is_none());
    }

    #[test]
    fn reasons_in_words() {
        let w = |code, lock| why(code, lock, "Windows says  so.\r\n".into()).words().to_string();
        assert_eq!(w(294_932, Lock::Wpa2), "Wrong password");
        assert_eq!(w(294_917, Lock::Wpa2), "Wrong password");
        assert_eq!(w(229_378, Lock::Wpa3), "Not joined: check the password");
        assert_eq!(w(229_378, Lock::Wpa2), "No answer from this network");
        assert_eq!(w(163_851, Lock::Open), "No answer from this network");
        assert_eq!(w(294_919, Lock::Wpa3), "Not joined: check the password");
        assert_eq!(w(163_844, Lock::Wpa2), "Windows says so.");
        assert_eq!(why(1, Lock::Open, String::new()).words().to_string(), "Windows couldn't connect");
    }

    #[test]
    fn a_second_network_of_the_same_name_gets_a_number() {
        let taken = ["home".to_string(), "Home 2".into()];
        assert_eq!(free_name("Home", &taken), "Home 3");
        assert_eq!(free_name("Cafe", &taken), "Cafe");
    }

    /// Profiles for checking against Windows' own schema, with made-up
    /// names: `cargo test --release write_profiles -- --ignored`, which
    /// writes to the folder in `PROFILES_TO`.
    #[test]
    #[ignore]
    fn write_profiles() {
        let to = std::path::PathBuf::from(std::env::var_os("PROFILES_TO").expect("PROFILES_TO"));
        for (n, name, lock, pass) in [
            ("open", "Cafe & Bar", Lock::Open, ""),
            ("wpa2", "Made up", Lock::Wpa2, "not <a> real & one"),
            ("key", "Made up", Lock::Wpa2, &"0a".repeat(32) as &str),
            ("wpa3", "Größe", Lock::Wpa3, "not a real one"),
            ("wep", "Made up", Lock::Wep, "abcde"),
            ("wep-hex", "Made up", Lock::Wep, "0123456789"),
            ("wpa-tkip", "Made up", Lock::WpaTkip, "not a real one"),
            ("wpa-aes", "Made up", Lock::WpaAes, "not a real one"),
            ("wpa2-tkip", "Made up", Lock::Wpa2Tkip, "not a real one"),
        ] {
            let t = text(&Profile::new(name, name.as_bytes(), lock, &secret(pass)).unwrap());
            std::fs::write(to.join(format!("{n}.xml")), t.trim_end_matches('\0')).unwrap();
        }
    }
}
