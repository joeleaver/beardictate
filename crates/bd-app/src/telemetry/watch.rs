//! What happens to the computer's microphones and its sleep, as the system
//! reports it: the `device` and `power` events (docs/telemetry.md).
//!
//! A device's name is sent only when it's the chosen microphone or one the
//! app opened this run, which are sent anyway; other devices come and go
//! unnamed. The system's own ids for devices are never sent.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Value, json};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

/// What each of `device` and `power` may send in a run: a device that keeps
/// coming and going shouldn't fill the queue.
const MAX_EVENTS: u32 = 300;

static KNOWN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Starts reporting. Without a way to on this system, nothing is.
pub fn start() {
    #[cfg(target_os = "linux")]
    linux::start();
    #[cfg(windows)]
    windows::start();
}

/// The app chose or opened this microphone: its name may be sent.
pub fn known(name: &str) {
    if !name.is_empty() {
        KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(name.to_string());
    }
}

/// The name, if it may be sent.
fn sendable(name: Option<&str>) -> Option<String> {
    let known = KNOWN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    name.filter(|n| known.contains(*n)).map(str::to_string)
}

fn device_event(event: &str, name: Option<&str>) -> Value {
    json!({"event": event, "device": sendable(name)})
}

/// A microphone came, went, or became the default.
fn device(event: &str, name: Option<&str>) {
    static SENT: AtomicU32 = AtomicU32::new(0);
    if SENT.fetch_add(1, Ordering::Relaxed) < MAX_EVENTS {
        super::record("device", None, || device_event(event, name));
    }
}

/// The computer is going to sleep (`suspend`) or woke (`resume`).
fn power(data: impl FnOnce() -> Value) {
    static SENT: AtomicU32 = AtomicU32::new(0);
    if SENT.fetch_add(1, Ordering::Relaxed) < MAX_EVENTS {
        super::record("power", None, data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_apps_own_microphones_are_named() {
        known("The app's microphone");
        known("");
        assert_eq!(device_event("added", Some("The app's microphone"))["device"], "The app's microphone");
        assert_eq!(device_event("added", Some("Someone's headphones"))["device"], Value::Null);
        assert_eq!(device_event("added", Some(""))["device"], Value::Null);
        assert_eq!(device_event("removed", None), json!({"event": "removed", "device": null}));
    }
}
