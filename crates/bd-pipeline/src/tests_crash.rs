//! The cleanup model panicking on its own thread, with the pipeline going on:
//! what's dictated stays as dictated, all of it and once.
//!
//! A finisher that went round and round waiting for the dead model would do
//! it for ever, sending events. So nothing here waits without a bound, and
//! the pipeline doesn't hold its events' receiver: a test that fails lets go
//! of them, and whatever is still going round fills no memory.

use std::mem;
use std::thread;
use std::time::Instant;

use crossbeam_channel::{RecvTimeoutError, never};

use super::free::{Hold, SOON, pad, typing};
use super::*;

/// More events than anything here sends.
const MANY: usize = 1000;

struct Run {
    /// `None` once it's ending, or the test failed.
    pipeline: Option<Pipeline>,
    events: Receiver<Event>,
    seen: Vec<Event>,
    hold: Hold,
}

fn run((mut pipeline, hold): (Pipeline, Hold)) -> Run {
    // Free it as soon as that's asked.
    hold.free.send(()).unwrap();
    let events = mem::replace(&mut pipeline.events, never());
    Run { pipeline: Some(pipeline), events, seen: Vec::new(), hold }
}

impl Drop for Run {
    fn drop(&mut self) {
        // Failed: joining its threads could take for ever.
        mem::forget(self.pipeline.take());
    }
}

impl Run {
    fn say(&self, line: usize) {
        say(self.pipeline.as_ref().unwrap(), line);
    }

    /// The model is on a job with `raw`, and does it (or panics).
    fn job(&self, raw: &str) {
        assert_eq!(self.hold.job().trim(), raw);
        self.hold.go.send(()).unwrap();
    }

    /// Reads on until `done` of an event, which comes soon.
    fn until(&mut self, what: &str, done: impl Fn(&Event) -> bool) {
        let deadline = Instant::now() + SOON;
        loop {
            let event = self.events.recv_deadline(deadline).unwrap_or_else(|e| panic!("{what}: {e}; {:?}", last(&self.seen)));
            let end = done(&event);
            self.take(event);
            if end {
                return;
            }
        }
    }

    fn take(&mut self, event: Event) {
        self.seen.push(event);
        assert!(self.seen.len() < MANY, "events without end: {:?}", last(&self.seen));
    }

    fn until_crash(&mut self) {
        self.until("it says the model crashed", |e| matches!(e, Event::Error { stage: Stage::Cleanup, .. }));
    }

    /// Drops the pipeline: everything it said, from the start.
    fn end(mut self) -> Vec<Event> {
        let pipeline = self.pipeline.take().unwrap();
        let (tx, dropped) = bounded(1);
        thread::spawn(move || {
            drop(pipeline);
            let _ = tx.send(());
        });
        let deadline = Instant::now() + SOON;
        loop {
            match self.events.recv_deadline(deadline) {
                Ok(event) => self.take(event),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => panic!("the stages don't end"),
            }
        }
        dropped.recv_timeout(SOON).expect("the drop returns");
        assert!(self.hold.started.is_empty(), "no more jobs");
        let errors = self.seen.iter().filter(|e| matches!(e, Event::Error { .. })).count();
        assert_eq!(errors, 1, "it's said once");
        mem::take(&mut self.seen)
    }
}

fn last(seen: &[Event]) -> &[Event] {
    &seen[seen.len().saturating_sub(5)..]
}

fn sent(events: &[Event]) -> Vec<&str> {
    fn text(e: &Event) -> Option<&str> {
        match e {
            Event::PadSend { text } => Some(text),
            _ => None,
        }
    }
    events.iter().filter_map(text).collect()
}

fn pad_config(pad: bool) -> PipelineConfig {
    PipelineConfig { pad, ..PipelineConfig::default() }
}

/// The pad shows this, none of it waiting for a model.
fn shows(text: &str) -> impl Fn(&Event) -> bool {
    move |e| matches!(e, Event::Pad(v) if v.text().trim() == text && !v.cleaning && v.parts.iter().all(|p| p.clean))
}

#[test]
fn the_pad_goes_on_without_it() {
    let mut r = run(pad(vec!["Um, we went out.", "New paragraph. Crash, it rained.", "We slept.", "Bear, send it.", "More."]));
    r.say(0);
    r.job("Um, we went out.");
    r.until("the first is cleaned", shows("We went out."));
    r.say(1);
    r.job("Crash, it rained.");
    r.until_crash();
    r.until("all of it is there", shows("We went out.\n\nCrash, it rained."));
    r.say(2);
    r.until("more goes in", shows("We went out.\n\nCrash, it rained. We slept."));
    r.say(3);
    r.until("it's sent", |e| matches!(e, Event::PadSend { .. }));
    for line in [4, 3] {
        r.say(line);
    }
    assert_eq!(sent(&r.end()), ["We went out.\n\nCrash, it rained. We slept.", "More."]);
}

#[test]
fn the_pad_is_sent_when_it_crashes_on_what_is_left() {
    let mut r = run(pad(vec!["Crash, it rained.", "Bear, send it."]));
    r.say(0);
    r.say(1);
    r.job("Crash, it rained.");
    r.until("it's sent", |e| matches!(e, Event::PadSend { .. }));
    assert_eq!(sent(&r.end()), ["Crash, it rained."]);
}

#[test]
fn the_pad_is_sent_when_it_crashed_before() {
    let mut r = run(pad(vec!["Crash, it rained.", "New paragraph. Um, we slept.", "Bear, send it."]));
    r.say(0);
    // Both are in the pad, and the first with the model, when it crashes.
    r.say(1);
    r.job("Crash, it rained.");
    r.say(2);
    r.until("it's sent", |e| matches!(e, Event::PadSend { .. }));
    assert_eq!(sent(&r.end()), ["Crash, it rained.\n\nUm, we slept."]);
}

#[test]
fn the_pipeline_ends_with_a_send_still_said() {
    let r = run(pad(vec!["Crash, it rained.", "Bear, send it."]));
    r.say(0);
    r.say(1);
    r.job("Crash, it rained.");
    assert_eq!(sent(&r.end()), ["Crash, it rained."]);
}

#[test]
fn switching_mode_after_a_crash_says_so_and_goes_on() {
    let mut r = run(typing(vec!["Crash, it rained.", "Um, we slept.", "Bear, send it."], None));
    r.say(0);
    r.job("Crash, it rained.");
    let p = r.pipeline.as_ref().unwrap();
    p.reconfigure(pad_config(true));
    r.say(1);
    r.say(2);
    r.until("the pad is sent", |e| matches!(e, Event::PadSend { .. }));
    r.pipeline.as_ref().unwrap().reconfigure(pad_config(false));
    r.say(1);
    let seen = r.end();
    assert_eq!(sent(&seen), ["Um, we slept."]);
    assert_eq!(page(&seen), "Crash, it rained. Um, we slept.");
}

#[test]
fn live_typing_goes_on_without_it() {
    let mut r = run(typing(vec!["Um, we went out.", "Crash, it rained.", "Um, we slept."], None));
    r.say(0);
    r.job("Um, we went out.");
    r.until("the first is tidied", |e| matches!(e, Event::Cleaned { .. }));
    r.say(1);
    r.job("Crash, it rained.");
    r.until_crash();
    for _ in 0..2 {
        r.say(2);
    }
    r.pipeline.as_ref().unwrap().end_session();
    r.until("the session ends", |e| matches!(e, Event::SessionEnded));
    assert_eq!(page(&r.end()), "We went out. Crash, it rained. Um, we slept. Um, we slept.");
}

#[test]
fn a_session_ending_as_it_crashes_ends() {
    let mut r = run(typing(vec!["Crash, it rained.", "Um, we slept."], None));
    r.say(0);
    // Waiting behind the one that crashes.
    r.say(1);
    r.pipeline.as_ref().unwrap().end_session();
    r.job("Crash, it rained.");
    r.until("the session ends", |e| matches!(e, Event::SessionEnded));
    r.say(1);
    assert_eq!(page(&r.end()), "Crash, it rained. Um, we slept. Um, we slept.");
}

#[test]
fn a_sentence_at_a_time_after_a_crash() {
    let mut r = run(typing(vec!["Crash, it rained.", "Um, we slept."], None));
    r.say(0);
    r.job("Crash, it rained.");
    r.until_crash();
    r.pipeline.as_ref().unwrap().reconfigure(typed_once());
    r.say(1);
    assert_eq!(page(&r.end()), "Crash, it rained. Um, we slept.");
}

// ---- a sentence at a time: on the finisher's own thread --------------------

#[test]
fn typed_once_the_sentence_it_crashes_on_is_typed_as_dictated() {
    let (pipeline, hold) = typing(vec!["Um, we went out.", "Crash, it rained.", "Um, we slept."], None);
    pipeline.reconfigure(typed_once());
    let mut r = run((pipeline, hold));
    r.say(0);
    r.job("Um, we went out.");
    r.say(1);
    r.job("Crash, it rained.");
    r.until_crash();
    r.say(2);
    r.pipeline.as_ref().unwrap().end_session();
    r.until("the session ends", |e| matches!(e, Event::SessionEnded));
    r.say(2);
    assert_eq!(page(&r.end()), "We went out. Crash, it rained. Um, we slept. Um, we slept.");
}

#[test]
fn typed_once_what_waits_behind_the_crash_is_typed_and_the_session_ends() {
    let (pipeline, hold) = typing(vec!["Crash, it rained.", "Um, we slept."], None);
    pipeline.reconfigure(typed_once());
    let mut r = run((pipeline, hold));
    r.say(0);
    assert_eq!(r.hold.job(), "Crash, it rained.");
    r.say(1);
    r.pipeline.as_ref().unwrap().end_session();
    r.hold.go.send(()).unwrap();
    r.until("the session ends", |e| matches!(e, Event::SessionEnded));
    assert_eq!(page(&r.end()), "Crash, it rained. Um, we slept.");
}

#[test]
fn typed_once_scratched_while_it_crashes() {
    let (pipeline, hold) = typing(vec!["Crash, it rained.", "Scratch that.", "Um, we slept."], None);
    pipeline.reconfigure(typed_once());
    let mut r = run((pipeline, hold));
    r.say(0);
    assert_eq!(r.hold.job(), "Crash, it rained.");
    r.say(1);
    r.until("the scratch is heard", |e| matches!(e, Event::Transcribed { text, .. } if text == "Scratch that."));
    r.hold.go.send(()).unwrap();
    r.say(2);
    assert_eq!(page(&r.end()), "Um, we slept.");
}

#[test]
fn typed_once_the_pad_after_a_crash() {
    let (pipeline, hold) = typing(vec!["Crash, it rained.", "Um, we slept.", "Bear, send it."], None);
    pipeline.reconfigure(typed_once());
    let mut r = run((pipeline, hold));
    r.say(0);
    r.job("Crash, it rained.");
    r.until_crash();
    r.pipeline.as_ref().unwrap().reconfigure(pad_config(true));
    r.say(1);
    r.say(2);
    r.until("the pad is sent", |e| matches!(e, Event::PadSend { .. }));
    let seen = r.end();
    assert_eq!((sent(&seen), page(&seen)), (vec!["Um, we slept."], "Crash, it rained.".into()));
}
