//! Dropping a pipeline frees the cleanup model before it returns, whatever
//! the model is doing. The model here holds each job, and its own freeing,
//! until the test lets it, so a drop that doesn't wait for them returns
//! early every time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

use crossbeam_channel::RecvTimeoutError;

use super::*;

/// Bounds every wait for something that should happen.
pub(super) const SOON: Duration = Duration::from_secs(20);
/// How long a drop is watched not to return. A drop that rightly waits passes
/// however slow the machine is.
const STILL: Duration = Duration::from_millis(200);

struct Model {
    started: Sender<String>,
    go: Receiver<()>,
    freeing: Sender<()>,
    free: Receiver<()>,
    gone: Arc<AtomicBool>,
}

impl Cleanup for Model {
    fn clean(&mut self, request: &CleanupRequest<'_>) -> Result<String, BoxError> {
        let _ = self.started.send(request.raw.to_string());
        self.go.recv_timeout(SOON)?;
        assert!(!request.raw.contains("Crash"), "the model crashes, as the test asked");
        Ok(request.raw.replace("Um, w", "W"))
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        let _ = self.freeing.send(());
        let _ = self.free.recv_timeout(SOON);
        self.gone.store(true, Ordering::SeqCst);
    }
}

/// The test's hold on the model.
pub(super) struct Hold {
    /// What each job was given, as it starts.
    pub(super) started: Receiver<String>,
    pub(super) go: Sender<()>,
    freeing: Receiver<()>,
    pub(super) free: Sender<()>,
    gone: Arc<AtomicBool>,
}

fn model() -> (Box<dyn Cleanup>, Hold) {
    let (started, started_rx) = unbounded();
    let (go, go_rx) = unbounded();
    let (freeing, freeing_rx) = unbounded();
    let (free, free_rx) = unbounded();
    let gone = Arc::new(AtomicBool::new(false));
    let model = Model { started, go: go_rx, freeing, free: free_rx, gone: gone.clone() };
    (Box::new(model), Hold { started: started_rx, go, freeing: freeing_rx, free, gone })
}

impl Hold {
    pub(super) fn job(&self) -> String {
        self.started.recv_timeout(SOON).expect("the model gets a job")
    }

    /// Frees the model when it's asked to, checking the drop waits for that.
    fn free(&self, dropping: &Dropping) {
        self.freeing.recv_timeout(SOON).expect("the model is freed");
        dropping.waits("the model being freed");
        self.free.send(()).unwrap();
        assert!(dropping.returned(), "the drop returned before the model was gone");
        assert_eq!(self.started.try_iter().collect::<Vec<_>>(), [""; 0], "no more jobs");
    }
}

/// A pipeline being dropped, on a thread of its own.
struct Dropping {
    /// Whether the model was gone as it returned.
    done: Receiver<bool>,
    events: Receiver<Event>,
}

fn start_drop(pipeline: Pipeline, hold: &Hold) -> Dropping {
    let events = pipeline.events().clone();
    let (tx, done) = unbounded();
    let gone = hold.gone.clone();
    thread::spawn(move || {
        drop(pipeline);
        let _ = tx.send(gone.load(Ordering::SeqCst));
    });
    Dropping { done, events }
}

impl Dropping {
    fn waits(&self, what: &str) {
        let early = self.done.recv_timeout(STILL);
        assert_eq!(early, Err(RecvTimeoutError::Timeout), "the drop doesn't wait for {what} (it returned; Ok(true) is with the model gone)");
    }

    fn returned(&self) -> bool {
        self.done.recv_timeout(SOON).expect("the drop returns")
    }

    /// The rest of the events, once the stages have sent their last: from
    /// then on no stage gives the model another job.
    fn stages_end(&self) -> Vec<Event> {
        let deadline = Instant::now() + SOON;
        let mut seen = Vec::new();
        loop {
            match self.events.recv_deadline(deadline) {
                Ok(event) => seen.push(event),
                Err(RecvTimeoutError::Disconnected) => return seen,
                Err(RecvTimeoutError::Timeout) => panic!("the stages don't end"),
            }
        }
    }
}

pub(super) fn pad(lines: Vec<&'static str>) -> (Pipeline, Hold) {
    let (cleanup, hold) = model();
    let parts = Parts { segmenter: Box::new(ChunkSegmenter { seq: 0, offset: 0 }), asr: Recognizer::Segments(Box::new(ScriptAsr(lines))), cleanup: Some(cleanup), focus: None, by_hand: None };
    let config = PipelineConfig { pad: true, ..PipelineConfig::default() };
    (Pipeline::spawn(parts, config).unwrap(), hold)
}

/// Typed as it's spoken and tidied in place, as the app does.
pub(super) fn typing(lines: Vec<&'static str>, focus: Option<crate::FocusProbe>) -> (Pipeline, Hold) {
    let (cleanup, hold) = model();
    let lines = lines.into_iter().map(|l| vec![l]).collect();
    let parts = Parts { segmenter: Box::new(LiveChunks), asr: Recognizer::Live(Box::new(Script { lines, line: 0, fed: 0 })), cleanup: Some(cleanup), focus, by_hand: None };
    (Pipeline::spawn(parts, PipelineConfig::default()).unwrap(), hold)
}

/// Waits until `done` of an event, however many others come first.
fn wait_for(rx: &Receiver<Event>, done: impl Fn(&Event) -> bool) {
    let deadline = Instant::now() + SOON;
    while !done(&rx.recv_deadline(deadline).expect("the event comes")) {}
}

#[test]
fn in_the_pad_idle() {
    let (pipeline, hold) = pad(vec![]);
    hold.free(&start_drop(pipeline, &hold));
}

#[test]
fn in_the_pad_with_a_batch_being_cleaned() {
    let (pipeline, hold) = pad(vec!["Um, we went out."]);
    say(&pipeline, 0);
    assert_eq!(hold.job().trim(), "Um, we went out.");
    let dropping = start_drop(pipeline, &hold);
    dropping.stages_end();
    dropping.waits("the batch being cleaned");
    hold.go.send(()).unwrap();
    hold.free(&dropping);
}

#[test]
fn in_the_pad_batches_behind_the_one_being_cleaned_are_not_waited_for() {
    let (pipeline, hold) = pad(vec!["Um, we went out.", "New paragraph. It rained.", "New paragraph. We slept."]);
    (0..3).for_each(|i| say(&pipeline, i));
    assert_eq!(hold.job().trim(), "Um, we went out.");
    let dropping = start_drop(pipeline, &hold);
    dropping.stages_end();
    dropping.waits("the batch being cleaned");
    // Enough to run them all: only the first does (Hold::free checks).
    (0..3).for_each(|_| hold.go.send(()).unwrap());
    hold.free(&dropping);
}

#[test]
fn in_the_pad_a_send_already_said_is_cleaned_and_sent() {
    let (pipeline, hold) = pad(vec!["Um, we went out.", "New paragraph. Um, we slept.", "Bear, send it."]);
    (0..3).for_each(|i| say(&pipeline, i));
    assert_eq!(hold.job().trim(), "Um, we went out.");
    let dropping = start_drop(pipeline, &hold);
    hold.go.send(()).unwrap();
    assert_eq!(hold.job().trim(), "Um, we slept.");
    dropping.waits("the pad to be sent");
    hold.go.send(()).unwrap();
    let events = dropping.stages_end();
    assert!(events.contains(&Event::PadSend { text: "We went out.\n\nWe slept.".into() }), "{events:?}");
    hold.free(&dropping);
}

#[test]
fn in_the_pad_a_model_that_crashes_is_freed_too() {
    let (pipeline, hold) = pad(vec!["Crash."]);
    say(&pipeline, 0);
    assert_eq!(hold.job().trim(), "Crash.");
    let dropping = start_drop(pipeline, &hold);
    dropping.stages_end();
    hold.go.send(()).unwrap();
    hold.free(&dropping);
}

#[test]
fn outside_the_pad_before_anything_is_tidied() {
    let (pipeline, hold) = typing(vec![], None);
    hold.free(&start_drop(pipeline, &hold));
}

#[test]
fn outside_the_pad_idle_after_tidying() {
    let (pipeline, hold) = typing(vec!["Um, we went out."], None);
    say(&pipeline, 0);
    assert_eq!(hold.job(), "Um, we went out.");
    hold.go.send(()).unwrap();
    wait_for(pipeline.events(), |e| matches!(e, Event::Cleaned { .. }));
    hold.free(&start_drop(pipeline, &hold));
}

#[test]
fn outside_the_pad_what_was_said_is_tidied_first() {
    let (pipeline, hold) = typing(vec!["Um, we went out.", "Um, we slept."], None);
    let rx = pipeline.events().clone();
    (0..2).for_each(|i| say(&pipeline, i));
    assert_eq!(hold.job(), "Um, we went out.");
    let dropping = start_drop(pipeline, &hold);
    dropping.waits("the sentence being tidied");
    hold.go.send(()).unwrap();
    assert_eq!(hold.job(), "Um, we slept.");
    hold.go.send(()).unwrap();
    hold.freeing.recv_timeout(SOON).expect("the model is freed");
    dropping.waits("the model being freed");
    hold.free.send(()).unwrap();
    assert!(dropping.returned(), "the drop returned before the model was gone");
    assert_eq!(page(&rx.try_iter().collect::<Vec<_>>()), "We went out. We slept.");
}

#[test]
fn when_the_finisher_panics() {
    let mut asked = 0;
    let focus = move || {
        asked += 1;
        // Asked as each segment comes in, and again to rewrite one: the
        // first is with the model when the second panics.
        assert!(asked < 2, "the finisher panics, as the test asked");
        None
    };
    let (pipeline, hold) = typing(vec!["Um, we went out.", "Um, we slept."], Some(Box::new(focus)));
    say(&pipeline, 0);
    assert_eq!(hold.job(), "Um, we went out.");
    say(&pipeline, 1);
    let dropping = start_drop(pipeline, &hold);
    dropping.stages_end();
    dropping.waits("the sentence being tidied");
    hold.go.send(()).unwrap();
    hold.free(&dropping);
}

#[test]
fn a_mode_change_hands_the_model_over_and_frees_nothing() {
    let (pipeline, hold) = pad(vec!["Um, we went out.", "Um, we slept."]);
    for pad in [false, true, false] {
        pipeline.reconfigure(PipelineConfig { pad, ..PipelineConfig::default() });
    }
    say(&pipeline, 0);
    assert_eq!(hold.job(), "Um, we went out.");
    assert!(hold.freeing.is_empty() && !hold.gone.load(Ordering::SeqCst));
    hold.go.send(()).unwrap();
    hold.free(&start_drop(pipeline, &hold));
}
