//! The engine on a fake microphone and a fake recognizer, driven by a test
//! a tick at a time.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};

use bd_core::{Asr, AudioSegment, BoxError, Cleanup, CleanupRequest, LiveAudio, StreamingAsr};
use bd_pipeline::{Parts, Pipeline, Recognizer, Segmenting};
use crossbeam_channel::{Receiver, unbounded};

use super::inject::{Injected, TypeJob};
use super::load::pipeline_config;
use super::loader::Load;
use super::{Loaded, State, Status, TICK, Ui, Worker, clock};
use crate::mic::fake;
use crate::settings::{Paths, Settings};

/// The named microphone the tests choose, and the default one.
pub const USB: &str = "USB microphone";
pub const BUILT_IN: &str = "Built-in microphone";

/// A quiet room, and someone talking.
pub const ROOM: f32 = 3e-4;
pub const SPEECH: f32 = 0.2;
/// The same, not to be typed: said asleep, and said in a test.
pub const ASLEEP: f32 = 0.22;
pub const TEST: f32 = 0.24;
/// More dictation.
pub const AFTER: f32 = 0.26;
/// The speaker stops: the utterance ends.
pub const PAUSE: f32 = -0.01;

/// What the recognizer makes of an utterance: a sentence for each kind of
/// speech in it, as it changes.
fn words_in(samples: &[f32]) -> Vec<&'static str> {
    let mut words: Vec<&str> = samples
        .iter()
        .map(|s| match s {
            s if *s < 0.21 => "It was late.",
            s if *s < 0.23 => "On the phone.",
            s if *s < 0.25 => "One two three.",
            _ => "The end.",
        })
        .collect();
    words.dedup();
    words
}

#[derive(Clone, Default)]
pub struct Screen(Arc<Mutex<Vec<Status>>>, Arc<AtomicBool>);

impl Ui for Screen {
    fn status(&self, status: Status) {
        self.0.lock().unwrap().push(status);
    }
    fn settings_changed(&self, _settings: Settings) {}
    fn testing(&self, on: bool) {
        self.1.store(on, Ordering::SeqCst);
    }
}

/// Speech is loud chunks; an utterance ends at a pause, or when it's cut.
#[derive(Default)]
struct Loud {
    said: Vec<f32>,
    seq: u64,
}

impl Segmenting for Loud {
    fn accept(&mut self, samples: &[f32]) -> Vec<AudioSegment> {
        if samples[0] > 0.1 {
            self.said.extend_from_slice(samples);
        }
        if samples[0] < 0.0 { self.cut() } else { Vec::new() }
    }
    fn accept_live(&mut self, samples: &[f32]) -> Vec<LiveAudio> {
        let before = self.said.len();
        let ended = self.accept(samples);
        if !ended.is_empty() {
            return ended.into_iter().map(LiveAudio::End).collect();
        }
        match self.said.len() {
            now if now == before => Vec::new(),
            _ if before == 0 => vec![LiveAudio::Start(samples.to_vec())],
            _ => vec![LiveAudio::More(samples.to_vec())],
        }
    }
    fn flush_live(&mut self) -> Vec<LiveAudio> {
        self.flush().into_iter().map(LiveAudio::End).collect()
    }
    fn cut_live(&mut self) -> Vec<LiveAudio> {
        self.cut().into_iter().map(LiveAudio::End).collect()
    }
    fn flush(&mut self) -> Vec<AudioSegment> {
        let out = self.cut();
        self.seq = 0;
        out
    }
    fn cut(&mut self) -> Vec<AudioSegment> {
        if self.said.is_empty() {
            return Vec::new();
        }
        self.seq += 1;
        vec![AudioSegment { samples: std::mem::take(&mut self.said), seq: self.seq - 1, start_sample: 0 }]
    }
}

/// How long a model the test forgets is held.
const HELD: Duration = Duration::from_secs(20);

/// The models there are: recognizers, how long one takes over an utterance,
/// and cleanup models, if there are to be any, which can be held.
#[derive(Default)]
pub struct Models {
    alive: AtomicUsize,
    slow_ms: AtomicU32,
    with_cleanup: bool,
    /// The recognizer streams.
    live: bool,
    /// Holds the recognizers, at their next utterance's end.
    asr: Gate,
    cleanup: Gate,
}

/// What a thread can be held at.
#[derive(Default)]
struct Gate {
    held: Mutex<Held>,
    released: Condvar,
}

#[derive(Default)]
struct Held {
    holding: bool,
    inside: usize,
}

impl Models {
    /// With a cleanup model or not, and a recognizer that streams or not.
    pub fn of(with_cleanup: bool, live: bool) -> Models {
        Models { with_cleanup, live, ..Models::default() }
    }

    pub fn alive(&self) -> usize {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn slow(&self, ms: u32) {
        self.slow_ms.store(ms, Ordering::SeqCst);
    }

    /// Holds the recognizers, at their next utterance's end, until
    /// [`Self::release_asr`].
    pub fn hold_asr(&self) {
        self.asr.hold();
    }

    pub fn asr_held(&self) -> bool {
        self.asr.held()
    }

    pub fn release_asr(&self) {
        self.asr.release();
    }

    /// Holds the cleanup models, at their next job or as they're freed, until
    /// [`Self::release`].
    pub fn hold(&self) {
        self.cleanup.hold();
    }

    /// Whether one is held now.
    pub fn held(&self) -> bool {
        self.cleanup.held()
    }

    pub fn release(&self) {
        self.cleanup.release();
    }
}

impl Gate {
    fn hold(&self) {
        self.held.lock().unwrap().holding = true;
    }

    fn held(&self) -> bool {
        self.held.lock().unwrap().inside > 0
    }

    fn release(&self) {
        self.held.lock().unwrap().holding = false;
        self.released.notify_all();
    }

    fn pass(&self) {
        let mut held = self.held.lock().unwrap();
        held.inside += 1;
        let (mut held, _) = self.released.wait_timeout_while(held, HELD, |h| h.holding).unwrap();
        held.inside -= 1;
    }
}

struct Cleans(Arc<Models>);

impl Cleans {
    fn new(models: &Arc<Models>) -> Cleans {
        models.alive.fetch_add(1, Ordering::SeqCst);
        Cleans(models.clone())
    }
}

impl Drop for Cleans {
    fn drop(&mut self) {
        self.0.cleanup.pass();
        self.0.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Cleanup for Cleans {
    fn clean(&mut self, request: &CleanupRequest<'_>) -> Result<String, BoxError> {
        self.0.cleanup.pass();
        Ok(request.raw.to_string())
    }
}

/// The second: what a streaming one has been fed since it started.
struct Hears(Arc<Models>, Vec<f32>);

impl Hears {
    fn new(models: &Arc<Models>) -> Hears {
        models.alive.fetch_add(1, Ordering::SeqCst);
        Hears(models.clone(), Vec::new())
    }
}

impl Drop for Hears {
    fn drop(&mut self) {
        self.0.alive.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Asr for Hears {
    fn transcribe(&self, segment: &AudioSegment) -> Result<String, BoxError> {
        thread::sleep(Duration::from_millis(self.0.slow_ms.load(Ordering::SeqCst).into()));
        self.0.asr.pass();
        Ok(words_in(&segment.samples).join(" "))
    }
}

impl StreamingAsr for Hears {
    fn start(&mut self) -> Result<(), BoxError> {
        self.1.clear();
        Ok(())
    }
    fn feed(&mut self, samples: &[f32]) -> Result<Option<String>, BoxError> {
        self.1.extend_from_slice(samples);
        Ok(Some(words_in(&self.1).join(" ")))
    }
    fn finish(&mut self) -> Result<String, BoxError> {
        self.0.asr.pass();
        Ok(words_in(&self.1).join(" "))
    }
}

pub fn loaded(settings: &Settings, models: &Arc<Models>) -> Loaded {
    let parts = Parts {
        segmenter: Box::new(Loud::default()),
        asr: if models.live { Recognizer::Live(Box::new(Hears::new(models))) } else { Recognizer::Segments(Box::new(Hears::new(models))) },
        cleanup: models.with_cleanup.then(|| Box::new(Cleans::new(models)) as _),
        focus: None,
    };
    let pipeline = Pipeline::spawn(parts, pipeline_config(settings, 1.0)).unwrap();
    Loaded { pipeline, recognizer: settings.recognizer, cleanup: "off".into(), template: None, info: None }
}

pub struct Rig {
    /// First, so before the pipeline's threads are waited for.
    _let_go: LetGo,
    pub w: Worker<Screen>,
    pub screen: Screen,
    pub models: Arc<Models>,
    typed: Receiver<TypeJob>,
    _reports: crossbeam_channel::Sender<Injected>,
}

fn paths() -> Paths {
    static RUN: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("bd-mic-rig-{}-{}", std::process::id(), RUN.fetch_add(1, Ordering::Relaxed)));
    let at = |name: &str| dir.join(name);
    Paths {
        settings: at("settings.toml"),
        portal_token: at("portal-token"),
        gains: at("gains.toml"),
        pauses: at("pauses.json"),
        pad_window: at("pad-window"),
        bear_window: at("bear-window"),
        settings_section: at("section"),
        log: at("log"),
        updates: at("updates"),
        autostart: at("autostart"),
    }
}

pub fn settings(microphone: &str) -> Settings {
    // No bear: it's another process. No automatic gain: the fake segmenter
    // reads the samples' level.
    let mut settings = Settings::default();
    settings.microphone = microphone.into();
    settings.show_bear = false;
    settings.tidy = false;
    settings.auto_gain = false;
    // A load the engine starts itself finds no models, at once.
    settings.models_dir = "/nonexistent/beardictate-test-models".into();
    settings
}

/// The same, dictating by the hotkey.
pub fn hotkey(microphone: &str) -> Settings {
    let mut settings = settings(microphone);
    settings.voice_wake = false;
    settings
}

/// The same with the microphone off.
pub fn off(mut settings: Settings) -> Settings {
    settings.microphone_on = false;
    settings
}

thread_local! {
    static LOGGED: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
}

/// What this test's thread logs at the level users' logs have.
pub struct Log(());

impl Log {
    pub fn capture() -> Log {
        struct Out;
        impl std::io::Write for Out {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                LOGGED.with_borrow_mut(|lines| lines.iter_mut().for_each(|l| l.extend_from_slice(buf)));
                Ok(buf.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        // One subscriber for every test. With one each (`set_default`),
        // another test's thread that comes to a log line first, with none,
        // can have tracing take it as wanted by nobody, for good.
        static SUBSCRIBED: Once = Once::new();
        SUBSCRIBED.call_once(|| {
            let to = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_max_level(tracing::Level::INFO)
                .with_writer(|| Out)
                .finish();
            tracing::subscriber::set_global_default(to).unwrap();
            // Lines another thread came to while it was being set.
            tracing::callsite::rebuild_interest_cache();
        });
        LOGGED.set(Some(Vec::new()));
        Log(())
    }

    /// The lines with `text` in them.
    pub fn with(&self, text: &str) -> Vec<String> {
        let all = String::from_utf8(LOGGED.with_borrow(Clone::clone).unwrap_or_default()).unwrap();
        all.lines().filter(|l| l.contains(text)).map(str::to_string).collect()
    }
}

impl Drop for Log {
    fn drop(&mut self) {
        LOGGED.set(None);
    }
}

/// Lets go of the models however a test ends: a panic, with some held, is to
/// fail it at once.
struct LetGo(Arc<Models>);

impl Drop for LetGo {
    fn drop(&mut self) {
        self.0.release_asr();
        self.0.release();
    }
}

impl Rig {
    /// The models just loaded, with the microphone opened (or tried).
    pub fn new(microphone: &str) -> Rig {
        Rig::with(settings(microphone))
    }

    pub fn with(settings: Settings) -> Rig {
        Rig::with_models(settings, Models::default())
    }

    pub fn with_models(settings: Settings, models: Models) -> Rig {
        let (type_text, typed) = unbounded();
        let (reports, injected) = unbounded();
        let (to_self, commands) = unbounded();
        let screen = Screen::default();
        let models = Arc::new(models);
        let loaded = loaded(&settings, &models);
        let mut w = Worker::typing_to((type_text, injected), paths(), settings, screen.clone(), commands, to_self);
        w.on_loaded(Ok(loaded));
        Rig { _let_go: LetGo(models.clone()), w, screen, models, typed, _reports: reports }
    }

    /// Awake on the chosen USB microphone, which is delivering audio.
    pub fn awake() -> Rig {
        Rig::awake_with(Models::default())
    }

    /// The same, with a cleanup model ([`Models::hold`]).
    pub fn cleaning() -> Rig {
        Rig::awake_with(Models { with_cleanup: true, ..Models::default() })
    }

    fn awake_with(models: Models) -> Rig {
        fake::devices(&[USB], Some(BUILT_IN));
        let mut rig = Rig::with_models(settings(USB), models);
        fake::last().send(ROOM);
        // Awake as it's loaded, and then the pipeline says so too: until it
        // has, that could come in the middle of what the test does.
        let started = Instant::now();
        while rig.since(0).iter().filter(|s| s.state == State::Listening).count() < 2 {
            assert!(started.elapsed() < Duration::from_secs(10), "the pipeline didn't wake");
            thread::sleep(Duration::from_millis(2));
            rig.pump();
        }
        rig
    }

    /// Handles whatever audio and pipeline events are waiting: never many,
    /// unless handling them makes more.
    pub fn pump(&mut self) {
        for _ in 0..10_000 {
            let audio = self.w.capture.as_ref().and_then(|c| c.events().try_recv().ok());
            let event = self.w.pipeline.as_ref().and_then(|p| p.events().try_recv().ok());
            if audio.is_none() && event.is_none() {
                return;
            }
            if let Some(e) = audio {
                self.w.on_audio(e);
            }
            if let Some(e) = event {
                self.w.on_pipeline(e);
            }
        }
        panic!("events keep coming: still {:?}", self.state());
    }

    /// Gives the pipeline's threads time to answer, then handles it.
    pub fn settle(&mut self) {
        for _ in 0..10 {
            thread::sleep(Duration::from_millis(5));
            self.pump();
        }
    }

    /// A model load starts, with no loader, the old models freed at once; it
    /// ends when the test says.
    pub fn begin_load(&mut self) {
        self.w.begin_load(|old| {
            drop(old);
            Load::never()
        });
    }

    /// The loads the engine starts itself now succeed. Gives how many models
    /// there were as each one's loader began.
    pub fn loads(&mut self) -> Arc<Mutex<Vec<usize>>> {
        let (models, seen) = (self.models.clone(), Arc::new(Mutex::new(Vec::new())));
        let there_were = seen.clone();
        self.w.loader = Arc::new(move |settings: &Settings, _gain| {
            there_were.lock().unwrap().push(models.alive());
            Ok(loaded(settings, &models))
        });
        seen
    }

    /// Waits for the engine's own load to end, and has it take that in.
    pub fn take_load(&mut self) {
        let done = self.w.loading.as_ref().expect("loading").load.done.clone();
        let loaded = done.recv_timeout(Duration::from_secs(10)).expect("the load ends");
        self.w.on_loaded(loaded);
    }

    pub fn finish_load(&mut self) {
        let loaded = loaded(&self.w.settings, &self.models);
        self.w.on_loaded(Ok(loaded));
    }

    pub fn fail_load(&mut self) {
        self.w.on_loaded(Err("no room for the model".into()));
    }

    /// Whether the microphone open now is running.
    pub fn hears(&self) -> bool {
        self.w.capture.is_some() && fake::last().running()
    }

    /// Waits until the pipeline has said `n` things more, which the engine
    /// hasn't read.
    pub fn unread(&self, n: usize) {
        let events = self.w.pipeline.as_ref().expect("a pipeline").events();
        let started = Instant::now();
        while events.len() < n {
            assert!(started.elapsed() < Duration::from_secs(10), "it said {} things, not {n}", events.len());
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// The hotkey, and the pipeline's answer, unread.
    pub fn toggle_unread(&mut self) {
        self.w.toggle();
        self.unread(1);
    }

    /// Waits until the pipeline has done all it was told.
    pub fn answered(&mut self) {
        let started = Instant::now();
        while self.w.ending > 0 || self.w.asked.is_some() {
            assert!(started.elapsed() < Duration::from_secs(10), "{} endings and {:?} unanswered", self.w.ending, self.w.asked);
            thread::sleep(Duration::from_millis(1));
            self.pump();
        }
        self.pump();
    }

    /// Waits until the state shown is `state`.
    pub fn until(&mut self, state: State) {
        let started = Instant::now();
        while self.state() != state {
            assert!(started.elapsed() < Duration::from_secs(10), "still {:?}, not {state:?}", self.state());
            thread::sleep(Duration::from_millis(2));
            self.pump();
        }
    }

    /// Waits until nothing is left to finish.
    pub fn finish(&mut self) {
        let started = Instant::now();
        while self.w.busy() {
            assert!(started.elapsed() < Duration::from_secs(10), "left finishing");
            thread::sleep(Duration::from_millis(2));
            self.pump();
        }
    }

    /// The engine's next tick.
    pub fn tick(&mut self) {
        clock::testing::advance(TICK);
        self.w.on_tick();
        self.pump();
    }

    pub fn ticks(&mut self, secs: u64) {
        for _ in 0..secs / TICK.as_secs() {
            self.tick();
        }
    }

    /// Ticks while `so`, for at most a few minutes.
    pub fn tick_while(&mut self, so: impl Fn(&Worker<Screen>) -> bool) {
        for _ in 0..150 {
            if !so(&self.w) {
                return;
            }
            self.tick();
        }
        panic!("it never changed");
    }

    /// The open stream sends room noise for `secs` of ticks.
    pub fn quiet_room(&mut self, secs: u64) {
        for _ in 0..secs / TICK.as_secs() {
            fake::last().send(ROOM);
            self.pump();
            self.tick();
        }
    }

    pub fn lose(&mut self) {
        fake::last().lose();
        self.pump();
    }

    pub fn status(&self) -> Status {
        self.screen.0.lock().unwrap().last().expect("a status was published").clone()
    }

    /// Whether the Microphone page shows a test.
    pub fn shows_test(&self) -> bool {
        self.screen.1.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> State {
        self.status().state
    }

    /// Every status since the first `from`.
    pub fn since(&self, from: usize) -> Vec<Status> {
        self.screen.0.lock().unwrap()[from..].to_vec()
    }

    /// The states shown since the first `from`, each once until it changes.
    pub fn states_since(&self, from: usize) -> Vec<State> {
        let mut states: Vec<State> = self.since(from).iter().map(|s| s.state).collect();
        states.dedup();
        states
    }

    pub fn published(&self) -> usize {
        self.screen.0.lock().unwrap().len()
    }

    /// What was typed next.
    pub fn typed(&mut self) -> String {
        let started = Instant::now();
        loop {
            self.pump();
            if let Ok(TypeJob::Type(text, _)) = self.typed.try_recv() {
                return text;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "nothing was typed");
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// The microphone hears `level`, and the engine takes that in, but
    /// nothing from the pipeline.
    pub fn say(&mut self, level: f32) {
        fake::last().send(level);
        while let Some(event) = self.w.capture.as_ref().and_then(|c| c.events().try_recv().ok()) {
            self.w.on_audio(event);
        }
    }

    /// What the typing side has been given since last asked, in order.
    pub fn jobs(&self) -> Vec<TypeJob> {
        self.typed.try_iter().collect()
    }

    /// Whether anything more was typed.
    pub fn nothing_typed(&self) -> bool {
        self.typed.is_empty()
    }

    /// "mic" notifications shown.
    pub fn notices(&self) -> usize {
        self.w.notifier.shown.iter().filter(|k| **k == "mic").count()
    }
}

/// The seconds between each stream opened and the next.
pub fn gaps() -> Vec<u64> {
    fake::opens().windows(2).map(|w| (w[1].at - w[0].at).as_secs_f64().round() as u64).collect()
}

/// The devices opened so far, in order.
pub fn devices_opened() -> Vec<String> {
    fake::opens().into_iter().map(|o| o.device).collect()
}
