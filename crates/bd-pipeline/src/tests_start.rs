//! A stage that doesn't start: the stages before it end, and every model is
//! gone before the call returns. The models here hold their freeing until
//! the test lets it, so a call that doesn't wait returns early every time.

use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use super::*;

/// Bounds every wait for something that should happen.
const SOON: Duration = Duration::from_secs(20);
/// How long a call is watched not to return.
const STILL: Duration = Duration::from_millis(200);

thread_local! {
    static REFUSED: Cell<&'static str> = const { Cell::new("") };
}

/// Whether this thread's stages of this name don't start.
pub(crate) fn refused(name: &str) -> bool {
    REFUSED.get() == name
}

/// Counted while it's there, and held as it goes.
struct Model {
    alive: Arc<AtomicUsize>,
    freeing: Sender<()>,
    go: Receiver<()>,
}

impl Drop for Model {
    fn drop(&mut self) {
        let _ = self.freeing.send(());
        let _ = self.go.recv_timeout(SOON);
        self.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Segmenting for Model {
    fn accept(&mut self, _: &[f32]) -> Vec<AudioSegment> {
        Vec::new()
    }
    fn flush(&mut self) -> Vec<AudioSegment> {
        Vec::new()
    }
    fn cut(&mut self) -> Vec<AudioSegment> {
        Vec::new()
    }
}

impl Asr for Model {
    fn transcribe(&self, _: &AudioSegment) -> Result<String, BoxError> {
        Ok(String::new())
    }
}

impl Cleanup for Model {
    fn clean(&mut self, request: &CleanupRequest<'_>) -> Result<String, BoxError> {
        Ok(request.raw.to_string())
    }
}

/// Starts a pipeline whose `stage` doesn't start.
fn without(stage: &'static str, pad: bool) {
    let alive = Arc::new(AtomicUsize::new(3));
    let (freeing, frees) = unbounded();
    let (go, gate) = unbounded();
    let model = || Model { alive: alive.clone(), freeing: freeing.clone(), go: gate.clone() };
    let parts = Parts { segmenter: Box::new(model()), asr: crate::Recognizer::Segments(Box::new(model())), cleanup: Some(Box::new(model())), focus: None, by_hand: None };
    let (tx, done) = bounded(1);
    let left = alive.clone();
    thread::spawn(move || {
        REFUSED.set(stage);
        let config = PipelineConfig { pad, ..PipelineConfig::default() };
        let failed = Pipeline::spawn(parts, config).err().map(|e| e.to_string());
        let _ = tx.send((failed, left.load(Ordering::SeqCst)));
    });
    for freed in 0..3 {
        frees.recv_timeout(SOON).expect("a model is freed");
        // It returned while a model was still there: (the error, how many).
        assert_eq!(done.recv_timeout(STILL).ok(), None, "{stage}, pad {pad}, {freed} freed: it didn't wait");
        go.send(()).unwrap();
    }
    let (failed, left) = done.recv_timeout(SOON).expect("it returns");
    assert!(failed.is_some(), "{stage}: it fails");
    assert_eq!(left, 0, "{stage}, pad {pad}");
}

#[test]
fn the_first_stage() {
    [false, true].into_iter().for_each(|pad| without("bd-segment", pad));
}

#[test]
fn the_recognizer() {
    [false, true].into_iter().for_each(|pad| without("bd-asr", pad));
}

#[test]
fn the_finisher() {
    [false, true].into_iter().for_each(|pad| without("bd-finish", pad));
}
