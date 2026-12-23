//! What the user pressed since last asked, from `GetAsyncKeyState`: no
//! keyboard hook, which would sit in the way of every key.
//!
//! Its low bit is "pressed since the last call", shared by every program that
//! asks: one that polls the same key may take the press first. A press missed
//! that way costs a space at the start of a line, no more.
//!
//! Where a click was can't be asked afterwards. The pointer is likely still
//! there, so one over our own windows says it was the bear or its menu; so
//! does something picked from that menu ([`crate::clicked_ours`]).

use std::sync::{Mutex, PoisonError};

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, GetWindowThreadProcessId, SM_SWAPBUTTON, WindowFromPoint};

use crate::hands::{Hands, VK_LBUTTON, both, on_ours, read, watched};
use crate::win_keys::KeyEvent;

const VK_RBUTTON: u16 = 0x02;

/// What was read before our own keys were sent, for the next that asks.
static BEFORE: Mutex<Hands> = Mutex::new(Hands::Still);

fn read_now() -> Hands {
    // SAFETY: plain call. High bit: down now; low bit: pressed since.
    let pressed = |vk| unsafe { GetAsyncKeyState(i32::from(vk)) } as u16 & 0x8001 != 0;
    // It tells of the button that's physically on the left.
    // SAFETY: plain call.
    let main_button = if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON };
    read(|vk| pressed(if vk == VK_LBUTTON { main_button } else { vk }), on_ours(under_pointer()))
}

/// The process whose window the mouse pointer is over, or 0.
fn under_pointer() -> u32 {
    let mut at = POINT { x: 0, y: 0 };
    let mut pid = 0;
    // SAFETY: `at` and `pid` are valid out-pointers; a null or stale window
    // leaves `pid` 0.
    unsafe {
        if GetCursorPos(&mut at) == 0 {
            return 0;
        }
        GetWindowThreadProcessId(WindowFromPoint(at), &mut pid);
    }
    pid
}

/// See [`crate::HandsProbe::since`].
pub(crate) fn hands_since() -> Hands {
    let mut before = BEFORE.lock().unwrap_or_else(PoisonError::into_inner);
    both(std::mem::replace(&mut before, Hands::Still), read_now())
}

/// Sends `events` with `send`, so that an Enter or a Tab among them doesn't
/// count as the user's.
pub(super) fn sending<T>(events: &[KeyEvent], send: impl FnOnce() -> T) -> T {
    if !events.iter().any(|e| matches!(e, KeyEvent::Vk { vk, .. } if watched(*vk))) {
        return send();
    }
    // Held throughout: nobody else reads ours.
    let mut before = BEFORE.lock().unwrap_or_else(PoisonError::into_inner);
    *before = both(*before, read_now());
    let sent = send();
    read_now();
    sent
}
