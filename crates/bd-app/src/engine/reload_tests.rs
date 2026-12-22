//! A reload with the old models busy: the loader frees them, however long
//! that takes, and then loads, and the engine goes on meanwhile. The cleanup
//! model here holds its job until the test lets it.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::bounded;

use super::load::Loader;
use super::loader::Load;
use super::loader::testing::refuse;
use super::mic_rig::{ROOM, Rig, SPEECH, USB, hotkey, loaded, off, settings};
use super::{Problem, State, mic_rig};
use crate::mic::fake;
use crate::settings::Settings;
use bd_pipeline::setup::SpeechRecognizer;

/// Bounds every wait for something that should happen.
const SOON: Duration = Duration::from_secs(10);

/// Settings that load other models.
fn other() -> Settings {
    let mut other = settings(USB);
    other.models_dir = "/nonexistent/beardictate-other-models".into();
    other
}

fn wait_until(what: &str, so: impl Fn() -> bool) {
    let started = Instant::now();
    while !so() {
        assert!(started.elapsed() < SOON, "{what}");
        thread::sleep(Duration::from_millis(2));
    }
}

/// Awake and spoken to, with the cleanup model held at its next job: what
/// was said, which it's given as the pipeline ends.
fn spoken_to() -> (Rig, Arc<Mutex<Vec<usize>>>) {
    let mut rig = Rig::cleaning();
    let seen = rig.loads();
    rig.models.hold();
    fake::last().send(SPEECH);
    rig.settle();
    (rig, seen)
}

/// A reload asked for, and the old models held.
fn freeing() -> (Rig, Arc<Mutex<Vec<usize>>>) {
    let (mut rig, seen) = spoken_to();
    rig.w.apply(other());
    held(&rig, &seen);
    (rig, seen)
}

fn held(rig: &Rig, seen: &Mutex<Vec<usize>>) {
    wait_until("the engine is back and the old model isn't held: it waited for it", || rig.models.held());
    assert_eq!(rig.state(), State::Loading);
    assert!(seen.lock().unwrap().is_empty(), "loading has begun with the old model there");
}

/// The old models go, and the next load ends.
fn release(rig: &mut Rig, seen: &Mutex<Vec<usize>>) {
    assert!(rig.models.held(), "still");
    assert!(seen.lock().unwrap().is_empty(), "loading has begun with the old model there");
    rig.models.release();
    rig.take_load();
    assert_eq!(*seen.lock().unwrap(), [0], "the old models are gone before the load");
}

/// Audio arrives, and the engine's ticks come, for longer than a microphone
/// may say nothing.
fn time_passes(rig: &mut Rig) {
    for _ in 0..5 {
        fake::last().send(ROOM);
        rig.pump();
        rig.tick();
    }
}

/// Nothing was taken for the microphone having stopped.
fn same_stream(rig: &Rig) {
    assert_eq!(rig.notices(), 0, "a notification");
    assert_eq!(fake::opens().len(), 1, "opened again");
    assert_eq!(rig.w.episodes, 0, "an episode");
    assert!(rig.w.recover.is_none() && rig.hears());
}

#[test]
fn the_engine_goes_on_while_the_old_models_are_freed() {
    let (mut rig, seen) = freeing();
    time_passes(&mut rig);
    same_stream(&rig);
    // Settings that load nothing, meanwhile.
    let mut quiet = rig.w.settings.clone();
    quiet.notifications = false;
    rig.w.apply(quiet);
    time_passes(&mut rig);
    same_stream(&rig);
    release(&mut rig, &seen);
    rig.until(State::Listening);
    same_stream(&rig);
    assert_eq!(rig.models.alive(), 2, "one recognizer, one cleanup model");
}

#[test]
fn a_reload_from_an_edited_settings_file_is_not_a_stalled_microphone() {
    let (mut rig, seen) = spoken_to();
    rig.w.paths.save(&other()).unwrap();
    // Their age is looked at in the tick that begins the load.
    rig.tick();
    same_stream(&rig);
    held(&rig, &seen);
    time_passes(&mut rig);
    same_stream(&rig);
    release(&mut rig, &seen);
    rig.until(State::Listening);
    std::fs::remove_dir_all(rig.w.paths.settings.parent().unwrap()).unwrap();
}

#[test]
fn it_is_shown_loading_at_once_and_nothing_else_until_it_has() {
    let (mut rig, seen) = spoken_to();
    let from = rig.published();
    rig.w.apply(other());
    held(&rig, &seen);
    time_passes(&mut rig);
    release(&mut rig, &seen);
    rig.settle();
    assert_eq!(rig.states_since(from), [State::Loading, State::Listening]);
}

#[test]
fn what_the_old_pipeline_still_says_reaches_nobody() {
    let (mut rig, seen) = spoken_to();
    let old = rig.w.pipeline.as_ref().unwrap().events().clone();
    rig.w.apply(other());
    held(&rig, &seen);
    assert!(rig.w.pipeline.is_none());
    // Nor does it hear any more.
    fake::last().send(SPEECH);
    time_passes(&mut rig);
    release(&mut rig, &seen);
    rig.settle();
    let late: Vec<_> = old.try_iter().collect();
    let texts = late.iter().filter(|e| matches!(e, bd_pipeline::Event::Text { .. })).count();
    assert_eq!(texts, 1, "what was said before the reload was finished, and that only: {late:?}");
    assert!(rig.nothing_typed());
    assert!(!rig.w.busy() || rig.state() == State::Listening);
    // The new one's still is.
    fake::last().send(SPEECH);
    rig.pump();
    rig.w.toggle();
    assert!(rig.typed().contains("It was late"));
}

#[test]
fn the_hotkey_while_they_are_freed_sends_it_to_sleep() {
    let (mut rig, seen) = freeing();
    rig.w.toggle();
    time_passes(&mut rig);
    release(&mut rig, &seen);
    rig.settle();
    assert_eq!(rig.state(), State::Asleep);
    same_stream(&rig);
}

#[test]
fn the_hotkey_while_they_are_freed_can_be_pressed_again() {
    let (mut rig, seen) = freeing();
    for _ in 0..2 {
        rig.w.toggle();
        time_passes(&mut rig);
    }
    release(&mut rig, &seen);
    rig.settle();
    assert_eq!(rig.state(), State::Listening);
    same_stream(&rig);
}

#[test]
fn the_microphone_turned_off_while_they_are_freed_stays_off() {
    let (mut rig, seen) = freeing();
    rig.w.apply(off(other()));
    assert!(rig.w.capture.is_none());
    rig.tick();
    release(&mut rig, &seen);
    rig.settle();
    assert_eq!(rig.state(), State::MicOff);
    assert!(rig.w.capture.is_none());
    assert_eq!((rig.w.ending, rig.w.listening_since), (0, None));
}

#[test]
fn the_mode_changed_while_they_are_freed() {
    let (mut rig, seen) = freeing();
    let mut by_hotkey = hotkey(USB);
    by_hotkey.models_dir = other().models_dir;
    rig.w.apply(by_hotkey);
    rig.w.toggle();
    rig.tick();
    release(&mut rig, &seen);
    rig.settle();
    assert_eq!(rig.state(), State::Idle, "the hotkey was too early");
    assert_eq!((rig.w.ending, rig.w.listening_since), (0, None));
    rig.w.toggle();
    rig.until(State::Listening);
}

#[test]
fn a_reload_asked_for_while_they_are_freed_still_gives_one_copy() {
    let (mut rig, seen) = freeing();
    for _ in 0..2 {
        rig.w.request_reload();
        time_passes(&mut rig);
    }
    release(&mut rig, &seen);
    assert!(rig.w.is_awake(), "to be, after");
    rig.take_load();
    assert_eq!(*seen.lock().unwrap(), [0, 0]);
    rig.until(State::Listening);
    assert_eq!(rig.models.alive(), 2);
    same_stream(&rig);
}

#[test]
fn a_load_with_stale_settings_is_freed_off_the_engine() {
    let mut rig = Rig::cleaning();
    let seen = rig.loads();
    rig.w.request_reload();
    rig.w.request_reload();
    let done = rig.w.loading.as_ref().unwrap().load.done.clone();
    wait_until("the stale load ends", || !done.is_empty());
    // Held as it's freed.
    rig.models.hold();
    rig.take_load();
    wait_until("the engine is back and the stale model isn't held: it waited for it", || rig.models.held());
    assert_eq!(rig.state(), State::Loading);
    time_passes(&mut rig);
    same_stream(&rig);
    assert_eq!(*seen.lock().unwrap(), [0]);
    rig.models.release();
    rig.take_load();
    assert_eq!(*seen.lock().unwrap(), [0, 0]);
    rig.until(State::Listening);
    assert_eq!(rig.models.alive(), 2);
}

#[test]
fn a_load_that_fails_after_they_are_freed() {
    let (mut rig, _) = spoken_to();
    let failing: Loader = Arc::new(|_: &Settings, _| anyhow::bail!("no room for the model"));
    let works = std::mem::replace(&mut rig.w.loader, failing);
    rig.w.apply(other());
    wait_until("the engine is back and the old model isn't held: it waited for it", || rig.models.held());
    time_passes(&mut rig);
    same_stream(&rig);
    rig.models.release();
    rig.take_load();
    assert_eq!((rig.state(), rig.models.alive()), (State::NeedsYou(Problem::Load), 0));
    assert!(rig.nothing_typed());
    rig.w.loader = works;
    rig.w.toggle();
    rig.take_load();
    rig.settle();
    assert_eq!((rig.state(), rig.models.alive()), (State::Asleep, 2));
}

// ---- a loader with no thread to run on ------------------------------------

/// A reload asked for, with the models held, and no thread for its loader.
/// The engine doesn't wait for them: they're held for longer than this takes.
fn no_thread() -> (Rig, Arc<Mutex<Vec<usize>>>, usize) {
    let (mut rig, seen) = spoken_to();
    let from = rig.published();
    refuse(true);
    rig.w.apply(other());
    refuse(false);
    assert!(!rig.models.held(), "freeing them has begun, with no thread to do it");
    assert_eq!(rig.state(), State::Loading);
    rig.take_load();
    assert_eq!(rig.states_since(from), [State::Loading, State::NeedsYou(Problem::Load)]);
    (rig, seen, from)
}

#[test]
fn a_loader_that_cannot_start_is_a_load_that_failed() {
    let (mut rig, seen, _) = no_thread();
    assert!(rig.status().detail.contains("loaded"), "{:?}", rig.status());
    time_passes(&mut rig);
    same_stream(&rig);
    assert_eq!(rig.state(), State::NeedsYou(Problem::Load));
    assert!(seen.lock().unwrap().is_empty() && rig.nothing_typed());
    // The hotkey tries again, and that frees the old ones first.
    let from = rig.published();
    rig.w.toggle();
    held(&rig, &seen);
    time_passes(&mut rig);
    release(&mut rig, &seen);
    rig.settle();
    assert_eq!(rig.states_since(from), [State::Loading, State::Asleep]);
    assert_eq!(rig.models.alive(), 2);
}

#[test]
fn a_loader_that_cannot_start_twice_still_gives_one_copy() {
    let (mut rig, seen, from) = no_thread();
    refuse(true);
    rig.w.toggle();
    refuse(false);
    rig.take_load();
    assert_eq!(rig.states_since(from), [State::Loading, State::NeedsYou(Problem::Load), State::Loading, State::NeedsYou(Problem::Load)]);
    rig.w.request_reload();
    held(&rig, &seen);
    release(&mut rig, &seen);
    rig.settle();
    assert_eq!((rig.state(), rig.models.alive()), (State::Asleep, 2));
}

#[test]
fn quitting_frees_what_there_was_no_thread_for() {
    let (rig, seen, _) = no_thread();
    let models = rig.models.clone();
    assert_eq!(quit_waits(rig, move || models.release()), 0);
    assert!(seen.lock().unwrap().is_empty());
}

// ---- quitting ------------------------------------------------------------

/// How long quitting is watched not to return.
const STILL: Duration = Duration::from_millis(500);

/// Quits, on this thread: how long it took, and how many models there were as
/// it returned.
fn quit(rig: Rig) -> (Duration, usize) {
    let models = rig.models.clone();
    let started = Instant::now();
    let mic_rig::Rig { w, .. } = rig;
    w.quit();
    (started.elapsed(), models.alive())
}

/// The same; `meanwhile` runs on another thread once quitting has been seen
/// to wait, or has returned.
fn quit_waits(rig: Rig, meanwhile: impl FnOnce() + Send + 'static) -> usize {
    let (quits, quitting) = bounded::<()>(1);
    let later = thread::spawn(move || {
        let returned = quitting.recv_timeout(STILL).is_ok();
        meanwhile();
        returned
    });
    let (_, left) = quit(rig);
    let _ = quits.send(());
    assert!(!later.join().unwrap(), "it didn't wait: it quit with {left} models there");
    left
}

#[test]
fn quitting_waits_for_the_freeing_and_loads_nothing() {
    let (rig, seen) = freeing();
    let models = rig.models.clone();
    let left = quit_waits(rig, move || models.release());
    assert_eq!(left, 0, "models there as it quit");
    assert!(seen.lock().unwrap().is_empty(), "it loaded after quit was asked");
}

#[test]
fn quitting_does_not_wait_out_a_load() {
    let mut rig = Rig::cleaning();
    let models = rig.models.clone();
    let (begun, begins) = bounded(1);
    let (go, gate) = bounded::<()>(1);
    let m = models.clone();
    let (ended, ends) = bounded(1);
    rig.w.loader = Arc::new(move |settings: &Settings, _| {
        begun.send(m.alive()).unwrap();
        let _ = gate.recv_timeout(SOON);
        let loaded = loaded(settings, &m);
        ended.send(()).unwrap();
        Ok(loaded)
    });
    rig.w.request_reload();
    assert_eq!(begins.recv_timeout(SOON), Ok(0));
    let (took, _) = quit(rig);
    assert!(took < SOON && ends.is_empty(), "it waited for the load ({took:?})");
    go.send(()).unwrap();
    ends.recv_timeout(SOON).expect("the load ends");
    wait_until("what it loaded, too late, is freed", || models.alive() == 0);
}

#[test]
fn quitting_frees_a_load_not_taken_in_yet() {
    let mut rig = Rig::cleaning();
    rig.loads();
    rig.w.request_reload();
    let done = rig.w.loading.as_ref().unwrap().load.done.clone();
    wait_until("the load ends", || !done.is_empty());
    drop(done);
    assert_eq!(quit(rig).1, 0);
}

#[test]
fn quitting_frees_it_with_the_loader_not_gone_yet() {
    // Its thread has sent what it loaded, and still has the sender.
    let mut rig = Rig::cleaning();
    let (tx, done) = bounded(1);
    tx.send(Ok(loaded(&rig.w.settings, &rig.models))).unwrap();
    rig.w.begin_load(|old| {
        drop(old);
        Load::ended(done)
    });
    assert_eq!(quit(rig).1, 0);
    drop(tx);
}

/// What the tooltip says while it dictates with a change of models waiting,
/// and as they load: the one that changed.
#[test]
fn the_model_that_changed_is_named() {
    let with = |edit: fn(&mut Settings)| {
        fake::devices(&[USB], None);
        let mut settings = hotkey(USB);
        settings.tidy = true;
        settings.cleanup = "/models/first.gguf".into();
        let mut rig = Rig::with_models(settings, mic_rig::Models::of(true, false));
        rig.until(State::Listening);
        let mut changed = rig.w.settings.clone();
        edit(&mut changed);
        rig.w.apply(changed);
        assert_eq!(rig.state(), State::Listening);
        let waiting = rig.status().detail;
        rig.w.start_load();
        (waiting, rig.w.loading_detail.clone())
    };
    let said = |(waiting, loading): (String, String), a: &str, b: &str| assert_eq!((waiting.as_str(), loading.as_str()), (a, b));
    said(with(|st| st.cleanup = "/models/second.gguf".into()), "second loads when you stop dictating", "Loading second\u{2026}");
    let nano = crate::models::recognizer_name(SpeechRecognizer::Nano);
    said(
        with(|st| st.recognizer = SpeechRecognizer::Nano),
        &format!("{nano} loads when you stop dictating"),
        &format!("Loading {nano}\u{2026}"),
    );
    said(with(|st| st.models_dir = "/nonexistent/other".into()), "first loads when you stop dictating", "Loading first\u{2026}");
}

/// Each reason it can't dictate is told apart by its kind, whatever it says.
#[test]
fn what_stops_it_is_told_apart() {
    let mut rig = Rig::new(USB);
    rig.w.injector_error = Some("no".into());
    rig.w.publish();
    assert_eq!(rig.state(), State::NeedsYou(Problem::Typing));
    rig.fail_load();
    assert_eq!(rig.state(), State::NeedsYou(Problem::Load), "the first thing to mend");
    rig.w.on_loaded(Err(super::load::NOT_DOWNLOADED.into()));
    assert_eq!(rig.state(), State::NeedsYou(Problem::NotDownloaded));
}

/// Bear is never told to start a paragraph for a new topic, so with it that
/// setting is ignored: left on, it would let Bear's breaks for speakers
/// through with "When a different character speaks" off.
#[test]
fn topics_count_only_for_a_model_told_about_them() {
    fake::devices(&[USB], None);
    let mut st = settings(USB);
    (st.tidy, st.dialog) = (true, true);
    (st.paragraph_on_speaker, st.paragraph_on_topic) = (false, true);
    let mut rig = Rig::with(st);
    let (mut told, mut not) = (0, 0);
    for m in crate::models::catalog() {
        rig.w.settings.cleanup = m.id.clone();
        let template = m.cleanup.as_ref().map(|c| c.prompt_template.clone());
        let models = loaded(&rig.w.settings, &rig.models);
        rig.w.on_loaded(Ok(super::Loaded { template, ..models }));
        let offered = crate::models::told_about_topics(&m.id, &std::collections::HashMap::new());
        let style = rig.w.live_config().style;
        assert_eq!(style.model_paragraphs(), offered, "{}: as the Writing page has it", m.id);
        assert!(style.dialog && rig.w.settings.paragraph_on_topic, "the rest, and the setting, are kept");
        *(if offered { &mut told } else { &mut not }) += 1;
        // The speakers' own setting still counts with every model.
        rig.w.settings.paragraph_on_speaker = true;
        assert!(rig.w.live_config().style.model_paragraphs(), "{}", m.id);
        rig.w.settings.paragraph_on_speaker = false;
    }
    assert!(told > 0 && not > 0, "both kinds");
}
