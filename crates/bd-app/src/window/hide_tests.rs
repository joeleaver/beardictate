//! A microphone test ends whenever its page goes out of sight. (That the
//! window is hidden then, and the page shown as it is when it's opened again,
//! is rinch's, and needs a window.)

use std::cell::RefCell;
use std::rc::Rc;

use crossbeam_channel::Receiver;
use rinch::core::dom::RenderScope;
use rinch_core::dom::mock::MockDomDocument;
use rinch_core::dom::traits::DomDocument;
use rinch::prelude::Signal;

use super::{mic_page, news, on_close};
use crate::engine::Command;
use crate::ui::Section;

/// Whether the engine was told to end a test, and nothing else.
fn ended(sent: &Receiver<Command>) -> bool {
    let sent: Vec<Command> = sent.try_iter().collect();
    matches!(sent[..], [Command::MicTest(false)])
}

#[test]
fn a_test_ends_as_the_window_is_closed_to_the_tray() {
    let sent = crate::engine_sent();
    let close = on_close(true).expect("a tray to close to");
    assert!(!close(), "the app quits");
    assert!(ended(&sent));
}

#[test]
fn without_a_tray_closing_the_window_quits() {
    assert!(on_close(false).is_none());
}

#[test]
fn a_test_ends_as_whats_new_takes_the_window_with_it() {
    let sent = crate::engine_sent();
    let (notes, opened_window) = (Signal::new(Vec::new()), Signal::new(false));
    news::close(notes, opened_window);
    assert!(sent.is_empty(), "the window stays, and the test");
    opened_window.set(true);
    news::close(notes, opened_window);
    assert!(ended(&sent));
}

#[test]
fn a_test_ends_as_its_page_is_left_or_built_anew() {
    let sent = crate::engine_sent();
    let doc = Rc::new(RefCell::new(MockDomDocument::new()));
    let body = doc.borrow().body();
    let mut scope = RenderScope::new(doc, body);
    let section = Signal::new(Section::Microphone);
    mic_page::ends_on_leaving(&mut scope, section);
    assert!(sent.is_empty(), "it's on the page");
    section.set(Section::Words);
    assert!(ended(&sent), "left");
    section.set(Section::Microphone);
    assert!(sent.is_empty(), "back");
    drop(scope);
    assert!(ended(&sent), "gone");
}

#[test]
fn two_quick_clicks_on_test_start_it_and_stop_it() {
    let sent = crate::engine_sent();
    super::opens(true);
    let section = Signal::new(Section::Microphone);
    // The engine hasn't said the first started a test when the second comes.
    assert!(mic_page::click_test(section) && mic_page::click_test(section));
    let sent: Vec<Command> = sent.try_iter().collect();
    assert!(matches!(sent[..], [Command::ToggleMicTest, Command::ToggleMicTest]), "each toggles what the engine has");
}

#[test]
fn a_click_that_comes_after_the_window_hid_starts_no_test() {
    let sent = crate::engine_sent();
    super::opens(true);
    let section = Signal::new(Section::Microphone);
    super::hide();
    assert!(ended(&sent));
    assert!(!mic_page::click_test(section));
    assert!(sent.is_empty(), "nobody sees the page");
    super::show();
    section.set(Section::Words);
    assert!(!mic_page::click_test(section));
    assert!(sent.is_empty(), "nor another page");
    section.set(Section::Microphone);
    assert!(mic_page::click_test(section));
}
