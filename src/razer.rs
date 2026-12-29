//! Razer mouse battery over the receiver's HID feature report, without
//! Razer Synapse. The protocol is the one OpenRazer documents; the bytes
//! below were checked on a Viper V3 Pro's wireless receiver.
//! This part is pure;
//! `win::battery` does the HID calls.
//!
//! A report is 90 bytes: status, transaction id, 3 bytes of remaining
//! packets / protocol, data size, command class, command id, 80 bytes of
//! arguments, a checksum (XOR of bytes 2..=87) and a reserved byte. On the
//! wire it is preceded by report id 0, so the feature report is 91 bytes.

pub const VID: u16 = 0x1532;
pub const REPORT_LEN: usize = 90;
pub const FEATURE_LEN: usize = REPORT_LEN + 1;

/// Command class and ids for power.
pub const CLASS_POWER: u8 = 0x07;
pub const CMD_BATTERY: u8 = 0x80;
pub const CMD_CHARGING: u8 = 0x84;

/// Status byte of a reply that carries a value. Anything else (busy,
/// failure, timeout when the mouse is asleep or out of range, not
/// supported) means no reading.
pub const STATUS_OK: u8 = 0x02;

/// A Razer device whose battery we read: its USB product id, the name the
/// bar shows, and the transaction id it answers to.
#[derive(Clone, Copy, Debug)]
pub struct Device {
    pub pid: u16,
    pub name: &'static str,
    pub transaction: u8,
}

/// Add a device here once its product id and transaction id are known.
pub const DEVICES: &[Device] = &[
    // Wireless receiver: tested (0xFF gets status 0x04).
    Device { pid: 0x00C1, name: "Razer Viper V3 Pro", transaction: 0x1F },
    // The mouse on its cable: untested; OpenRazer uses the same id.
    Device { pid: 0x00C0, name: "Razer Viper V3 Pro", transaction: 0x1F },
];

pub fn device(pid: u16) -> Option<&'static Device> {
    DEVICES.iter().find(|d| d.pid == pid)
}

/// The USB product id in a HID interface path, if it's a Razer device's
/// first interface's top-level collection (`vid_1532&pid_00c1&mi_00`, with
/// no `&col`): the only one with Razer's 91-byte feature report.
pub fn pid_in_path(path: &str) -> Option<u16> {
    let p = path.to_ascii_lowercase();
    if !p.contains(&format!("vid_{:04x}&pid_", VID)) || !p.contains("&mi_00#") || p.contains("&col") {
        return None;
    }
    let at = p.find("&pid_")? + 5;
    u16::from_str_radix(p.get(at..at + 4)?, 16).ok()
}

fn checksum(r: &[u8; REPORT_LEN]) -> u8 {
    r[2..88].iter().fold(0, |a, b| a ^ b)
}

/// The feature report (report id 0 first) that asks for `cmd`.
pub fn request(transaction: u8, cmd: u8) -> [u8; FEATURE_LEN] {
    let mut r = [0u8; REPORT_LEN];
    r[1] = transaction;
    r[5] = 0x02; // data size
    r[6] = CLASS_POWER;
    r[7] = cmd;
    r[88] = checksum(&r);
    let mut out = [0u8; FEATURE_LEN];
    out[1..].copy_from_slice(&r);
    out
}

/// The value in a reply to `cmd` (the second argument byte), if the reply
/// is a successful answer to that command.
pub fn value(reply: &[u8], cmd: u8) -> Option<u8> {
    // Accept the reply with or without its leading report id.
    let r: &[u8] = match reply.len() {
        FEATURE_LEN => &reply[1..],
        REPORT_LEN => reply,
        _ => return None,
    };
    let mut a = [0u8; REPORT_LEN];
    a.copy_from_slice(r);
    if a[0] != STATUS_OK || a[6] != CLASS_POWER || a[7] != cmd || a[88] != checksum(&a) {
        return None;
    }
    Some(a[9])
}

/// The battery byte (0 to 255) as a percent, rounded.
pub fn percent(raw: u8) -> u8 {
    ((raw as u32 * 100 + 127) / 255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(nonzero: &[(usize, u8)]) -> Vec<u8> {
        let mut r = vec![0u8; REPORT_LEN];
        for &(i, b) in nonzero {
            r[i] = b;
        }
        r
    }

    #[test]
    fn requests_match_the_pc_probe() {
        let b = request(0x1F, CMD_BATTERY);
        assert_eq!(b[0], 0, "report id");
        assert_eq!(b[1..].to_vec(), bytes(&[(1, 0x1F), (5, 0x02), (6, 0x07), (7, 0x80), (88, 0x85)]));
        let c = request(0x1F, CMD_CHARGING);
        assert_eq!(c[1..].to_vec(), bytes(&[(1, 0x1F), (5, 0x02), (6, 0x07), (7, 0x84), (88, 0x81)]));
    }

    #[test]
    fn replies_from_the_pc_probe() {
        let battery = bytes(&[(0, 0x02), (1, 0x1F), (5, 0x02), (6, 0x07), (7, 0x80), (9, 0x24), (88, 0xA1)]);
        assert_eq!(value(&battery, CMD_BATTERY), Some(36));
        assert_eq!(percent(36), 14);
        let mut with_id = vec![0u8];
        with_id.extend_from_slice(&battery);
        assert_eq!(value(&with_id, CMD_BATTERY), Some(36));
        // The answer to another command doesn't count.
        assert_eq!(value(&battery, CMD_CHARGING), None);
        let charging = bytes(&[(0, 0x02), (1, 0x1F), (5, 0x02), (6, 0x07), (7, 0x84), (88, 0x81)]);
        assert_eq!(value(&charging, CMD_CHARGING), Some(0));
        // Status 0x04 (timeout, wrong transaction id or mouse asleep).
        let timeout = bytes(&[(0, 0x04), (1, 0xFF), (5, 0x02), (6, 0x07), (7, 0x80), (88, 0x85)]);
        assert_eq!(value(&timeout, CMD_BATTERY), None);
        // A bad checksum.
        let mut bad = battery.clone();
        bad[88] = 0;
        assert_eq!(value(&bad, CMD_BATTERY), None);
        assert_eq!(percent(255), 100);
        assert_eq!(percent(0), 0);
    }

    #[test]
    fn paths() {
        let top = r"\\?\hid#vid_1532&pid_00c1&mi_00#8&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(pid_in_path(top), Some(0x00C1));
        assert_eq!(pid_in_path(&top.to_uppercase()), Some(0x00C1));
        let col =
            r"\\?\hid#vid_1532&pid_00c1&mi_00&col03&col01#9&a1b2c3d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert_eq!(pid_in_path(col), None);
        let kbd = r"\\?\hid#vid_1532&pid_00c1&mi_02#8&b2c3d4e&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}\kbd";
        assert_eq!(pid_in_path(kbd), None);
        assert_eq!(pid_in_path(r"\\?\hid#vid_046d&pid_c539&mi_00#x"), None);
    }

    #[test]
    fn device_table() {
        assert_eq!(device(0x00C1).unwrap().transaction, 0x1F);
        assert!(device(0x1234).is_none());
    }
}
