//! Why an encrypted connection failed, in words. Windows' HTTP client
//! (`win/winhttp.rs`) gives a number and, for a certificate it refuses, a set
//! of flags; these are the sentences for them.
//!
//! A certificate Windows doesn't accept is never accepted here either: the
//! words say what is wrong with it, so it can be put right.

use crate::lang::Said;

// winhttp.h, WINHTTP_CALLBACK_STATUS_FLAG_*
pub const REV_FAILED: u32 = 0x1;
pub const INVALID_CERT: u32 = 0x2;
pub const REVOKED: u32 = 0x4;
pub const INVALID_CA: u32 = 0x8;
pub const WRONG_NAME: u32 = 0x10;
pub const DATE_INVALID: u32 = 0x20;
pub const WRONG_USAGE: u32 = 0x40;
pub const CHANNEL_ERROR: u32 = 0x8000_0000;

/// What is wrong with the certificate `host` showed.
pub fn certificate(flags: u32, host: &str) -> Said {
    let mut why = Vec::new();
    if flags & DATE_INVALID != 0 {
        why.push(said!("it has expired or isn't valid yet (check this PC's date too)"));
    }
    if flags & WRONG_NAME != 0 {
        why.push(said!("it is for another name than the one in the address"));
    }
    if flags & INVALID_CA != 0 {
        why.push(said!("Windows doesn't know who issued it, as with a self-signed one"));
    }
    if flags & REVOKED != 0 {
        why.push(said!("its issuer has withdrawn it"));
    }
    if flags & WRONG_USAGE != 0 {
        why.push(said!("it isn't meant for a server"));
    }
    if flags & REV_FAILED != 0 {
        why.push(said!("Windows couldn't check whether it was withdrawn"));
    }
    if why.is_empty() && flags & INVALID_CERT != 0 {
        why.push(said!("it is damaged or not a valid one"));
    }
    if why.is_empty() {
        return said!(
            "no encrypted connection could be made with {host}: it may not use https on this port",
            host = host
        );
    }
    said!("Windows doesn't accept the certificate of {host}: {why}", host = host, why = Said::joined(&why, "; "))
}

/// A WinHTTP error code. `flags` are what came with a refused certificate.
pub fn words(code: u32, flags: u32, host: &str) -> Said {
    match code {
        12175 | 12157 => certificate(flags, host),
        12002 => said!("{host} didn't answer in time", host = host),
        12007 => said!("there is no address for the name {host}", host = host),
        12029 => said!("couldn't connect to {host}: nothing answers there", host = host),
        12030 => said!("the connection to {host} was closed", host = host),
        12044 => said!("{host} asks for a certificate from this PC, which NimbleBar can't give", host = host),
        12152 => said!("the answer from {host} made no sense", host = host),
        12017 => said!("cancelled"),
        c => said!("the connection to {host} failed (Windows error {c})", host = host, c = c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_certificate_fault_is_named() {
        let w = |f| words(12175, f, "ha.example.org");
        assert!(w(INVALID_CA).contains("self-signed"));
        assert!(w(WRONG_NAME).contains("another name"));
        assert!(w(DATE_INVALID).contains("expired"));
        assert!(w(REVOKED).contains("withdrawn"));
        // A self-signed one made for another name has two faults: say both.
        let both = w(INVALID_CA | WRONG_NAME);
        assert!(both.contains("self-signed") && both.contains("another name"), "{both}");
        // INVALID_CERT comes along with the others and adds nothing then.
        assert!(!w(INVALID_CERT | DATE_INVALID).contains("damaged"));
        assert!(w(INVALID_CERT).contains("damaged"));
    }

    #[test]
    fn no_certificate_at_all_isnt_blamed_on_one() {
        for f in [0, CHANNEL_ERROR] {
            let w = words(12175, f, "ha.local");
            assert!(w.contains("may not use https") && !w.contains("certificate"), "{w}");
        }
    }
}
