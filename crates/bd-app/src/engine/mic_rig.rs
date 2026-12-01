//! The engine on a fake microphone and a fake recognizer, driven by a test
//! a tick at a time.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::thread;
use std::time::{Duration, Instant};

use bd_core::{Asr, AudioSegment, BoxError};
use bd_pipeline::{Parts, Pipeline, Recognizer, Segmenting};
use crossbeam_channel::{Receiver, unbounded};

use super::inject::{Injected, TypeJob};
use super::load::pipeline_config;
use super::{Loaded, State, Status, TICK, Ui, Worker, clock};
use crate::mic::fake;
use crate::settings::{Paths, Settings};

/// The named microphone the tests choose, and the default one.
pub const USB: &str = "USB microphone";
pub const BUILT_IN: &str = "Built-in microphone";

/// A quiet room, and someone talking.
pub const ROOM: f32 = 3e-4;
pub const SPEECH: f32 = 0.2;

#[derive(Clone, Default)]
pub struct Screen(Arc<Mutex<Vec<Status>>>);

impl Ui for Screen {
    fn status(&self, status: Status) {
        self.0.lock().unwrap().push(status);
    }
    fn settings_changed(&self, _settings: Settings) {}
}

/// Speech is loud chunks; an utterance ends when it's cut.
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
        Vec::new()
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

struct Hears(&'static str);

impl Asr for Hears {
    fn transcribe(&self, _segment: &AudioSegment) -> Result<String, BoxError> {
        Ok(self.0.to_string())
    }
}

pub fn loaded(settings: &Settings) -> Loaded {
    let parts = Parts {
        segmenter: Box::new(Loud::default()),
        asr: Recognizer::Segments(Box::new(Hears("It was late."))),
        cleanup: None,
        focus: None,
    };
    let pipeline = Pipeline::spawn(parts, pipeline_config(settings, 1.0)).unwrap();
    Loaded { pipeline, cleanup: "off".into(), template: None, info: None }
}

pub struct Rig {
    pub w: Worker<Screen>,
    pub screen: Screen,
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

impl Rig {
    /// The models just loaded, with the microphone opened (or tried).
    pub fn new(microphone: &str) -> Rig {
        Rig::with(settings(microphone))
    }

    pub fn with(settings: Settings) -> Rig {
        let (type_text, typed) = unbounded();
        let (reports, injected) = unbounded();
        let (to_self, commands) = unbounded();
        let screen = Screen::default();
        let loaded = loaded(&settings);
        let mut w = Worker::typing_to((type_text, injected), paths(), settings, screen.clone(), commands, to_self);
        w.on_loaded(Ok(loaded));
        Rig { w, screen, typed, _reports: reports }
    }

    /// Awake on the chosen USB microphone, which is delivering audio.
    pub fn awake() -> Rig {
        fake::devices(&[USB], Some(BUILT_IN));
        let mut rig = Rig::new(USB);
        fake::last().send(ROOM);
        rig.until(State::Listening);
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

    /// A model load starts, as `start_load` starts one; it ends when the
    /// test says.
    pub fn begin_load(&mut self) {
        self.w.begin_load(crossbeam_channel::never());
    }

    pub fn finish_load(&mut self) {
        let loaded = loaded(&self.w.settings);
        self.w.on_loaded(Ok(loaded));
    }

    pub fn fail_load(&mut self) {
        self.w.on_loaded(Err("no room for the model".into()));
    }

    /// Whether the microphone open now is running.
    pub fn hears(&self) -> bool {
        self.w.capture.is_some() && fake::last().running()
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

    pub fn state(&self) -> State {
        self.status().state
    }

    /// Every status since the first `from`.
    pub fn since(&self, from: usize) -> Vec<Status> {
        self.screen.0.lock().unwrap()[from..].to_vec()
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
