//! What the pages show, hide and disable as the settings and the state
//! change. Each page is mounted with no window.

use std::sync::atomic::{AtomicU32, Ordering};

use crossbeam_channel::Receiver;
use rinch::prelude::*;
use rinch::testing::TestApp;

use super::general::general;
use super::models_page::models_page;
use super::writing::writing;
use crate::engine::{Command, Press, Problem, State, Status};
use crate::hotkey_wiring::Shortcut;
use crate::models::{ModelState, catalog};
use crate::settings::{Paths, Settings};
use crate::ui::Shared;
use crate::update::Updates;

struct Page {
    app: TestApp,
    shared: Shared,
    _sent: Receiver<Command>,
    dir: std::path::PathBuf,
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Page {
    fn open(page: fn(&mut RenderScope, &Shared) -> NodeHandle, edit: impl FnOnce(&mut Settings)) -> Page {
        static RUN: AtomicU32 = AtomicU32::new(0);
        let run = RUN.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("bd-pages-{}-{run}", std::process::id()));
        let sent = crate::engine_sent();
        let paths = Paths::in_dir(&dir);
        // The models there are are the test's to say, not this computer's.
        let mut settings = Settings::default();
        settings.models_dir = dir.join("models").display().to_string();
        edit(&mut settings);
        let updates = Updates::spawn(paths.updates.clone(), false, None);
        let shared = Shared::new(paths, settings, updates);
        let s = shared.clone();
        let app = TestApp::builder(move |scope: &mut RenderScope| page(scope, &s))
            .size(800, 3000)
            .theme(ThemeProviderProps::default())
            .mount();
        Page { app, shared, _sent: sent, dir }
    }

    fn set(&mut self, edit: impl FnOnce(&mut Settings)) {
        self.shared.settings.update(edit);
        self.app.settle();
    }

    fn model(&mut self, id: &str, state: ModelState) {
        self.shared.models.states.update(|m| {
            m.insert(id.into(), state);
        });
        self.app.settle();
    }

    /// The switch or checkbox called `label`, if it's on the page to be seen.
    fn control(&self, label: &str) -> Option<NodeHandle> {
        let mut found = self.app.query_all(".rinch-switch, .rinch-checkbox");
        found.retain(|n| self.app.text(n).starts_with(label) && self.app.bounds(n).height > 0.0);
        assert!(found.len() < 2, "{label:?} is there twice");
        found.pop()
    }

    fn disabled(&self, label: &str) -> bool {
        let control = self.control(label).unwrap_or_else(|| panic!("no {label:?}"));
        self.app.attribute(&control, "class").is_some_and(|c| c.contains("--disabled"))
    }

    fn click(&mut self, label: &str) {
        let control = self.control(label).unwrap_or_else(|| panic!("no {label:?}"));
        self.app.click_on(&control);
    }

    fn says(&self, text: &str) -> bool {
        self.app.query_all(".rinch-text, .rinch-kbd").iter().any(|n| self.app.text(n).contains(text) && self.app.bounds(n).height > 0.0)
    }
}

const SPEAKER: &str = "When a different character speaks";
const TOPIC: &str = "When the topic, place or time changes";
const KEEP_ON: &str = "Keep the microphone on between dictations";

/// The catalog's Bear, and a model that isn't.
fn bear_and_another() -> (&'static str, &'static str) {
    let is_bear = |m: &&bd_models::ModelEntry| m.cleanup.as_ref().is_some_and(|c| c.prompt_template.starts_with("bear-tags"));
    let bear = catalog().into_iter().find(is_bear).expect("a Bear model");
    let other = catalog().into_iter().find(|m| !is_bear(m)).expect("another model");
    (&bear.id, &other.id)
}

#[test]
fn what_needs_tidy_up_or_dialog_is_disabled_without_it() {
    let (_, other) = bear_and_another();
    let mut page = Page::open(writing, |st| st.cleanup = other.into());
    for (tidy, dialog) in [(true, true), (true, false), (false, true), (false, false)] {
        page.set(|st| (st.tidy, st.dialog) = (tidy, dialog));
        let found = (page.disabled("Dialog"), page.disabled(SPEAKER), page.disabled(TOPIC));
        assert_eq!(found, (!tidy, !(tidy && dialog), !tidy), "tidy {tidy}, dialog {dialog}");
        assert!(!page.disabled("Type punctuation marks when I say them") && !page.disabled("After a long pause"));
    }
}

#[test]
fn a_disabled_setting_keeps_its_value_when_clicked() {
    let (_, other) = bear_and_another();
    let mut page = Page::open(writing, |st| {
        st.cleanup = other.into();
        st.tidy = false;
    });
    let before = page.shared.settings.get();
    page.click(TOPIC);
    page.click(SPEAKER);
    assert_eq!(page.shared.settings.get(), before);
    page.set(|st| st.tidy = true);
    page.click(TOPIC);
    assert_eq!(page.shared.settings.get().paragraph_on_topic, !before.paragraph_on_topic);
}

/// Bear is never told to start a paragraph for a new topic.
#[test]
fn the_topic_setting_is_hidden_with_bear_and_kept() {
    let (bear, other) = bear_and_another();
    let mut page = Page::open(writing, |st| {
        st.cleanup = other.into();
        st.paragraph_on_topic = true;
    });
    assert!(page.control(TOPIC).is_some());
    page.set(|st| st.cleanup = bear.into());
    assert!(page.control(TOPIC).is_none());
    assert!(page.shared.settings.get().paragraph_on_topic, "for another model");
    // The one "auto" comes to, as it's downloaded.
    page.set(|st| st.cleanup = "auto".into());
    page.model(other, ModelState::Installed);
    assert!(page.control(TOPIC).is_some());
    page.model(bear, ModelState::Installed);
    assert!(page.control(TOPIC).is_none());
}

#[test]
fn tidy_up_without_a_model_says_so() {
    let (bear, _) = bear_and_another();
    let mut page = Page::open(writing, |st| {
        st.tidy = true;
        st.cleanup = "auto".into();
    });
    let asks = |page: &Page| page.says("Tidy up needs a tidying model");
    assert!(asks(&page));
    page.set(|st| st.tidy = false);
    assert!(!asks(&page), "nothing to tidy with, and nothing to tidy");
    page.set(|st| st.tidy = true);
    page.model(bear, ModelState::Installed);
    assert!(!asks(&page));
}

#[test]
fn keeping_the_microphone_on_is_offered_only_without_always_listening() {
    let mut page = Page::open(general, |st| {
        st.voice_wake = true;
        st.keep_mic_open = true;
    });
    assert!(page.control(KEEP_ON).is_none());
    page.click("Always listening");
    assert!(page.control(KEEP_ON).is_some());
    page.click(KEEP_ON);
    assert!(!page.shared.settings.get().keep_mic_open);
    page.click("Always listening");
    assert!(page.control(KEEP_ON).is_none());
}

#[test]
fn the_shortcut_and_what_is_wrong_with_it_are_shown_apart() {
    let mut page = Page::open(general, |_| ());
    let key = |page: &Page| page.app.text(page.app.query(".rinch-kbd").expect("the shortcut"));
    page.shared.shortcut.set(Shortcut::works("Ctrl+`".into()));
    page.app.settle();
    assert_eq!(key(&page), "Ctrl+`");
    assert!(page.says("Press to start dictating, and again to go to sleep. You can also click the bear or the tray icon."));
    page.shared.status.update(|st| st.press = Press::MicOff);
    page.app.settle();
    assert!(page.says("Microphone off · turn it on from the bear\u{2019}s menu") && !page.says("Press to start"));
    page.shared.status.update(|st| st.press = Press::Wake);
    page.shared.shortcut.set(Shortcut { shown: "None".into(), works: false, note: "Your desktop declined the shortcut.".into() });
    page.app.settle();
    assert_eq!(key(&page), "None");
    assert!(page.says("Click the bear or the tray icon to start dictating, and again to go to sleep."));
    assert!(page.says("Your desktop declined the shortcut."));
}

#[test]
fn a_model_file_of_ones_own_is_used_by_its_button() {
    let mut page = Page::open(models_page, |_| ());
    let button = |page: &Page| page.app.query_all("button").into_iter().find(|b| page.app.text(b) == "Use").expect("a Use button");
    let field = page.app.query("input.rinch-text-input__input").expect("the path's field");
    let before = page.shared.settings.get().cleanup;
    page.app.click_on(button(&page));
    page.app.click_on(&field);
    page.app.type_text("  ");
    page.app.click_on(button(&page));
    assert_eq!(page.shared.settings.get().cleanup, before, "nothing to use");
    page.app.click_on(&field);
    page.app.type_text("/models/mine.gguf ");
    assert_eq!(page.shared.settings.get().cleanup, before, "not as it's typed");
    page.app.click_on(button(&page));
    assert_eq!(page.shared.settings.get().cleanup, "/models/mine.gguf");
    assert!(page.app.attribute(button(&page), "disabled").is_some(), "in use already");
}

#[test]
fn the_models_page_says_why_they_did_not_load() {
    let mut page = Page::open(models_page, |_| ());
    let status = |state| Status { state, detail: "no such file".into(), since: None, voice: false, press: Press::RetryLoad, mic: false, warning: None };
    page.shared.status.set(status(State::NeedsYou(Problem::Load)));
    page.app.settle();
    assert!(page.says("No such file"));
    page.shared.status.set(status(State::Idle));
    page.app.settle();
    assert!(!page.says("o such file"));
}
