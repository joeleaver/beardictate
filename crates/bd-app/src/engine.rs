//! The dictation engine, off the UI thread: models, microphone, pipeline,
//! and typing into the focused window.
//!
//! One worker thread owns the microphone (a cpal stream may not move between
//! threads) and the pipeline, and waits on everything at once: commands from
//! the UI, audio, pipeline events, a model load finishing, injection reports,
//! and a two-second tick that notices edits to the settings and word files.
//! Typing has a thread of its own, so a slow target app never holds up audio.
//! The UI hears about state through [`Ui`].

use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use bd_audio::{AudioError, CaptureEvent};
use bd_pipeline::Pipeline;
use crossbeam_channel::{Receiver, Sender, never, select, tick, unbounded};

use crate::clock;
use crate::mic::Mic;
use crate::notify::Notifier;
use crate::settings::{Paths, Settings};

mod apply;
use apply::mtime;
mod events;
#[cfg(test)]
mod dictation_tests;
mod idle_update;
pub use idle_update::QUIET_START;
mod notes;
mod inject;
mod mic_check;
mod mic_recover;
#[cfg(test)]
mod mic_recover_tests;
#[cfg(test)]
mod mic_report_tests;
#[cfg(test)]
mod mic_rig;
#[cfg(test)]
mod mic_settings_tests;
mod mic_silence;
mod mic_test;
#[cfg(test)]
mod mic_test_tests;
mod mic_stream;
mod pad;
mod pauses;
mod press;
#[cfg(test)]
mod press_tests;
mod standby;
mod status;
#[cfg(test)]
mod unasked_tests;
#[cfg(test)]
mod wake_tests;
#[cfg(test)]
mod walk_tests;
pub use press::{Press, press};
pub use status::{Problem, ShortcutState, State, Status, Warning};
use mic_recover::Why;
use inject::{Injected, TypeJob, spawn_injector};

mod load;
mod loader;
#[cfg(test)]
mod reload_tests;
use load::pipeline_config;

/// After this long without dictating, the next dictation is a new passage:
/// the cleanup model gets no context from before (you have probably moved on,
/// or to another window).
const NEW_PASSAGE_AFTER: Duration = Duration::from_secs(60);

/// How often the engine looks at what only time changes.
const TICK: Duration = Duration::from_secs(2);

pub enum Command {
    /// Start dictating, or stop.
    Toggle,
    /// Start or stop the Microphone page's test.
    MicTest(bool),
    /// The test's button: start it, or stop it. Taken from the engine's own
    /// state, so that a second click before the page has heard of the
    /// first stops what that started.
    ToggleMicTest,
    /// The settings changed (from the tray menu; already saved).
    Apply(Settings),
    /// A cleanup model was downloaded or deleted.
    ModelsChanged,
    /// Bear Pad: a button in the pad window.
    Pad(bd_pipeline::PadAction),
    /// Bear Pad: the user closed the pad window.
    PadClosed,
    /// The bear's menu, for the bear on screen.
    BearMenu(Vec<crate::menu::Entry>),
    /// A choice from the bear's menu on screen, for the UI to carry out.
    Act(crate::menu::Act),
    /// What became of the shortcut (`hotkey_wiring.rs`).
    Shortcut(ShortcutState),
    Shutdown,
}


/// What the engine tells the UI. Called on the engine's thread.
pub trait Ui: Send + 'static {
    fn status(&self, status: Status);
    /// The settings file was edited by hand.
    fn settings_changed(&self, settings: Settings);
    /// The microphone's level, after gain (RMS, 0 to 1), ten times a second.
    fn meter(&self, _level: f32) {}
    /// The microphone gain now in use (a factor, 1 and up).
    fn gain(&self, _gain: f32) {}
    /// During a microphone test: what was heard.
    fn heard(&self, _text: String) {}
    /// A microphone test began, or ended.
    fn testing(&self, _on: bool) {}
    /// A choice from the bear's menu on screen.
    fn act(&self, _act: crate::menu::Act) {}
    /// The sentence wait suggested from the user's own pauses; `None` until
    /// there are enough.
    fn sentence_wait_suggested(&self, _wait: Option<Duration>) {}
}

pub struct Engine {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    pub fn spawn(paths: Paths, settings: Settings, ui: impl Ui) -> Engine {
        let (commands, rx) = unbounded();
        let thread = thread::Builder::new()
            .name("bd-engine".into())
            .spawn({
                let commands = commands.clone();
                move || Worker::new(paths, settings, ui, rx, commands).run()
            })
            .expect("spawning the engine thread");
        Engine { commands, thread: Some(thread) }
    }

    /// No engine: what would be sent to it.
    #[cfg(test)]
    pub fn unstarted() -> (Engine, Receiver<Command>) {
        let (commands, sent) = unbounded();
        (Engine { commands, thread: None }, sent)
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// A handle for sending commands from other threads.
    pub fn sender(&self) -> Sender<Command> {
        self.commands.clone()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Command::Shutdown);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A pipeline ready to go.
struct Loaded {
    pipeline: Pipeline,
    /// The speech recognizer it runs, for telemetry.
    recognizer: bd_pipeline::setup::SpeechRecognizer,
    cleanup: String,
    /// The cleanup model's prompt template and how it runs (`None` with
    /// cleanup off; `info` too for a server).
    template: Option<String>,
    info: Option<bd_cleanup::ModelInfo>,
}

struct Worker<U> {
    ui: U,
    paths: Paths,
    settings: Settings,
    commands: Receiver<Command>,
    notifier: Notifier,
    pipeline: Option<Pipeline>,
    cleanup_name: String,
    /// The prompt template of the cleanup model it was loaded with, if any.
    cleanup_template: Option<String>,
    /// The recognizer the running pipeline was loaded with.
    recognizer: bd_pipeline::setup::SpeechRecognizer,
    loading: Option<load::Loading>,
    /// What loads them.
    loader: load::Loader,
    /// The models there were, when the loader got no thread to free them on:
    /// the next one does.
    unfreed: Option<Pipeline>,
    /// Reload once the current dictation is finished.
    reload_when_idle: bool,
    load_error: Option<String>,
    capture: Option<Mic>,
    /// What the open stream has delivered (see `mic_stream.rs`).
    stream: Option<mic_stream::Stream>,
    listening_since: Option<Instant>,
    /// Always listening, with the microphone running (see `standby.rs`).
    standby: bool,
    /// Always listening: the pipeline has been told to wake (or sleep) and
    /// hasn't said it has.
    asked: Option<bool>,
    /// ...or rather asked to be as it was before the microphone went, and
    /// nothing else since: `asked` is what it's thought to have been.
    resuming: bool,
    /// Turn dictation on when the models first load.
    start_on_load: bool,
    /// Measuring a just-opened microphone (see `mic_check.rs`).
    mic_check: Option<mic_check::MicCheck>,
    /// Always listening, waiting for a microphone that went away to come
    /// back (see `mic_recover.rs`).
    recover: Option<mic_recover::Recover>,
    /// How many times it went away this run.
    episodes: u32,
    /// Whether the open stream sends only silence (see `mic_silence.rs`).
    silence: mic_silence::Silence,
    /// When the microphone last delivered audio.
    last_chunk: Instant,
    /// The settings changed while models were loading: load again.
    reload_after_load: bool,
    /// Whether the user's speech keeps arriving quiet (see `mic_check.rs`).
    quiet: mic_check::Quiet,
    /// When the user last said something to it, or started dictating
    /// (see `standby.rs`: it goes to sleep after a long silence).
    last_heard: Instant,
    /// When it last dictated, cleaned or tested: see [`idle_update`].
    active_at: Instant,
    /// Learned microphone gains by microphone, and the gain in use.
    gains: std::collections::BTreeMap<String, f32>,
    /// Recent pauses mid-sentence, for the suggested sentence wait.
    pauses: pauses::Pauses,
    gain: f32,
    /// Whose gain that is: the chosen microphone, or the one before while
    /// a dictation on it goes on.
    gain_of: String,
    /// The level meter: loudest chunk since it last updated, and when.
    meter_peak: f32,
    meter_at: Instant,
    /// The Microphone page's test is on; it started a dictation to listen.
    testing: bool,
    test_dictation: bool,
    /// What the status says while models load: which.
    loading_detail: String,
    /// Dictations ended (`end_session`) that the pipeline hasn't said the
    /// end of yet: the next can start, and end, before then.
    ending: u32,
    last_dictation: Option<Instant>,
    type_text: Sender<TypeJob>,
    injected: Receiver<Injected>,
    injector_error: Option<String>,
    /// When text was left on the clipboard for want of typing (see
    /// `inject.rs`).
    on_clipboard: Option<Instant>,
    /// The shortcut, as the UI last said.
    shortcut: ShortcutState,
    settings_mtime: Option<SystemTime>,
    pad: pad::PadState,
}

impl<U: Ui> Worker<U> {
    fn new(paths: Paths, settings: Settings, ui: U, commands: Receiver<Command>, to_self: Sender<Command>) -> Self {
        let typing = spawn_injector(&paths);
        Self::typing_to(typing, paths, settings, ui, commands, to_self)
    }

    /// [`Self::new`], with the typing thread's ends given (tests have their
    /// own).
    fn typing_to(
        (type_text, injected): (Sender<TypeJob>, Receiver<Injected>),
        paths: Paths,
        settings: Settings,
        ui: U,
        commands: Receiver<Command>,
        to_self: Sender<Command>,
    ) -> Self {
        notes::settings(&settings);
        let gains = paths.load_gains();
        let pauses = pauses::Pauses::load(&paths.pauses);
        pauses.tell(&ui);
        let quiet_start = idle_update::take_quiet_start(&paths.updates);
        Worker {
            notifier: Notifier::new(settings.notifications),
            settings_mtime: mtime(&paths.settings),
            ui,
            paths,
            gain_of: settings.microphone.clone(),
            shortcut: ShortcutState::Works(crate::ui::readable(&settings.hotkey)),
            settings,
            commands,
            pipeline: None,
            cleanup_name: String::new(),
            cleanup_template: None,
            recognizer: bd_pipeline::setup::SpeechRecognizer::default(),
            loading: None,
            loader: std::sync::Arc::new(load::load),
            unfreed: None,
            reload_when_idle: false,
            load_error: None,
            capture: None,
            stream: None,
            listening_since: None,
            standby: false,
            asked: None,
            resuming: false,
            start_on_load: !quiet_start,
            mic_check: None,
            recover: None,
            episodes: 0,
            silence: mic_silence::Silence::default(),
            last_chunk: clock::now(),
            reload_after_load: false,
            quiet: mic_check::Quiet::default(),
            last_heard: clock::now(),
            active_at: Instant::now(),
            gains,
            pauses,
            gain: 1.0,
            meter_peak: 0.0,
            meter_at: Instant::now(),
            testing: false,
            test_dictation: false,
            loading_detail: String::new(),
            ending: 0,
            last_dictation: None,
            type_text,
            injected,
            injector_error: None,
            on_clipboard: None,
            pad: pad::PadState::new(to_self),
        }
    }

    fn run(mut self) {
        self.start_load();
        let ticks = tick(TICK);
        loop {
            let commands = self.commands.clone();
            let audio = self.capture.as_ref().map_or_else(never, Mic::events);
            let events = self.pipeline.as_ref().map_or_else(never, |p| p.events().clone());
            let loading = self.loading.as_ref().map_or_else(never, |l| l.load.done.clone());
            let injected = self.injected.clone();
            select! {
                recv(commands) -> cmd => match cmd {
                    Ok(Command::Toggle) => self.toggle(),
                    Ok(Command::MicTest(on)) => self.mic_test(on),
                    Ok(Command::ToggleMicTest) => self.toggle_mic_test(),
                    Ok(Command::Apply(settings)) => self.apply(settings),
                    Ok(Command::ModelsChanged) => {
                        // "auto" may now mean a different model; a failed load
                        // may now succeed.
                        if self.settings.cleanup == "auto" || self.load_error.is_some() {
                            self.request_reload();
                        }
                    }
                    Ok(Command::Pad(action)) => self.on_pad_command(action),
                    Ok(Command::PadClosed) => self.on_pad_closed(),
                    Ok(Command::BearMenu(entries)) => {
                        self.pad.menu = entries;
                        self.sync_pad();
                    }
                    Ok(Command::Act(act)) => self.ui.act(act),
                    Ok(Command::Shortcut(state)) => self.shortcut_changed(state),
                    Ok(Command::Shutdown) | Err(_) => return self.quit(),
                },
                recv(audio) -> ev => if let Ok(ev) = ev { self.on_audio(ev) },
                recv(events) -> ev => if let Ok(ev) = ev { self.on_pipeline(ev) },
                recv(loading) -> loaded => self.on_loaded(loaded.unwrap_or_else(|_| Err("model loading stopped".into()))),
                recv(injected) -> report => if let Ok(report) = report { self.on_injected(report) },
                recv(ticks) -> _ => self.on_tick(),
            }
        }
    }

    /// Ends the engine. Going out of scope, the pipeline finishes and frees
    /// its models, or the loader what it's freeing (see [`loader::Load`]): a
    /// load not begun isn't. All of that is waited for.
    fn quit(mut self) {
        self.settle_pauses();
        if let Some(loading) = &self.loading {
            loading.load.cancel();
        }
        if let Some(capture) = self.capture.as_mut() {
            let _ = capture.stop();
        }
    }

    /// Every [`TICK`].
    fn on_tick(&mut self) {
        self.watch_files();
        self.check_mic_level();
        self.check_stalled();
        self.check_silent();
        self.retry_mic(false);
        self.expire_clipboard_warning();
        self.sleep_if_unspoken_to();
        self.restart_if_idle_for_update();
        // Getting the microphone back may have stopped (it was turned off).
        self.end_unheard_test();
    }

    // ---- dictation ----------------------------------------------------------

    fn toggle(&mut self) {
        self.toggle_dictation();
        // By the hotkey, a test hears only the dictation it stopped.
        self.end_unheard_test();
    }

    fn toggle_dictation(&mut self) {
        tracing::info!(listening = self.listening_since.is_some(), loading = self.loading.is_some(), "toggle");
        if self.settings.voice_wake && self.pipeline.is_some() {
            self.voice_toggle();
        } else if let Some(loading) = self.loading.as_mut().filter(|_| self.standby) {
            // Always listening: it wakes or goes to sleep as ever, once the
            // models have loaded.
            loading.wake = !loading.wake;
            tracing::info!(wake = loading.wake, "hotkey while loading");
            self.publish();
        } else if self.loading.is_some() {
            tracing::info!("hotkey while loading; ignored");
        } else if self.pipeline.is_none() {
            // Loading failed: the hotkey retries.
            self.start_load();
        } else if self.listening_since.is_some() {
            self.stop();
        } else if !self.start_or_say() {
            self.publish();
        }
    }

    /// [`Self::start`]; if it can't, says why and lets go of the microphone.
    fn start_or_say(&mut self) -> bool {
        let started = self.start();
        if let Err(e) = &started {
            self.notifier.notify("mic", "Microphone problem", &format!("{e:#}"));
            self.close_mic();
        }
        started.is_ok()
    }

    fn start(&mut self) -> Result<()> {
        if self.silence.showing() {
            // It sent only silence last time: open it afresh.
            self.close_mic();
        }
        self.open_mic(true).map_err(|(e, _)| e)?;
        // The stream was stopped since the last dictation (its last chunks
        // drain after `stop`): the time between isn't silence it sent.
        self.silence.paused();
        let pipeline = self.pipeline.as_ref().expect("checked by toggle");
        if self.last_dictation.is_none_or(|t| t.elapsed() > NEW_PASSAGE_AFTER) {
            pipeline.new_passage();
        }
        self.capture.as_mut().expect("opened above").start().context("starting the microphone")?;
        self.set_listening();
        self.publish();
        Ok(())
    }

    fn stop(&mut self) {
        let stopped = self.stop_stream();
        self.listening_since = None;
        self.test_dictation = false;
        self.end_session();
        self.last_dictation = Some(Instant::now());
        if let Err(e) = stopped {
            self.notifier.notify("mic", "Microphone lost", &e.to_string());
        }
        self.publish();
    }

    /// Ends what is being dictated: all said so far is finished and typed,
    /// and then the pipeline says so (`Event::SessionEnded`). A `Woke` or
    /// `Slept` until then is about what ended here (`events.rs`).
    fn end_session(&mut self) {
        if let Some(pipeline) = self.pipeline.as_ref() {
            pipeline.end_session();
            self.ending += 1;
        }
    }

    /// What was dictated is still being finished.
    fn cleaning(&self) -> bool {
        self.ending > 0
    }

    fn on_audio(&mut self, event: CaptureEvent) {
        if let Some(stream) = self.stream.as_mut() {
            match &event {
                CaptureEvent::Chunk(_) => stream.chunk(),
                CaptureEvent::Error(e) => stream.code = Some(e.code()),
                CaptureEvent::Stopped { .. } => {}
            }
        }
        if let CaptureEvent::Chunk(chunk) = &event {
            // Also while models load: the stream is alive (mic_recover.rs),
            // and how loud it is doesn't depend on the models.
            self.last_chunk = clock::now();
            if self.reconnecting() {
                self.audio_arrived();
            }
            self.note_level(chunk.rms);
            self.note_silence(chunk.rms);
        }
        if let CaptureEvent::Error(e @ AudioError::DeviceLost(_)) = &event
            && (self.standby || self.reconnecting())
        {
            // It keeps trying to get it back (mic_recover.rs), and says so
            // once.
            if !self.reconnecting() {
                self.notifier.notify("mic", "Microphone lost", &e.to_string());
            }
            return self.lose_mic(Why::Lost);
        }
        let Some(pipeline) = self.pipeline.as_ref() else { return };
        match event {
            CaptureEvent::Chunk(chunk) => {
                pipeline.push_audio(chunk.samples);
                self.note_meter(chunk.rms);
            }
            // Whoever stops it takes this in (`stop_stream`).
            CaptureEvent::Stopped { .. } => {}
            CaptureEvent::Error(e @ AudioError::DeviceLost(_)) => {
                self.notifier.notify("mic", "Microphone lost", &e.to_string());
                if self.listening_since.is_some() {
                    self.listening_since = None;
                    self.test_dictation = false;
                    self.end_session();
                }
                self.close_mic();
                self.publish();
                self.end_unheard_test();
            }
            CaptureEvent::Error(e) => tracing::warn!("capture: {e}"),
        }
    }
}
