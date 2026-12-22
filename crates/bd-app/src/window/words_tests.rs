//! The special words' fields are ordinary text fields: selected with the
//! mouse or the keyboard, copied, cut, pasted into, and typed into one after
//! another. The page is mounted with no window, and gets the input a window
//! would. (That what dictation types on Windows reaches a field is rinch's,
//! rinch#2848, and tested there: it happens before the page sees a key.)

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use rinch::core::events::{ModifierState, MouseButton};
use rinch::prelude::*;
use rinch::testing::TestApp;

use super::words::words;
use crate::engine::Command;
use crate::settings::{Paths, Settings, SpecialWord, WordGroup};
use crate::ui::Shared;
use crate::update::Updates;

/// The page's fields, in order: the group's name, two words each with what
/// it's heard as, and the word to add.
const NAME: usize = 0;
const WORD: usize = 1;
const HEARD: usize = 2;
const WORD_2: usize = 3;
const HEARD_2: usize = 4;
const NEW_WORD: usize = 5;
const NEW_HEARD: usize = 6;
/// The fields of a group of two words.
const GROUP: usize = 7;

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

fn group(name: &str) -> WordGroup {
    let mut group = WordGroup::new(name);
    group.words = vec![SpecialWord::new("Ysolde", &["is old", "easel"]), SpecialWord::new("Fenn", &["fan"])];
    group
}

impl Page {
    fn open(groups: Vec<WordGroup>) -> Page {
        static RUN: AtomicU32 = AtomicU32::new(0);
        let run = RUN.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("bd-words-{}-{run}", std::process::id()));
        let sent = crate::engine_sent();
        let paths = Paths::in_dir(&dir);
        let mut settings = Settings::default();
        settings.word_groups = groups;
        let updates = Updates::spawn(paths.updates.clone(), false, None);
        let shared = Shared::new(paths, settings, updates);
        let s = shared.clone();
        // Tall enough for every field to be in it: a click outside is lost.
        let app = TestApp::builder(move |scope: &mut RenderScope| words(scope, &s))
            .size(800, 2000)
            .theme(ThemeProviderProps::default())
            .mount();
        Page { app, shared, _sent: sent, dir }
    }

    fn field(&self, i: usize) -> NodeHandle {
        self.app.query_all("input.rinch-text-input__input").swap_remove(i)
    }

    fn value(&self, i: usize) -> String {
        self.app.value(self.field(i)).unwrap_or_default()
    }

    fn click(&mut self, i: usize) {
        let field = self.field(i);
        self.app.click_on(field);
    }

    /// Drags over all of a field's text.
    fn drag_over(&mut self, i: usize) {
        let at = self.app.bounds(self.field(i));
        let y = at.y + at.height / 2.0;
        self.app.mouse_down(at.x + 2.0, y, MouseButton::Left);
        self.app.mouse_move(at.x + at.width / 2.0, y);
        self.app.mouse_move(at.x + at.width - 2.0, y);
        self.app.mouse_up(at.x + at.width - 2.0, y, MouseButton::Left);
    }

    fn ctrl(&mut self, key: &str) {
        self.app.set_modifiers(ModifierState { ctrl: true, ..Default::default() });
        self.app.press_key(key);
        self.app.set_modifiers(ModifierState::default());
    }

    /// Pastes, and waits for it: the clipboard is read on a thread.
    fn paste(&mut self, i: usize) {
        let before = self.value(i);
        self.ctrl("v");
        let until = Instant::now() + Duration::from_secs(5);
        while self.value(i) == before && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
            self.app.settle();
        }
    }

    fn saved(&self) -> Vec<WordGroup> {
        self.shared.settings.get().word_groups
    }
}

/// The tests' clipboard, which they share: one at a time.
fn clipboard() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    rinch_clipboard::use_in_memory_clipboard();
    rinch_clipboard::copy_text("before").expect("a clipboard in memory");
    one
}

fn copied() -> String {
    rinch_clipboard::paste_text().expect("text on the clipboard")
}

#[test]
fn every_field_is_copied_cut_and_pasted_into() {
    let _one = clipboard();
    for (i, text) in [(NAME, "Series"), (WORD, "Ysolde"), (HEARD, "is old, easel")] {
        let mut page = Page::open(vec![group("Series")]);
        page.click(i);
        page.ctrl("a");
        page.ctrl("c");
        assert_eq!((copied(), page.value(i)), (text.into(), text.into()), "copied, and still there");
        page.ctrl("x");
        assert_eq!((copied(), page.value(i)), (text.into(), String::new()), "cut");
        for into in [i, NEW_WORD, NEW_HEARD] {
            page.click(into);
            page.paste(into);
            assert_eq!(page.value(into), text, "pasted into field {into}");
        }
    }
}

#[test]
fn a_pasted_word_is_saved() {
    let _one = clipboard();
    let mut page = Page::open(vec![group("Series")]);
    rinch_clipboard::copy_text("Isaura").unwrap();
    page.click(WORD);
    page.ctrl("a");
    page.paste(WORD);
    page.click(NEW_WORD);
    assert_eq!(page.saved()[0].words[0].word, "Isaura");
    page.paste(NEW_WORD);
    page.app.press_key("Enter");
    assert_eq!(page.saved()[0].words[2].word, "Isaura", "added");
    assert_eq!(page.value(GROUP), "", "and ready for the next");
}

#[test]
fn the_mouse_selects_in_every_field() {
    for i in [NAME, WORD, HEARD] {
        let mut page = Page::open(vec![group("Series")]);
        page.drag_over(i);
        page.app.type_text("New");
        assert_eq!(page.value(i), "New", "typed over the selection in field {i}");
    }
    let mut page = Page::open(vec![group("Series")]);
    let word = page.field(WORD);
    page.app.double_click_on(word);
    page.app.type_text("New");
    assert_eq!(page.value(WORD), "New", "a double click selects the word");
}

/// Leaving a field saves it. The field clicked keeps the keyboard, and
/// takes what's typed, dictated or pasted next.
#[test]
fn the_next_field_keeps_the_keyboard_as_the_last_is_saved() {
    let mut page = Page::open(vec![group("Series"), group("Another")]);
    let (all, other_name) = (GROUP * 2, GROUP);
    for i in [NAME, WORD, HEARD, WORD_2, HEARD_2, other_name] {
        page.click(i);
        page.app.press_key("End");
        page.app.type_text("x");
    }
    page.click(NEW_WORD);
    page.app.type_text("Isaura");
    let values: Vec<String> = (0..all).map(|i| page.value(i)).collect();
    assert_eq!(values[..GROUP], ["Seriesx", "Ysoldex", "is old, easelx", "Fennx", "fanx", "Isaura", ""]);
    assert_eq!(values[other_name], "Anotherx");
    let saved = page.saved();
    assert_eq!((&*saved[0].name, &*saved[1].name), ("Seriesx", "Anotherx"));
    assert_eq!(saved[0].words[0], SpecialWord::new("Ysoldex", &["is old", "easelx"]));
    assert_eq!(saved[0].words[1], SpecialWord::new("Fennx", &["fanx"]));
}

#[test]
fn another_setting_changing_leaves_a_half_typed_word_alone() {
    let mut page = Page::open(vec![group("Series")]);
    page.click(WORD);
    page.ctrl("a");
    page.app.type_text("Isa");
    page.shared.settings.update(|st| st.hotword_boost += 0.5);
    page.app.settle();
    page.app.type_text("ura");
    assert_eq!(page.value(WORD), "Isaura");
}

/// The rows are told apart by their place: what's left shows its own words,
/// and keeps what's typed for the next.
#[test]
fn deleting_a_word_or_a_group_leaves_the_others_as_they_are() {
    let mut page = Page::open(vec![group("Series"), WordGroup::new("Empty"), group("Another")]);
    // An empty group has a name and the word to add.
    let another = GROUP + 3;
    page.click(NEW_HEARD);
    page.app.type_text("is aura");
    page.click(another + NEW_WORD);
    page.app.type_text("Isaura");
    let delete = |page: &mut Page, i: usize| {
        let button = page.app.query_all("button.rinch-action-icon").swap_remove(i);
        page.app.click_on(button);
    };
    // The buttons: the first group's, its two words', the empty group's.
    delete(&mut page, 1);
    assert_eq!(page.saved()[0].words, [SpecialWord::new("Fenn", &["fan"])]);
    assert_eq!((page.value(WORD), page.value(HEARD)), ("Fenn".into(), "fan".into()));
    // The first group is a word shorter now.
    let (empty, another) = (GROUP - 2, another - 2);
    assert_eq!(page.value(empty), "Empty");
    assert_eq!(page.value(another + NEW_WORD), "Isaura", "a word being added stays");

    delete(&mut page, 2);
    let names: Vec<String> = page.saved().iter().map(|g| g.name.clone()).collect();
    assert_eq!(names, ["Series", "Another"]);
    let another = empty;
    assert_eq!((page.value(another), page.value(another + WORD)), ("Another".into(), "Ysolde".into()));
    assert_eq!(page.value(NEW_HEARD - 2), "is aura", "in the group before");
    assert_eq!(page.value(another + NEW_WORD), "Isaura", "and in the one after");
}

/// A group is told by its place, and deleting one before it moves it: the
/// question asked about it doesn't pass to the group that takes its place.
#[test]
fn deleting_a_group_drops_the_question_about_another() {
    let mut page = Page::open(vec![WordGroup::new("Empty"), group("Series"), group("Another")]);
    let click_delete = |page: &mut Page, i: usize| {
        let button = page.app.query_all("button.rinch-action-icon").swap_remove(i);
        page.app.click_on(button);
    };
    let buttons = |page: &Page| page.app.query_all("button.rinch-button").len();
    let quiet = buttons(&page);
    click_delete(&mut page, 1);
    assert_eq!(buttons(&page), quiet + 2, "asks about Series: Delete, Cancel");
    click_delete(&mut page, 0);
    assert_eq!(page.saved().len(), 2, "the empty one goes unasked");
    assert_eq!(buttons(&page), quiet - 1, "only its Add went, and nothing is asked");
}

/// The names here are in no dictionary.
#[test]
fn no_field_is_checked_for_spelling() {
    let page = Page::open(vec![group("Series")]);
    let unchecked = page.app.query_all("[spellcheck=\"false\"] input.rinch-text-input__input");
    assert_eq!(unchecked.len(), GROUP);
}
