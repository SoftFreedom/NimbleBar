//! What screen readers and other programs that work the screen for someone
//! are told (UI Automation): the bar, the bars on other monitors, the
//! panels, the Start menu and the settings window, each a list of parts
//! (`crate::parts`) under one root.
//!
//! Nothing here is made until Windows asks a window for it (`WM_GETOBJECT`),
//! and `uiautomationcore.dll` is loaded at that moment (`build.rs`). An
//! element holds only its part's id and the part as it last was; every
//! question is answered from the window as it is now. The calls come through
//! the message loop, so one can arrive while the app is busy further up the
//! stack (a menu, a message sent to another program): it's then answered
//! from that last copy, or refused, and never waits. What an element is told
//! to do is posted, so the caller doesn't wait for a menu or a window.

#![allow(non_upper_case_globals)] // Windows' own names, in patterns.

use super::keys::{self, Place, To};
use super::util::*;
use super::{settings, start, APP};
use crate::parts::{self, Id, Part, Role, Value};
use std::cell::{Cell, RefCell};
use windows::core::{implement, Error, IUnknown, IUnknownImpl, Result, BOOL, BSTR, HRESULT, PCWSTR};
use windows::Win32::Foundation::{E_INVALIDARG, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;

/// Which of NimbleBar's windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Win {
    Bar,
    /// A bar on another monitor.
    Other,
    Panel,
    Start,
    Settings,
}

/// What an element is asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Press,
    /// A slider, in its own numbers.
    Set(f64),
    Open(bool),
    Focus,
}

thread_local! {
    /// Something has asked. Until then nothing here does anything.
    static ASKED: Cell<bool> = const { Cell::new(false) };
    /// A look at the focus is on its way.
    static LOOKING: Cell<bool> = const { Cell::new(false) };
    /// The part last told of, and its window.
    static TOLD: RefCell<Option<(isize, Part)>> = const { RefCell::new(None) };
}

pub fn asked() -> bool {
    ASKED.with(Cell::get)
}

fn gone() -> Error {
    HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32).into()
}

fn busy() -> Error {
    HRESULT(UIA_E_TIMEOUT as i32).into()
}

fn nothing<T>() -> Result<T> {
    Err(Error::empty())
}

/// Look at the app, unless it's in use further up the stack.
fn look<R>(f: impl FnOnce(&super::app::App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow().ok().and_then(|a| a.as_ref().map(f)))
}

impl Win {
    /// The window's parts now. None while it can't be looked at.
    fn parts(self, h: HWND) -> Option<Vec<Part>> {
        fn just<T>(v: Vec<(T, Part)>) -> Vec<Part> {
            v.into_iter().map(|(_, p)| p).collect()
        }
        match self {
            Win::Bar => look(|a| just(a.bar_parts())),
            Win::Other => look(|a| a.sec_mon_of(h).map(|m| just(a.sec_parts(m))).unwrap_or_default()),
            Win::Panel => look(|a| just(a.panel_parts())),
            Win::Start => start::parts(),
            Win::Settings => settings::parts(),
        }
    }

    fn name(self) -> String {
        match self {
            Win::Bar | Win::Other => "NimbleBar".into(),
            Win::Panel => {
                look(|a| a.flyout.panel().map(super::flyout::parts::title)).flatten().unwrap_or("NimbleBar").into()
            }
            Win::Start => t!("Start").into(),
            Win::Settings => t!("NimbleBar settings").into(),
        }
    }

    fn act(self, h: HWND, id: Id, act: Act) {
        super::tasks::sent_to_front();
        match self {
            Win::Bar => bar_act(h, id, act),
            Win::Panel => panel_act(h, id, act),
            Win::Other => other_act(h, id, act),
            Win::Start => start::act(id, act),
            Win::Settings => settings::work(id, act),
        }
    }
}

/// `WM_GETOBJECT`, answered if it's UI Automation that asks.
pub fn object(win: Win, h: HWND, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    if lp.0 as i32 != UiaRootObjectId {
        return None;
    }
    ASKED.with(|a| a.set(true));
    drawn();
    let root: IRawElementProviderSimple = Root { win, h }.into();
    Some(unsafe { UiaReturnRawElementProvider(h, wp, lp, &root) })
}

/// The window is going: what was given out for it is let go.
pub fn closed(h: HWND) {
    if asked() {
        unsafe { UiaReturnRawElementProvider(h, WPARAM(0), LPARAM(0), None) };
    }
}

// ----------------------------------------------------------------- telling

/// The part with the keyboard, in whichever window has it.
fn focus() -> Option<(Win, HWND, Part)> {
    let win = |place| match place {
        Place::Bar(_) => Win::Bar,
        Place::Other(_) => Win::Other,
        Place::Panel(_) => Win::Panel,
    };
    let on_bar = look(|a| a.keys_part().map(|(h, place, p)| (win(place), h, p))).flatten();
    on_bar
        .or_else(|| start::focused().map(|(h, p)| (Win::Start, h, p)))
        .or_else(|| settings::focused().map(|(h, p)| (Win::Settings, h, p)))
}

/// The bar or a panel was drawn: what the keyboard is on may say something
/// else now.
pub fn changed(a: &super::app::App) {
    if a.keys.on {
        drawn();
    }
}

/// The same for the other windows. Looks once the caller is done.
pub fn drawn() {
    if asked() && !LOOKING.with(|l| l.replace(true)) {
        post_box::<Box<dyn FnOnce() + Send>>(
            WM_APP_RUN,
            Box::new(|| {
                LOOKING.with(|l| l.set(false));
                tell();
            }),
        );
    }
}

/// Tell whoever listens where the keyboard is, or what changed there. The
/// app must not be borrowed.
pub fn tell() {
    if !asked() {
        return;
    }
    settings::name_edits();
    let now = focus();
    let before = TOLD.with(|t| t.replace(now.as_ref().map(|(_, h, p)| (hval(*h), p.clone()))));
    let Some((win, h, p)) = now else { return };
    if !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    let el: IRawElementProviderSimple = El::new(win, h, p.clone()).into();
    let tell = |id: UIA_PROPERTY_ID, old: VARIANT, new: VARIANT| unsafe {
        let _ = UiaRaiseAutomationPropertyChangedEvent(&el, id, &old, &new);
    };
    match before {
        Some((w, old)) if w == hval(h) && old.id == p.id => {
            if old.name != p.name {
                tell(UIA_NamePropertyId, text(&old.name), text(&p.name));
            }
            match (&old.value, &p.value) {
                (Value::On(a), Value::On(b)) if a != b => {
                    tell(UIA_ToggleToggleStatePropertyId, (*a as i32).into(), (*b as i32).into())
                }
                (Value::Range { now: a, text: s, .. }, Value::Range { now: b, text: t, .. }) if a != b || s != t => {
                    tell(UIA_RangeValueValuePropertyId, (*a).into(), (*b).into());
                    if worded(&p.value).is_some() {
                        tell(UIA_ValueValuePropertyId, text(s), text(t));
                    }
                }
                _ => {}
            }
            if let (Some(a), Some(b)) = (old.expanded, p.expanded) {
                if a != b {
                    tell(UIA_ExpandCollapseExpandCollapseStatePropertyId, (a as i32).into(), (b as i32).into());
                }
            }
            if let (Some(a), Some(b)) = (old.chosen, p.chosen) {
                if a != b {
                    tell(UIA_SelectionItemIsSelectedPropertyId, a.into(), b.into());
                }
            }
        }
        _ => unsafe {
            let _ = UiaRaiseAutomationEvent(&el, UIA_AutomationFocusChangedEventId);
        },
    }
}

/// Have a screen reader say `s` about the part with the keyboard: something
/// was done to it that its name and state don't tell.
pub fn say(s: &str) {
    if !asked() {
        return;
    }
    let Some((win, h, p)) = focus() else { return };
    if !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    let el: IRawElementProviderSimple = El::new(win, h, p).into();
    unsafe {
        let _ = UiaRaiseNotificationEvent(
            &el,
            NotificationKind_ActionCompleted,
            NotificationProcessing_ImportantMostRecent,
            &BSTR::from(s),
            &BSTR::from("NimbleBar.Moved"),
        );
    }
}

fn text(s: &str) -> VARIANT {
    VARIANT::from(BSTR::from(s))
}

/// A slider's value in words, where they aren't just its percent.
fn worded(v: &Value) -> Option<&str> {
    match v {
        Value::Range { now, text, .. } if *text != format!("{now}%") => Some(text),
        _ => None,
    }
}

// ------------------------------------------------------------------- doing

/// A part of the bar. What opens a panel first gives the bar the keyboard,
/// since the panel would otherwise close at the pointer's next move.
fn bar_act(h: HWND, id: Id, act: Act) {
    let find = || super::with_app(|a| a.bar_parts().into_iter().find(|(_, p)| p.id == id)).flatten();
    let Some((kind, part)) = find() else { return };
    use super::app::Kind::*;
    let opens = act == Act::Open(true)
        || act == Act::Press
            && matches!(kind, Clock | QuickSettings | TrayChevron | TrayGroup(_) | More | Wifi | Bluetooth);
    if act == Act::Focus || opens {
        keys::enter(To::Part(id));
        if act == Act::Focus || super::with_app(|a| a.keys.on) != Some(true) {
            return;
        }
    }
    let out = super::with_app(|a| {
        let out = match act {
            Act::Press => a.bar_press(kind, &part),
            Act::Set(v) => {
                a.bar_set(kind, v / 100.0);
                keys::Out::Done
            }
            Act::Open(true) => {
                a.bar_open(kind);
                keys::Out::Done
            }
            _ => {
                a.close_panel();
                keys::Out::Done
            }
        };
        a.keys_follow();
        out
    });
    if let Some(out) = out {
        keys::finish(h, out);
    }
}

/// The same for a bar on another monitor.
fn other_act(h: HWND, id: Id, act: Act) {
    use super::secondary::SKind;
    let find = || {
        super::with_app(|a| {
            let mon = a.sec_mon_of(h)?;
            a.sec_parts(mon).into_iter().find(|(_, p)| p.id == id).map(|(kind, _)| (mon, kind))
        })
    };
    let Some((mon, kind)) = find().flatten() else { return };
    if act == Act::Focus || kind == SKind::More && act != Act::Open(false) {
        keys::enter(To::Other(mon, id));
        if act == Act::Focus || super::with_app(|a| a.keys.on) != Some(true) {
            return;
        }
    }
    let out = super::with_app(|a| {
        let out = match act {
            // Coming to the bar has closed any panel.
            Act::Press | Act::Open(true) => a.other_press(mon, kind),
            _ => {
                a.close_panel();
                keys::Out::Done
            }
        };
        a.keys_follow();
        out
    });
    if let Some(out) = out {
        keys::finish(h, out);
    }
}

fn panel_act(h: HWND, id: Id, act: Act) {
    use super::flyout::parts::Work;
    let front = hval(unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() });
    let out = super::with_app(|a| {
        let (work, part) = a.panel_parts().into_iter().find(|(_, p)| p.id == id)?;
        let out = match (act, work) {
            (Act::Focus, _) => {
                if a.keys_start_panel(front) {
                    a.keys_to_panel(id);
                }
                return Some(keys::Out::Done);
            }
            (Act::Set(v), _) => {
                a.panel_set(work, v / 100.0);
                keys::Out::Done
            }
            (Act::Open(true), Work::App(n, _)) => {
                a.more_reached(n);
                keys::Out::Done
            }
            // The rest open and close with a press.
            (Act::Open(want), _) if part.expanded == Some(want) => keys::Out::Done,
            _ => a.panel_press(work, &part),
        };
        a.keys_follow();
        Some(out)
    });
    if let Some(Some(out)) = out {
        keys::finish(h, out);
    }
}

// --------------------------------------------------------------- the window

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root {
    win: Win,
    h: HWND,
}

const OPTIONS: ProviderOptions =
    ProviderOptions(ProviderOptions_ServerSideProvider.0 | ProviderOptions_UseComThreading.0);

fn origin(h: HWND) -> POINT {
    let mut p = POINT::default();
    let _ = unsafe { ClientToScreen(h, &mut p) };
    p
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(OPTIONS)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        nothing()
    }
    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        Ok(match id {
            UIA_NamePropertyId => text(&self.win.name()),
            // The rest have what Windows says of their window.
            UIA_ControlTypePropertyId if matches!(self.win, Win::Bar | Win::Other) => UIA_ToolBarControlTypeId.0.into(),
            UIA_ControlTypePropertyId if self.win == Win::Panel => UIA_PaneControlTypeId.0.into(),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.h) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let mut parts = match to {
            NavigateDirection_FirstChild | NavigateDirection_LastChild => self.win.parts(self.h).ok_or_else(busy)?,
            _ => return nothing(),
        };
        if parts.is_empty() {
            return nothing();
        }
        let at = if to == NavigateDirection_FirstChild { 0 } else { parts.len() - 1 };
        Ok(El::new(self.win, self.h, parts.swap_remove(at)).into())
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        // The window's.
        Ok(UiaRect::default())
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.to_interface())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let o = origin(self.h);
        let (x, y) = (x as i32 - o.x, y as i32 - o.y);
        let mut parts = self.win.parts(self.h).ok_or_else(busy)?;
        // The last one: a close button comes after the window it's on.
        match parts
            .iter()
            .rposition(|p| (p.rect.left..p.rect.right).contains(&x) && (p.rect.top..p.rect.bottom).contains(&y))
        {
            Some(i) => Ok(El::new(self.win, self.h, parts.swap_remove(i)).into()),
            None => nothing(),
        }
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        match focus() {
            Some((win, h, p)) if h == self.h => Ok(El::new(win, h, p).into()),
            _ => nothing(),
        }
    }
}

// ---------------------------------------------------------------- the parts

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    IRangeValueProvider,
    IValueProvider,
    IExpandCollapseProvider,
    ISelectionItemProvider
)]
struct El {
    win: Win,
    h: HWND,
    id: Id,
    last: RefCell<Part>,
}

impl El {
    fn new(win: Win, h: HWND, part: Part) -> El {
        El { win, h, id: part.id, last: RefCell::new(part) }
    }

    /// The part now, or as it last was while the app is busy.
    fn part(&self) -> Result<Part> {
        if let Some(mut parts) = self.win.parts(self.h) {
            let i = parts::find(&parts, self.id).ok_or_else(gone)?;
            *self.last.borrow_mut() = parts.swap_remove(i);
        }
        Ok(self.last.borrow().clone())
    }

    fn act(&self, act: Act) -> Result<()> {
        let part = self.part()?;
        if part.off && act != Act::Focus {
            return Err(HRESULT(UIA_E_ELEMENTNOTENABLED as i32).into());
        }
        let (win, h, id) = (self.win, hval(self.h), self.id);
        post_box::<Box<dyn FnOnce() + Send>>(WM_APP_RUN, Box::new(move || win.act(hwnd(h), id, act)));
        Ok(())
    }

    fn range(&self) -> Result<(f64, f64, f64, f64)> {
        match self.part()?.value {
            Value::Range { min, max, now, step, .. } => Ok((min, max, now, step)),
            _ => Err(gone()),
        }
    }
}

fn has(p: &Part, pattern: UIA_PATTERN_ID) -> bool {
    match pattern {
        // A switch is pressed by its own pattern.
        UIA_InvokePatternId => {
            matches!(p.role, Role::Button | Role::Row | Role::Edit) && !matches!(p.value, Value::On(_))
        }
        UIA_TogglePatternId => matches!(p.value, Value::On(_)),
        UIA_RangeValuePatternId => matches!(p.value, Value::Range { .. }),
        UIA_ValuePatternId => worded(&p.value).is_some(),
        UIA_ExpandCollapsePatternId => p.expanded.is_some(),
        UIA_SelectionItemPatternId => p.chosen.is_some(),
        _ => false,
    }
}

impl IRawElementProviderSimple_Impl for El_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(OPTIONS)
    }

    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        if has(&self.part()?, id) {
            Ok(self.to_interface())
        } else {
            nothing()
        }
    }

    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let p = self.part()?;
        let place = |second: bool| {
            let parts = self.win.parts(self.h).unwrap_or_default();
            let at = parts::find(&parts, self.id).and_then(|i| parts::place(&parts, i));
            at.map_or_else(VARIANT::default, |(n, of)| if second { of } else { n }.into())
        };
        Ok(match id {
            UIA_NamePropertyId => text(&p.name),
            UIA_ControlTypePropertyId => kind(&p).0.into(),
            UIA_AutomationIdPropertyId => text(&self.id.to_string()),
            UIA_IsEnabledPropertyId => (!p.off).into(),
            UIA_IsKeyboardFocusablePropertyId => (!(self.win == Win::Settings && p.role == Role::Text)).into(),
            UIA_HasKeyboardFocusPropertyId => focus().is_some_and(|(_, h, f)| h == self.h && f.id == self.id).into(),
            UIA_IsPasswordPropertyId => (p.role == Role::Password).into(),
            UIA_IsOffscreenPropertyId => (!unsafe { IsWindowVisible(self.h) }.as_bool()
                || self.win == Win::Settings && !settings::in_view(p.rect))
            .into(),
            UIA_PositionInSetPropertyId => place(false),
            UIA_SizeOfSetPropertyId => place(true),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}

fn kind(p: &Part) -> UIA_CONTROLTYPE_ID {
    match p.role {
        Role::Button => UIA_ButtonControlTypeId,
        Role::Slider => UIA_SliderControlTypeId,
        Role::Text => UIA_TextControlTypeId,
        Role::Password | Role::Edit => UIA_EditControlTypeId,
        Role::Radio => UIA_RadioButtonControlTypeId,
        Role::Tab => UIA_TabItemControlTypeId,
        Role::Row => UIA_ListItemControlTypeId,
        Role::Separator => UIA_SeparatorControlTypeId,
    }
}

impl IRawElementProviderFragment_Impl for El_Impl {
    fn Navigate(&self, to: NavigateDirection) -> Result<IRawElementProviderFragment> {
        if to == NavigateDirection_Parent {
            return Ok(Root { win: self.win, h: self.h }.into());
        }
        if to != NavigateDirection_NextSibling && to != NavigateDirection_PreviousSibling {
            return nothing();
        }
        let mut parts = self.win.parts(self.h).ok_or_else(busy)?;
        let i = parts::find(&parts, self.id).ok_or_else(gone)?;
        let at = if to == NavigateDirection_NextSibling { i + 1 } else { i.wrapping_sub(1) };
        if at >= parts.len() {
            return nothing();
        }
        Ok(El::new(self.win, self.h, parts.swap_remove(at)).into())
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let ids = [UiaAppendRuntimeId as i32, self.id as i32];
        unsafe {
            let a = SafeArrayCreateVector(VT_I4, 0, 2);
            for (i, v) in ids.iter().enumerate() {
                SafeArrayPutElement(a, &(i as i32), v as *const i32 as *const _)?;
            }
            Ok(a)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let r = self.part()?.rect;
        let o = origin(self.h);
        Ok(UiaRect {
            left: (r.left + o.x) as f64,
            top: (r.top + o.y) as f64,
            width: r.width() as f64,
            height: r.height() as f64,
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        self.act(Act::Focus)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { win: self.win, h: self.h }.into())
    }
}

impl IInvokeProvider_Impl for El_Impl {
    fn Invoke(&self) -> Result<()> {
        self.act(Act::Press)
    }
}

impl IToggleProvider_Impl for El_Impl {
    fn Toggle(&self) -> Result<()> {
        self.act(Act::Press)
    }
    fn ToggleState(&self) -> Result<ToggleState> {
        Ok(if self.part()?.value == Value::On(true) { ToggleState_On } else { ToggleState_Off })
    }
}

impl IRangeValueProvider_Impl for El_Impl {
    fn SetValue(&self, v: f64) -> Result<()> {
        let (min, max, ..) = self.range()?;
        if !(min..=max).contains(&v) {
            return Err(E_INVALIDARG.into());
        }
        self.act(Act::Set(v))
    }
    fn Value(&self) -> Result<f64> {
        Ok(self.range()?.2)
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(self.part()?.off.into())
    }
    fn Maximum(&self) -> Result<f64> {
        Ok(self.range()?.1)
    }
    fn Minimum(&self) -> Result<f64> {
        Ok(self.range()?.0)
    }
    fn LargeChange(&self) -> Result<f64> {
        let (min, max, ..) = self.range()?;
        Ok((max - min) / 10.0)
    }
    fn SmallChange(&self) -> Result<f64> {
        Ok(self.range()?.3)
    }
}

impl IValueProvider_Impl for El_Impl {
    fn SetValue(&self, _: &PCWSTR) -> Result<()> {
        // Set as a number, by the range.
        Err(HRESULT(UIA_E_NOTSUPPORTED as i32).into())
    }
    fn Value(&self) -> Result<BSTR> {
        Ok(BSTR::from(worded(&self.part()?.value).unwrap_or_default()))
    }
    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(self.part()?.off.into())
    }
}

impl IExpandCollapseProvider_Impl for El_Impl {
    fn Expand(&self) -> Result<()> {
        self.act(Act::Open(true))
    }
    fn Collapse(&self) -> Result<()> {
        self.act(Act::Open(false))
    }
    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        Ok(if self.part()?.expanded == Some(true) {
            ExpandCollapseState_Expanded
        } else {
            ExpandCollapseState_Collapsed
        })
    }
}

impl ISelectionItemProvider_Impl for El_Impl {
    fn Select(&self) -> Result<()> {
        // A network or a device already in use would be let go by a press.
        if self.part()?.chosen == Some(true) {
            Ok(())
        } else {
            self.act(Act::Press)
        }
    }
    fn AddToSelection(&self) -> Result<()> {
        ISelectionItemProvider_Impl::Select(self)
    }
    fn RemoveFromSelection(&self) -> Result<()> {
        Err(HRESULT(UIA_E_INVALIDOPERATION as i32).into())
    }
    fn IsSelected(&self) -> Result<BOOL> {
        Ok((self.part()?.chosen == Some(true)).into())
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}
