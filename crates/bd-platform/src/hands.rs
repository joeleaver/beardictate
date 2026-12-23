//! What the user's hands did between two dictated pieces, as far as it says
//! where the cursor is: whether the next words go on the same line. Only
//! Windows can tell (`windows/hands.rs`); no other system lets a program see
//! keys meant for others.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// What the user did since it was last asked ([`HandsProbe::since`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hands {
    /// Moved the cursor to another place or line, as far as anyone can see:
    /// pressed Enter, an arrow, Home, End, Page Up or Page Down, or clicked.
    Moved,
    /// None of those, nor anything in [`Hands::Unknown`].
    Still,
    /// Pressed Tab or clicked in this program's own window (the bear's menu),
    /// which may move it or not; or this system can't tell.
    Unknown,
}

/// The process of a window of ours that isn't in this one (the bear's), or 0.
static OTHER: AtomicU32 = AtomicU32::new(0);
/// Something was clicked in one of our windows, or our tray icon's menu.
static CLICKED_OURS: AtomicBool = AtomicBool::new(false);

/// Tells [`HandsProbe`] of another process of ours with a window, so that a
/// click on it isn't taken for one in the user's document.
pub fn our_window(pid: u32) {
    OTHER.store(pid, Ordering::Relaxed);
}

/// Tells [`HandsProbe`] that the user just clicked something of ours: the
/// menu it was on may be gone by the time it's asked.
pub fn clicked_ours() {
    CLICKED_OURS.store(true, Ordering::Relaxed);
}

/// Whether the clicks since this was last asked may have been on something
/// of ours, the pointer now being over a window of process `under`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn on_ours(under: u32) -> bool {
    let told = CLICKED_OURS.swap(false, Ordering::Relaxed);
    told || (under != 0 && (under == std::process::id() || under == OTHER.load(Ordering::Relaxed)))
}

pub(crate) const VK_LBUTTON: u16 = 0x01;
/// Page Up, Page Down, End, Home and the arrows are in a row.
const VK_PRIOR: u16 = 0x21;
const VK_DOWN: u16 = 0x28;

/// Whether `vk` is a key [`read`] asks about.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn watched(vk: u16) -> bool {
    moves(vk) || vk == VK_LBUTTON || vk == crate::win_keys::VK_TAB
}

fn moves(vk: u16) -> bool {
    vk == crate::win_keys::VK_RETURN || (VK_PRIOR..=VK_DOWN).contains(&vk)
}

/// What the keys say. `pressed` answers whether a key was pressed since it
/// was last asked about, and is asked about every one, so none is left over.
/// `on_ours`: whether a click may have been in this program's own windows.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn read(mut pressed: impl FnMut(u16) -> bool, on_ours: bool) -> Hands {
    let down: Vec<u16> = (VK_LBUTTON..=VK_DOWN).filter(|&vk| watched(vk) && pressed(vk)).collect();
    if down.iter().any(|&vk| moves(vk)) || (down.contains(&VK_LBUTTON) && !on_ours) {
        Hands::Moved
    } else if down.is_empty() {
        Hands::Still
    } else {
        Hands::Unknown
    }
}

/// Two readings, one after the other, as one.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn both(a: Hands, b: Hands) -> Hands {
    match (a, b) {
        (Hands::Moved, _) | (_, Hands::Moved) => Hands::Moved,
        (Hands::Still, Hands::Still) => Hands::Still,
        _ => Hands::Unknown,
    }
}

/// Asks what the user did by hand, from any thread. What this program types
/// itself doesn't count.
#[derive(Debug, Default)]
pub struct HandsProbe(());

impl HandsProbe {
    pub fn new() -> Self {
        Self::default()
    }

    /// What they did since this was last asked.
    pub fn since(&mut self) -> Hands {
        #[cfg(windows)]
        return crate::windows::hands_since();
        #[cfg(not(windows))]
        Hands::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win_keys::{VK_BACK, VK_CONTROL, VK_RETURN, VK_TAB};

    #[test]
    fn a_key_that_moves_the_cursor_counts_and_typing_doesnt() {
        let after = |keys: &[u16]| read(|vk| keys.contains(&vk), false);
        assert_eq!(after(&[]), Hands::Still);
        assert_eq!(after(&[VK_BACK, VK_CONTROL, 0x20, 0x41]), Hands::Still);
        for vk in [VK_RETURN, 0x21, 0x23, 0x24, 0x26, 0x28] {
            assert_eq!(after(&[vk]), Hands::Moved, "{vk:#x}");
        }
        assert_eq!(after(&[VK_TAB]), Hands::Unknown);
        assert_eq!(after(&[VK_TAB, VK_RETURN]), Hands::Moved);
    }

    #[test]
    fn a_click_moves_it_but_not_on_the_bear() {
        let clicked = |keys: &[u16], on_ours| read(|vk| keys.contains(&vk), on_ours);
        assert_eq!(clicked(&[VK_LBUTTON], false), Hands::Moved);
        assert_eq!(clicked(&[VK_LBUTTON], true), Hands::Unknown);
        assert_eq!(clicked(&[VK_LBUTTON, VK_RETURN], true), Hands::Moved);
    }

    #[test]
    fn ours_is_this_process_the_bears_or_what_we_are_told_of() {
        assert!(!on_ours(0), "no window there");
        assert!(on_ours(std::process::id()));
        let (bear, other) = (std::process::id() + 1, std::process::id() + 2);
        assert!(!on_ours(bear));
        our_window(bear);
        assert!(on_ours(bear) && !on_ours(other));
        // Picked from a menu that's gone since: once.
        clicked_ours();
        assert!(on_ours(other));
        assert!(!on_ours(other));
    }

    #[test]
    fn every_key_is_asked_about_each_time() {
        let mut asked = Vec::new();
        read(
            |vk| {
                asked.push(vk);
                true
            },
            true,
        );
        assert_eq!(asked, [0x01, 0x09, 0x0D, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28]);
    }

    #[test]
    fn an_earlier_reading_isnt_forgotten() {
        assert_eq!(both(Hands::Moved, Hands::Still), Hands::Moved);
        assert_eq!(both(Hands::Unknown, Hands::Still), Hands::Unknown);
        assert_eq!(both(Hands::Still, Hands::Still), Hands::Still);
    }
}
