//! What the PC is online through, for the network button (`crate::net`).
//! Windows calls when an adapter, a route or the internet's reach changes; a
//! worker then reads all three and tells the bar if the answer is new. No
//! timer: with nothing changing, nothing runs.

use super::util::{post_box, WM_APP_NET};
use crate::net::{self, Adapter, Medium, Reach};
use core::ffi::c_void;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::OnceLock;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::NetworkManagement::Ndis::{
    IfOperStatusUp, MediaConnectStateConnected, NdisPhysicalMediumBluetooth,
};
use windows::Win32::Networking::WinSock::*;

/// Wakes the worker. It holds one wake-up: more changes meanwhile are
/// covered by the read that follows it.
static WAKE: OnceLock<SyncSender<()>> = OnceLock::new();

fn wake() {
    if let Some(tx) = WAKE.get() {
        let _ = tx.try_send(());
    }
}

unsafe extern "system" fn on_interface(_: *const c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
    wake();
}

unsafe extern "system" fn on_route(_: *const c_void, _: *const MIB_IPFORWARD_ROW2, _: MIB_NOTIFICATION_TYPE) {
    wake();
}

unsafe extern "system" fn on_reach(_: *const c_void, _: NL_NETWORK_CONNECTIVITY_HINT) {
    wake();
}

pub fn start() {
    let (tx, rx) = sync_channel(1);
    if WAKE.set(tx).is_err() {
        return;
    }
    let _ = std::thread::Builder::new().name("network".into()).stack_size(128 * 1024).spawn(move || {
        // Asked first, then read, so a change between the two isn't missed.
        let mut h = [HANDLE::default(); 3];
        unsafe {
            let _ = NotifyIpInterfaceChange(AF_UNSPEC, Some(on_interface), None, false, &mut h[0]);
            let _ = NotifyRouteChange2(AF_UNSPEC, Some(on_route), std::ptr::null(), false, &mut h[1]);
            let _ = NotifyNetworkConnectivityHintChange(Some(on_reach), None, false, &mut h[2]);
        }
        let mut last = None;
        loop {
            let now = net::status(&unsafe { adapters() }, reach());
            if last != Some(now) {
                last = Some(now);
                post_box(WM_APP_NET, now);
            }
            if rx.recv().is_err() {
                return;
            }
        }
    });
}

#[allow(non_upper_case_globals)] // Windows' names
fn reach() -> Reach {
    let mut hint = NL_NETWORK_CONNECTIVITY_HINT::default();
    if unsafe { GetNetworkConnectivityHint(&mut hint) }.is_err() {
        return Reach::Internet;
    }
    match hint.ConnectivityLevel {
        NetworkConnectivityLevelHintNone => Reach::Nothing,
        NetworkConnectivityLevelHintLocalAccess => Reach::Local,
        NetworkConnectivityLevelHintConstrainedInternetAccess => Reach::SignIn,
        _ => Reach::Internet,
    }
}

/// The connected adapters. Windows lists each one again for every filter
/// driver on it; those aren't hardware and have no routes.
unsafe fn adapters() -> Vec<Adapter> {
    let ways = unsafe { ways_out() };
    let mut out = Vec::new();
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() {
        return out;
    }
    // SAFETY: the call succeeded, so `table` holds `NumEntries` rows from `Table`
    // on. It is freed below, after the last use of `rows`.
    let rows = unsafe { std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize) };
    for r in rows {
        let up = r.OperStatus == IfOperStatusUp && r.MediaConnectState == MediaConnectStateConnected;
        // Loopback, and a Bluetooth link to a phone or another PC.
        if !up || r.Type == IF_TYPE_SOFTWARE_LOOPBACK || r.PhysicalMediumType == NdisPhysicalMediumBluetooth {
            continue;
        }
        let hardware = r.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
        let way_out = ways.iter().filter(|(i, _)| *i == r.InterfaceIndex).map(|(_, cost)| *cost).min();
        if !hardware && way_out.is_none() {
            continue;
        }
        let medium = match r.Type {
            IF_TYPE_ETHERNET_CSMACD => Medium::Cable,
            IF_TYPE_IEEE80211 => Medium::Wifi,
            IF_TYPE_WWANPP | IF_TYPE_WWANPP2 => Medium::Mobile,
            _ => Medium::Other,
        };
        out.push(Adapter { medium, hardware, way_out });
    }
    unsafe { FreeMibTable(table as *const c_void) };
    out
}

/// The routes to everywhere: the interface each uses, and its whole cost
/// (the route's plus the interface's), as Windows compares them.
unsafe fn ways_out() -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIpForwardTable2(AF_UNSPEC, &mut table) }.is_err() || table.is_null() {
        return out;
    }
    // SAFETY: the call succeeded, so `table` holds `NumEntries` rows from `Table`
    // on. It is freed below, after the last use of `rows`.
    let rows = unsafe { std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize) };
    for r in rows.iter().filter(|r| r.DestinationPrefix.PrefixLength == 0) {
        let mut i = MIB_IPINTERFACE_ROW {
            Family: unsafe { r.DestinationPrefix.Prefix.si_family },
            InterfaceIndex: r.InterfaceIndex,
            ..Default::default()
        };
        let cost = if unsafe { GetIpInterfaceEntry(&mut i) }.is_ok() { i.Metric } else { 0 };
        out.push((r.InterfaceIndex, r.Metric.saturating_add(cost)));
    }
    unsafe { FreeMibTable(table as *const c_void) };
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This PC's own connection, and how often Windows calls while nothing
    /// changes: `cargo test --release this_pcs_network -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn this_pcs_network() {
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        static CALLS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
        unsafe extern "system" fn a(_: *const c_void, _: *const MIB_IPINTERFACE_ROW, _: MIB_NOTIFICATION_TYPE) {
            CALLS[0].fetch_add(1, Relaxed);
        }
        unsafe extern "system" fn b(_: *const c_void, _: *const MIB_IPFORWARD_ROW2, _: MIB_NOTIFICATION_TYPE) {
            CALLS[1].fetch_add(1, Relaxed);
        }
        unsafe extern "system" fn c(_: *const c_void, _: NL_NETWORK_CONNECTIVITY_HINT) {
            CALLS[2].fetch_add(1, Relaxed);
        }
        let list = unsafe { adapters() };
        println!("{list:?}\n{:?}", net::status(&list, reach()));
        let mut h = [HANDLE::default(); 3];
        unsafe {
            assert!(NotifyIpInterfaceChange(AF_UNSPEC, Some(a), None, false, &mut h[0]).is_ok());
            assert!(NotifyRouteChange2(AF_UNSPEC, Some(b), std::ptr::null(), false, &mut h[1]).is_ok());
            assert!(NotifyNetworkConnectivityHintChange(Some(c), None, false, &mut h[2]).is_ok());
        }
        std::thread::sleep(std::time::Duration::from_secs(90));
        println!("calls in 90 s: interface, route, reach {CALLS:?}");
        for h in h {
            let _ = unsafe { CancelMibChangeNotify2(h) };
        }
        assert!(!list.is_empty());
    }
}
