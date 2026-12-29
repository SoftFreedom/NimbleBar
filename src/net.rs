//! What the PC is online through, for the network button: a cable, Wi-Fi or
//! something else, and whether the internet answers. Pure: `win::net` reads
//! Windows' adapters and routes and hands them here.

/// What an adapter is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medium {
    Cable,
    Wifi,
    /// A mobile network's modem.
    Mobile,
    Other,
}

/// One adapter that is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Adapter {
    pub medium: Medium,
    /// A device in or on the PC, rather than a VPN's or a virtual machine's.
    pub hardware: bool,
    /// The cost of its way out to other networks, lower first; none when it
    /// has no way out.
    pub way_out: Option<u32>,
}

/// How far Windows says the PC gets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reach {
    Nothing,
    /// The network answers, the internet doesn't.
    Local,
    /// A page to sign in on comes first.
    SignIn,
    /// The internet, or Windows doesn't say otherwise.
    #[default]
    Internet,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// What the PC is connected through; none when it isn't.
    pub link: Option<Medium>,
    pub reach: Reach,
}

impl Status {
    /// The connection in a word or two.
    pub fn words(&self) -> &'static str {
        match (self.link, self.reach) {
            (None, _) => t!("Not connected"),
            (_, Reach::Internet) => t!("Connected"),
            (_, Reach::SignIn) => t!("Sign-in needed"),
            (_, Reach::Nothing | Reach::Local) => t!("No internet"),
        }
    }

    /// What it is connected through, by name.
    pub fn name(&self) -> &'static str {
        match self.link {
            Some(Medium::Cable) => t!("Wired network"),
            Some(Medium::Wifi) => t!("Wi-Fi"),
            Some(Medium::Mobile) => t!("Mobile network"),
            Some(Medium::Other) | None => t!("Network"),
        }
    }

    pub fn limited(&self) -> bool {
        self.link.is_some() && self.reach != Reach::Internet
    }
}

/// The adapter the PC is online through: the hardware one Windows sends
/// traffic out by. A VPN, or a virtual switch that has taken over the real
/// adapter's address, holds the way out itself: then it's whichever hardware
/// is connected beneath it, a cable before Wi-Fi.
pub fn status(adapters: &[Adapter], reach: Reach) -> Status {
    let hardware = || adapters.iter().filter(|a| a.hardware);
    let out = hardware().filter(|a| a.way_out.is_some()).min_by_key(|a| a.way_out);
    let beneath = || {
        let rank = |a: &&Adapter| match a.medium {
            Medium::Cable => 0,
            Medium::Wifi => 1,
            Medium::Mobile => 2,
            Medium::Other => 3,
        };
        hardware().min_by_key(rank)
    };
    let virtual_only = || adapters.iter().find(|a| a.way_out.is_some()).map(|_| Medium::Other);
    let link = out.or_else(beneath).map(|a| a.medium).or_else(virtual_only);
    Status { link, reach }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(medium: Medium, hardware: bool, way_out: Option<u32>) -> Adapter {
        Adapter { medium, hardware, way_out }
    }

    fn link(adapters: &[Adapter]) -> Option<Medium> {
        status(adapters, Reach::Internet).link
    }

    #[test]
    fn the_adapter_traffic_goes_out_by() {
        let (cable, wifi) = (a(Medium::Cable, true, Some(25)), a(Medium::Wifi, true, Some(45)));
        assert_eq!(link(&[wifi, cable]), Some(Medium::Cable));
        assert_eq!(link(&[wifi]), Some(Medium::Wifi));
        // A cable to a device that leads nowhere.
        assert_eq!(link(&[a(Medium::Cable, true, None), wifi]), Some(Medium::Wifi));
        // The user can rank Wi-Fi first in Windows.
        assert_eq!(link(&[a(Medium::Cable, true, Some(60)), wifi]), Some(Medium::Wifi));
        assert_eq!(link(&[]), None);
    }

    #[test]
    fn virtual_adapters_stand_for_the_hardware_under_them() {
        let vpn = a(Medium::Other, false, Some(5));
        assert_eq!(link(&[vpn, a(Medium::Wifi, true, Some(45))]), Some(Medium::Wifi));
        // A virtual switch over the real adapter, which keeps no address.
        let switch = a(Medium::Cable, false, Some(25));
        assert_eq!(link(&[switch, a(Medium::Cable, true, None)]), Some(Medium::Cable));
        assert_eq!(link(&[switch, a(Medium::Wifi, true, None)]), Some(Medium::Wifi));
        // Virtual machines' own networks, with nothing plugged in.
        assert_eq!(link(&[a(Medium::Cable, false, None)]), None);
        assert_eq!(link(&[vpn]), Some(Medium::Other));
    }

    #[test]
    fn words_for_each_state() {
        let s = |link, reach| Status { link, reach }.words();
        assert_eq!(s(Some(Medium::Cable), Reach::Internet), "Connected");
        assert_eq!(s(Some(Medium::Cable), Reach::Local), "No internet");
        assert_eq!(s(Some(Medium::Wifi), Reach::SignIn), "Sign-in needed");
        assert_eq!(s(None, Reach::Nothing), "Not connected");
        assert!(!Status::default().limited());
        assert!(Status { link: Some(Medium::Cable), reach: Reach::Nothing }.limited());
    }
}
