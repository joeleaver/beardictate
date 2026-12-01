//! Linux: ALSA's capture nodes appearing in and leaving `/dev/snd` (which
//! says nothing of their names, nor of a Bluetooth microphone, which has no
//! node), and sleep from the clock that counts it running ahead of the one
//! that doesn't. Sleep is only seen afterwards, so there's no `suspend`.

use std::mem::MaybeUninit;
use std::os::fd::OwnedFd;
use std::path::Path;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, poll};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, Reader, WatchFlags};
use rustix::time::{ClockId, Timespec, clock_gettime};
use serde_json::json;

const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Less than this between the clocks isn't sleep.
const ASLEEP: Duration = Duration::from_secs(1);

pub fn start() {
    let spawned = std::thread::Builder::new().name("bd-telemetry-watch".into()).spawn(|| {
        let devices = match devices(Path::new("/dev/snd")) {
            Ok(fd) => Some(fd),
            Err(e) => {
                tracing::info!("microphones coming and going aren't reported: {e}");
                None
            }
        };
        let mut slept = slept();
        loop {
            match &devices {
                Some(fd) => wait(fd, |event, node| {
                    if is_capture(node) {
                        super::device(event, None);
                    }
                }),
                None => std::thread::sleep(LOOK_EVERY),
            }
            let now = self::slept();
            let asleep = now.saturating_sub(slept);
            if asleep >= ASLEEP {
                super::power(|| json!({"event": "resume", "asleep_ms": crate::telemetry::ms(asleep)}));
            }
            slept = now;
        }
    });
    if let Err(e) = spawned {
        tracing::info!("suspend and microphones aren't reported: {e}");
    }
}

fn devices(dir: &Path) -> rustix::io::Result<OwnedFd> {
    let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
    inotify::add_watch(&fd, dir, WatchFlags::CREATE | WatchFlags::DELETE)?;
    Ok(fd)
}

/// Waits up to [`LOOK_EVERY`], and passes on what appeared (`added`) or left
/// (`removed`).
fn wait(fd: &OwnedFd, mut each: impl FnMut(&'static str, &str)) {
    let timeout = Timespec { tv_sec: LOOK_EVERY.as_secs().cast_signed(), tv_nsec: 0 };
    let ready = poll(&mut [PollFd::new(fd, PollFlags::IN)], Some(&timeout));
    if !matches!(ready, Ok(n) if n > 0) {
        return;
    }
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut events = Reader::new(fd, &mut buffer);
    while let Ok(event) = events.next() {
        let Some(node) = event.file_name().and_then(|n| n.to_str().ok()) else { continue };
        if event.events().contains(ReadFlags::CREATE) {
            each("added", node);
        } else if event.events().contains(ReadFlags::DELETE) {
            each("removed", node);
        }
    }
}

/// A capture PCM, such as `pcmC1D0c`.
fn is_capture(node: &str) -> bool {
    node.starts_with("pcmC") && node.ends_with('c')
}

/// How long the computer has slept since it started.
fn slept() -> Duration {
    let at = |id| {
        let t = clock_gettime(id);
        Duration::new(t.tv_sec.try_into().unwrap_or(0), t.tv_nsec.try_into().unwrap_or(0))
    };
    // This order can only make it look a moment longer, the same each time.
    let running = at(ClockId::Monotonic);
    at(ClockId::Boottime).saturating_sub(running)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_nodes_coming_and_going_are_seen() {
        let dir = std::env::temp_dir().join(format!("bd-snd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fd = devices(&dir).unwrap();
        let node = dir.join("pcmC1D0c");
        std::fs::write(&node, "").unwrap();
        std::fs::remove_file(&node).unwrap();
        let mut seen = Vec::new();
        wait(&fd, |event, node| seen.push((event, node.to_string())));
        assert_eq!(seen, [("added", "pcmC1D0c".to_string()), ("removed", "pcmC1D0c".to_string())]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn only_capture_nodes_are_microphones() {
        assert!(is_capture("pcmC0D6c"));
        for node in ["pcmC0D0p", "controlC0", "timer", "midiC1D0"] {
            assert!(!is_capture(node), "{node}");
        }
    }

    #[test]
    fn awake_it_does_not_sleep() {
        let before = slept();
        std::thread::sleep(Duration::from_millis(20));
        assert!(slept().saturating_sub(before) < ASLEEP);
    }
}
