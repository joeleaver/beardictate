//! The pipeline's events as alpha telemetry (docs/telemetry.md).

use bd_pipeline::Event;
use serde_json::json;

use crate::telemetry::{ms, record};

/// Whether `event` may be recorded: what's heard, only while dictating, and
/// not when the pipeline says it was heard asleep. `dictating` lasts until the
/// last sentence is finished, and something may be said to someone meanwhile.
fn may_leave(event: &Event, dictating: bool) -> bool {
    match event {
        Event::Transcribed { asleep, .. } | Event::Partial { asleep, .. } => dictating && !asleep,
        Event::Commanded { .. } => dictating,
        _ => true,
    }
}

/// Records what `event` says, before the engine acts on it; `recognizer`
/// is the one the pipeline was loaded with.
pub(super) fn note(event: &Event, recognizer: bd_pipeline::setup::SpeechRecognizer) {
    if !may_leave(event, crate::telemetry::dictating()) {
        return;
    }
    match event {
        Event::Transcribed { id, text, audio, level, gain, pause, elapsed, far, microphone: _, asleep: _ } => record("transcribed", Some(*id), || {
            // Someone else's voice: how loud and long, never the words or audio.
            json!({
                "text": if *far { "" } else { text.as_str() },
                "far": far,
                "audio_ms": ms(*audio),
                "level_dbfs": 20.0 * level.max(1e-9).log10(),
                "gain": gain,
                "pause_ms": pause.map(ms),
                "asr_ms": ms(*elapsed),
                "recognizer": recognizer.key(),
                "audio": cfg!(feature = "alpha") && !far,
            })
        }),
        Event::Partial { id, text, since_speech, asleep: _ } => {
            record("partial", Some(*id), || json!({"text": text, "since_speech_ms": ms(*since_speech)}));
        }
        Event::Commanded { id, heard, vocabulary, commanded, actions, pad_command } => record("commanded", Some(*id), || {
            json!({"heard": heard, "vocabulary": vocabulary, "commanded": commanded, "actions": actions, "pad_command": pad_command})
        }),
        Event::Cleaned { segments, context, raw, output, elapsed, report, pad } => {
            let r = report.clone().unwrap_or_default();
            record("cleaned", segments.last().copied(), || {
                json!({
                    "segments": segments,
                    "context": context,
                    "raw": raw,
                    "model_output": r.model_output,
                    "final": output,
                    "verdict": r.verdict,
                    "reason": r.reason,
                    "respelled": r.respelled,
                    "removed": r.removed,
                    "prompt_tokens": r.prompt_tokens,
                    "reused_tokens": r.reused_tokens,
                    "generated_tokens": r.generated_tokens,
                    "prefill_ms": ms(r.prefill),
                    "decode_ms": ms(r.decode),
                    "total_ms": ms(*elapsed),
                    "pad": pad,
                })
            });
        }
        // A microphone test types nothing; otherwise the typing thread
        // records `typed` once it knows how typing went (inject.rs).
        Event::Tested { id, text } => record("typed", Some(*id), || json!({"text": text, "take_back": 0, "live": false, "outcome": "test"})),
        Event::Text { .. } => {}
        Event::Erase { id, text, scratch: true } => record("scratch", Some(*id), || json!({"what": "erased", "text": text})),
        Event::Erase { id, text, scratch: false } => record("retyped", Some(*id), || json!({"erased": text})),
        Event::Scratched { id } => record("scratch", Some(*id), || json!({"what": "queued"})),
        Event::Rejoined { id, onto } => record("rejoined", Some(*id), || json!({"onto": onto})),
        Event::ScratchTooLate => record("scratch", None, || json!({"what": "too_late"})),
        Event::PadSend { text } => record("pad", None, || json!({"action": "send", "sent_chars": text.chars().count(), "text": text})),
        Event::PadNotFound { words } => record("pad", None, || json!({"action": "edit", "words": words, "found": false})),
        Event::Error { stage, message } => record("error", None, || json!({"stage": format!("{stage:?}"), "message": message})),
        Event::Woke => record("state", None, || json!({"state": "awake"})),
        Event::Slept => record("state", None, || json!({"state": "asleep"})),
        Event::ListMode(on) => record("state", None, || json!({"list_mode": on})),
        Event::CaseMode(mode) => record("state", None, || json!({"case_mode": mode})),
        Event::SessionEnded => record("state", None, || json!({"state": "session_ended"})),
        // Nothing changed.
        Event::StayedAsleep => {}
        // The pad's view changes on every word; the pad events above say what matters.
        Event::Pad(_) => {}
        // Lengths only, kept on this computer; the wait they suggest is
        // recorded when it changes (`engine/pauses.rs`).
        Event::Paused(_) => {}
    }
}

/// The settings in effect, at start and after each change, so a session's
/// dictation can be found by them ("everything with Dialog on"). List and
/// case modes, which the file never holds, are in it too.
pub(super) fn settings(settings: &crate::settings::Settings) {
    record("settings", None, || {
        let mut v = serde_json::to_value(settings).unwrap_or_default();
        if let Some(map) = v.as_object_mut() {
            map.insert("list_mode".into(), settings.list_mode.into());
            map.insert("case_mode".into(), serde_json::to_value(settings.case_mode).unwrap_or_default());
        }
        v
    });
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn nothing_heard_asleep_is_recorded_though_still_finishing() {
        let heard = |asleep| Event::Partial { id: 1, text: "On the phone".into(), since_speech: Duration::ZERO, asleep };
        assert!(may_leave(&heard(false), true));
        assert!(!may_leave(&heard(true), true));
        assert!(!may_leave(&heard(false), false));
        assert!(may_leave(&Event::Woke, false));
        let finished = |asleep| Event::Transcribed {
            id: 1,
            text: "On the phone.".into(),
            audio: Duration::ZERO,
            level: 0.1,
            gain: 1.0,
            microphone: "".into(),
            pause: None,
            elapsed: Duration::ZERO,
            far: false,
            asleep,
        };
        assert!(may_leave(&finished(false), true));
        assert!(!may_leave(&finished(true), true));
    }
}
