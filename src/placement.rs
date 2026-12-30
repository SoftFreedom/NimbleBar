//! Where the bar's blocks go: each block can be put at
//! either edge or beside another block, relative rather than at a measured
//! spot, so blocks never overlap and the bar keeps its shape as things come
//! and go.
//!
//! The bar has three zones: the left edge (laid out from the left), the
//! middle (centred on the apps), and the right edge (laid out towards the
//! right, Show Desktop always last). A block's place moves it into the zone
//! of the block it's beside.
//!
//! In `nimblebar.ini`, under `[general]`: `place_<block> = left_edge |
//! right_edge | left_of:<block> | right_of:<block>`; no line is the default.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Block {
    Start,
    /// Smart home buttons and the main light's sliders.
    Smart,
    TaskView,
    Apps,
    /// Live icons shown on the bar on their own (`bar=1`).
    Live,
    Tray,
    /// Batteries, Wi-Fi, Bluetooth, sound and the rest by the clock.
    System,
    Clock,
    Notifications,
    /// Previous, play and next: a part of its own.
    Media,
}

impl Block {
    pub const ALL: [Block; 10] = [
        Block::Start,
        Block::Smart,
        Block::TaskView,
        Block::Apps,
        Block::Live,
        Block::Tray,
        Block::Media,
        Block::System,
        Block::Clock,
        Block::Notifications,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Block::Start => "start",
            Block::Smart => "smart",
            Block::TaskView => "taskview",
            Block::Apps => "apps",
            Block::Live => "live",
            Block::Tray => "tray",
            Block::System => "system",
            Block::Clock => "clock",
            Block::Notifications => "notifications",
            Block::Media => "media",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Block::Start => t!("Start"),
            Block::Smart => t!("Smart home"),
            Block::TaskView => t!("Task View"),
            Block::Apps => t!("Apps"),
            Block::Live => t!("Live icons"),
            Block::Tray => t!("Tray icons"),
            Block::System => t!("System control"),
            Block::Clock => t!("Clock"),
            Block::Notifications => t!("Notifications"),
            Block::Media => t!("Media controls"),
        }
    }

    pub fn parse(s: &str) -> Option<Block> {
        Block::ALL.into_iter().find(|b| b.key().eq_ignore_ascii_case(s.trim()))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Default,
    LeftEdge,
    RightEdge,
    LeftOf(Block),
    RightOf(Block),
}

impl Place {
    pub fn parse(s: &str) -> Option<Place> {
        let s = s.trim().to_ascii_lowercase();
        match s.as_str() {
            "" | "default" => Some(Place::Default),
            "left_edge" => Some(Place::LeftEdge),
            "right_edge" => Some(Place::RightEdge),
            _ => {
                if let Some(b) = s.strip_prefix("left_of:") {
                    Block::parse(b).map(Place::LeftOf)
                } else if let Some(b) = s.strip_prefix("right_of:") {
                    Block::parse(b).map(Place::RightOf)
                } else {
                    None
                }
            }
        }
    }

    pub fn key(self) -> String {
        match self {
            Place::Default => "default".into(),
            Place::LeftEdge => "left_edge".into(),
            Place::RightEdge => "right_edge".into(),
            Place::LeftOf(b) => format!("left_of:{}", b.key()),
            Place::RightOf(b) => format!("right_of:{}", b.key()),
        }
    }

    pub fn label(self) -> String {
        match self {
            Place::Default => t!("Where it starts").into(),
            Place::LeftEdge => t!("Left edge").into(),
            Place::RightEdge => t!("Right edge").into(),
            Place::LeftOf(b) => tf!("Left of {name}", name = b.name()),
            Place::RightOf(b) => tf!("Right of {name}", name = b.name()),
        }
    }
}

/// The zones, each in order from left to right: left edge, middle, right edge.
pub type Zones = [Vec<Block>; 3];

/// Where everything starts: Start at the left edge or before the apps,
/// smart home left of Task View, live icons left of the tray, then the
/// system icons, the clock and notifications.
pub fn defaults(start_left: bool) -> Zones {
    let mut left = Vec::new();
    let mut middle = Vec::new();
    // Live icons, smart home, Start, Task View and the apps together; a
    // space; then the tray, media, system control, the clock and
    // notifications. Live icons come first, away from
    // the apps they'd look like.
    middle.extend([Block::Live, Block::Smart]);
    if start_left {
        left.push(Block::Start);
    } else {
        middle.push(Block::Start);
    }
    middle.extend([Block::TaskView, Block::Apps]);
    [left, middle, vec![Block::Tray, Block::Media, Block::System, Block::Clock, Block::Notifications]]
}

fn find(z: &Zones, b: Block) -> Option<(usize, usize)> {
    z.iter().enumerate().find_map(|(zi, v)| v.iter().position(|x| *x == b).map(|i| (zi, i)))
}

/// Every block in its zone, with the user's places applied in `Block::ALL`
/// order. A place beside itself, or beside a block that isn't there, is
/// left out.
pub fn arrange(places: &[(Block, Place)], start_left: bool) -> Zones {
    let mut z = defaults(start_left);
    for b in Block::ALL {
        let Some(&(_, p)) = places.iter().find(|(x, _)| *x == b) else { continue };
        let anchor = match p {
            Place::LeftOf(a) | Place::RightOf(a) => Some(a),
            _ => None,
        };
        if p == Place::Default || anchor == Some(b) {
            continue;
        }
        let Some((zi, i)) = find(&z, b) else { continue };
        z[zi].remove(i);
        match p {
            Place::LeftEdge => z[0].insert(0, b),
            Place::RightEdge => z[2].push(b),
            Place::LeftOf(a) | Place::RightOf(a) => match find(&z, a) {
                Some((az, ai)) => z[az].insert(if matches!(p, Place::LeftOf(_)) { ai } else { ai + 1 }, b),
                None => z[zi].insert(i, b),
            },
            Place::Default => {}
        }
    }
    z
}

/// The places that put `b` in `zone` (0 left, 1 middle, 2 right) at
/// `index` among the other blocks there: a part dragged in the settings
/// window's picture of the bar. Tries leaving it where it starts,
/// then beside the block on either side, then an edge, and keeps the first
/// that `arrange` lays out exactly as dropped; failing that, the first that
/// keeps the order across the bar. Unchanged when none does.
pub fn drop_at(
    places: &[(Block, Place)],
    start_left: bool,
    b: Block,
    zone: usize,
    index: usize,
) -> Vec<(Block, Place)> {
    let mut want = arrange(places, start_left);
    for v in want.iter_mut() {
        v.retain(|x| *x != b);
    }
    let zone = zone.min(2);
    let index = index.min(want[zone].len());
    want[zone].insert(index, b);
    let others: Vec<(Block, Place)> = places.iter().filter(|(x, _)| *x != b).copied().collect();
    let mut cands = vec![Place::Default];
    if let Some(&a) = index.checked_sub(1).and_then(|i| want[zone].get(i)) {
        cands.push(Place::RightOf(a));
    }
    if let Some(&a) = want[zone].get(index + 1) {
        cands.push(Place::LeftOf(a));
    }
    if zone == 0 && index == 0 {
        cands.push(Place::LeftEdge);
    }
    if zone == 2 && index + 1 == want[2].len() {
        cands.push(Place::RightEdge);
    }
    let with = |p: Place| {
        let mut v = others.clone();
        if p != Place::Default {
            v.push((b, p));
        }
        v
    };
    let flat = |z: &Zones| z.iter().flatten().copied().collect::<Vec<_>>();
    if let Some(v) = cands.iter().map(|p| with(*p)).find(|v| arrange(v, start_left) == want) {
        return v;
    }
    if let Some(v) = cands.iter().map(|p| with(*p)).find(|v| flat(&arrange(v, start_left)) == flat(&want)) {
        return v;
    }
    places.to_vec()
}

/// The pieces of the System control part, in the order they can be set
/// to (`system_order`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SysItem {
    Batteries,
    Keyboard,
    Language,
    Camera,
    Mic,
    Airplane,
    NightLight,
    Focus,
    Quick,
    Wifi,
    Bluetooth,
    Outputs,
    VolumeSlider,
    Volume,
    PcBattery,
}

impl SysItem {
    /// The bar's order until set otherwise.
    pub const ALL: [SysItem; 15] = [
        SysItem::Batteries,
        SysItem::Keyboard,
        SysItem::Language,
        SysItem::Camera,
        SysItem::Mic,
        SysItem::Airplane,
        SysItem::NightLight,
        SysItem::Focus,
        SysItem::Quick,
        SysItem::Wifi,
        SysItem::Bluetooth,
        SysItem::Outputs,
        SysItem::VolumeSlider,
        SysItem::Volume,
        SysItem::PcBattery,
    ];

    pub fn key(self) -> &'static str {
        match self {
            SysItem::Batteries => "batteries",
            SysItem::Keyboard => "keyboard",
            SysItem::Language => "language",
            SysItem::Camera => "camera",
            SysItem::Mic => "microphone",
            SysItem::Airplane => "airplane",
            SysItem::NightLight => "night_light",
            SysItem::Focus => "focus",
            SysItem::Quick => "quick_settings",
            SysItem::Wifi => "wifi",
            SysItem::Bluetooth => "bluetooth",
            SysItem::Outputs => "outputs",
            SysItem::VolumeSlider => "volume_slider",
            SysItem::Volume => "volume",
            SysItem::PcBattery => "laptop_battery",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            SysItem::Batteries => t!("Device batteries (AirPods, mouse...)"),
            SysItem::Keyboard => t!("Touch keyboard"),
            SysItem::Language => t!("Keyboard language"),
            SysItem::Camera => t!("Camera in use"),
            SysItem::Mic => t!("Microphone in use"),
            SysItem::Airplane => t!("Airplane mode"),
            SysItem::NightLight => t!("Night light"),
            SysItem::Focus => t!("Do not disturb"),
            SysItem::Quick => t!("Quick settings"),
            SysItem::Wifi => t!("Network"),
            SysItem::Bluetooth => t!("Bluetooth"),
            SysItem::Outputs => t!("Output devices"),
            SysItem::VolumeSlider => t!("Volume slider"),
            SysItem::Volume => t!("Volume"),
            SysItem::PcBattery => t!("Laptop battery"),
        }
    }

    pub fn parse(s: &str) -> Option<SysItem> {
        SysItem::ALL.into_iter().find(|i| i.key().eq_ignore_ascii_case(s.trim()))
    }
}

/// Every piece, the saved ones first in their order, then any not saved
/// in the bar's own order.
pub fn sys_order(saved: &[SysItem]) -> Vec<SysItem> {
    let mut v: Vec<SysItem> = Vec::new();
    for i in saved.iter().chain(SysItem::ALL.iter()) {
        if !v.contains(i) {
            v.push(*i);
        }
    }
    v
}

/// `system_order`'s text, as the file has it.
pub fn sys_order_text(order: &[SysItem]) -> String {
    order.iter().map(|i| i.key()).collect::<Vec<_>>().join(", ")
}

/// Read `system_order`: names that aren't pieces are skipped.
pub fn parse_sys_order(s: &str) -> Vec<SysItem> {
    sys_order(&s.split(',').filter_map(SysItem::parse).collect::<Vec<_>>())
}

/// How wide each app button is when `apps` of them share `room` pixels:
/// `want`, or narrower so that they all fit, but never under `least` (the
/// icon with a little air). Past that, the last ones have no place.
pub fn app_width(want: i32, least: i32, apps: usize, room: i32) -> i32 {
    let want = want.max(1);
    if apps == 0 {
        return want;
    }
    (room.max(0) / apps as i32).clamp(least.clamp(1, want), want)
}

/// How app buttons are sized, in the bar's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppSize {
    /// The button's width and its icon's, as set.
    pub width: i32,
    pub icon: i32,
    /// The smallest an icon is made so that more buttons fit.
    pub least_icon: i32,
    /// The room kept around an icon while it can still be made smaller, and
    /// the least there is around the smallest.
    pub air: i32,
    pub least_air: i32,
}

/// The width of each app button and the size of its icon when `apps` of them
/// share `room`: as set if they fit. If not, first the room around the icons
/// goes, then the icons get smaller, and last the room around those.
pub fn app_fit(s: AppSize, apps: usize, room: i32) -> (i32, i32) {
    let least = s.icon.min(s.least_icon);
    let width = app_width(s.width, least + s.least_air, apps, room);
    if width >= s.width {
        return (width, s.icon);
    }
    // Buttons set tighter than that stay as tight, and no tighter.
    let air = s.air.min((s.width - s.icon).max(0));
    (width, (width - air).clamp(least, s.icon.max(least)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_buttons_narrow_until_they_fit() {
        // Room to spare: the width set.
        assert_eq!(app_width(44, 28, 5, 1000), 44);
        // Too many for that: narrower, and all of them fit.
        assert_eq!(app_width(44, 28, 30, 1000), 33);
        // Never under the icon, however little room there is.
        assert_eq!(app_width(44, 28, 60, 1000), 28);
        assert_eq!(app_width(44, 28, 3, -50), 28);
        // A width set under that is kept, and no apps is no division.
        assert_eq!(app_width(20, 28, 60, 100), 20);
        assert_eq!(app_width(44, 28, 0, 0), 44);
    }

    #[test]
    fn icons_shrink_once_the_room_around_them_is_gone() {
        let s = AppSize { width: 44, icon: 24, least_icon: 16, air: 8, least_air: 4 };
        assert_eq!(app_fit(s, 5, 1000), (44, 24));
        assert_eq!(app_fit(s, 30, 1000), (33, 24));
        // Fifty on a full HD screen, more or less.
        assert_eq!(app_fit(s, 50, 1400), (28, 20));
        assert_eq!(app_fit(s, 50, 1100), (22, 16));
        assert_eq!(app_fit(s, 50, 1000), (20, 16));
        // As small as it gets: the rest have no place.
        assert_eq!(app_fit(s, 90, 1000), (20, 16));
        assert_eq!(app_fit(s, 3, -50), (20, 16));
        // Set tight: the icon is as set until the buttons have to narrow.
        let tight = AppSize { width: 28, ..s };
        assert_eq!((app_fit(tight, 5, 1000), app_fit(tight, 40, 1000)), ((28, 24), (25, 21)));
        // An icon set smaller than the smallest, or wider than its button.
        assert_eq!(app_fit(AppSize { width: 28, icon: 40, ..s }, 40, 1000), (25, 25));
        assert_eq!(app_fit(AppSize { icon: 12, ..s }, 90, 1000), (16, 12));
        assert_eq!(app_fit(AppSize { width: 28, icon: 40, ..s }, 5, 1000), (28, 40));
    }

    #[test]
    fn system_order_reads_and_fills_in() {
        let o = parse_sys_order("volume, wifi, nonsense");
        assert_eq!(&o[..3], [SysItem::Volume, SysItem::Wifi, SysItem::Batteries]);
        assert_eq!(o.len(), SysItem::ALL.len());
        assert_eq!(parse_sys_order(&sys_order_text(&o)), o);
        assert_eq!(sys_order(&[]), SysItem::ALL);
    }

    #[test]
    fn dropping_a_part_places_it() {
        // Clock to the far left.
        let p = drop_at(&[], false, Block::Clock, 0, 0);
        assert_eq!(arrange(&p, false)[0], [Block::Clock]);
        // Live icons just after the apps.
        let p = drop_at(&[], false, Block::Live, 1, 4);
        assert_eq!(arrange(&p, false)[1], [Block::Smart, Block::Start, Block::TaskView, Block::Apps, Block::Live]);
        let p = drop_at(&[], false, Block::Live, 2, 0);
        assert_eq!(
            arrange(&p, false)[2],
            [Block::Live, Block::Tray, Block::Media, Block::System, Block::Clock, Block::Notifications]
        );
        // Tray between Wi-Fi and the clock.
        let p = drop_at(&[], false, Block::Tray, 2, 2);
        assert_eq!(
            arrange(&p, false)[2],
            [Block::Media, Block::System, Block::Tray, Block::Clock, Block::Notifications]
        );
        // Back where it starts: no entry left for it.
        let p = drop_at(&p, false, Block::Tray, 2, 0);
        assert!(p.iter().all(|(b, _)| *b != Block::Tray));
    }

    #[test]
    fn defaults_are_todays_bar() {
        let z = arrange(&[], false);
        assert!(z[0].is_empty());
        assert_eq!(z[1], [Block::Live, Block::Smart, Block::Start, Block::TaskView, Block::Apps]);
        assert_eq!(z[2], [Block::Tray, Block::Media, Block::System, Block::Clock, Block::Notifications]);
        assert_eq!(arrange(&[], true)[0], [Block::Start]);
    }

    #[test]
    fn places_move_blocks_beside_others_and_to_the_edges() {
        let z = arrange(
            &[
                (Block::Live, Place::RightOf(Block::Apps)),
                (Block::Smart, Place::LeftEdge),
                (Block::Clock, Place::LeftOf(Block::Tray)),
            ],
            false,
        );
        assert_eq!(z[0], [Block::Smart]);
        assert_eq!(z[1], [Block::Start, Block::TaskView, Block::Apps, Block::Live]);
        assert_eq!(z[2], [Block::Clock, Block::Tray, Block::Media, Block::System, Block::Notifications]);
        let z = arrange(&[(Block::Notifications, Place::RightEdge), (Block::Tray, Place::LeftOf(Block::Tray))], false);
        assert_eq!(z[2].last(), Some(&Block::Notifications));
        assert_eq!(z[2][0], Block::Tray);
    }

    #[test]
    fn places_read_and_write() {
        for p in
            [Place::LeftEdge, Place::RightEdge, Place::LeftOf(Block::Tray), Place::RightOf(Block::Apps), Place::Default]
        {
            assert_eq!(Place::parse(&p.key()), Some(p));
        }
        assert_eq!(Place::parse("left_of:nowhere"), None);
        assert_eq!(Place::parse("Left_Of:Clock"), Some(Place::LeftOf(Block::Clock)));
    }
}
