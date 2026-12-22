//! The settings window: a sidebar of sections, each a page of settings.
//! Every change is saved at once and sent to the engine; nothing waits for
//! an OK button. Opened from the tray ("Settings…").

use rinch::prelude::*;

use crate::ui::{self, Section, Shared, change};

mod about;
mod general;
mod mic_page;
mod models_page;
mod modes;
mod news;
mod old_models;
mod sentence_wait;
mod setup;
mod speech_model;
mod spelling;
mod tidying_model;
mod updates;
mod words;
mod writing;
#[cfg(test)]
mod hide_tests;
#[cfg(test)]
mod pages_tests;
#[cfg(test)]
mod words_tests;
use about::about;
use general::general;
use mic_page::microphone;
use models_page::models_page;
use setup::setup_card;
use words::words;
use writing::writing;

thread_local! {
    /// Whether the window is shown (minimized, or behind another, it is).
    static SHOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Hides the window, which stays as it is for the next time it's shown. The
/// only way it's hidden (`clippy.toml`): a microphone test ends with it, as
/// nothing would show that what's dictated isn't typed. Minimized, or behind
/// another window, it's still the user's to end.
pub fn hide() {
    SHOWN.set(false);
    mic_page::end_test();
    #[expect(clippy::disallowed_methods, reason = "this is the one place")]
    hide_current_window();
}

/// Shows the window: the only way it's shown, after it opens
/// (`clippy.toml`), so that [`is_shown`] knows.
pub fn show() {
    SHOWN.set(true);
    #[expect(clippy::disallowed_methods, reason = "this is the one place")]
    show_current_window();
}

/// The window opens shown, or not.
pub fn opens(visible: bool) {
    SHOWN.set(visible);
}

/// Whether the window is shown: a click that comes after it was hidden is
/// from a page nobody sees any more.
pub fn is_shown() -> bool {
    SHOWN.get()
}

/// What the window's close button does: with a tray, it hides the window;
/// without one (`None`) the app quits.
pub fn on_close(has_tray: bool) -> Option<rinch::core::element::CloseRequestCallback> {
    has_tray.then(|| {
        std::sync::Arc::new(|| {
            hide();
            false
        }) as _
    })
}

/// The window's content.
pub fn view(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let [n1, n2, n3, n4, n5, n6] = [
        (Section::General, "General"),
        (Section::Microphone, "Microphone"),
        (Section::Writing, "Writing"),
        (Section::Words, "Special words"),
        (Section::Models, "Models"),
        (Section::About, "About"),
    ]
    .map(|(section, label)| nav(__scope, s, section, label));
    let section = s.section;
    let (listening, label, button) = (s.clone(), s.clone(), s.clone());
    let (general, mic, writing, words, models, about) = (
        general(__scope, s),
        microphone(__scope, s),
        writing(__scope, s),
        words(__scope, s),
        models_page(__scope, s),
        about(__scope, s),
    );
    let setup = setup_card(__scope, s);
    let news = news::news(__scope, s);
    rsx! {
        div { style: "display: flex; height: 100%; font-size: 14px;",
            div { style: "width: 190px; flex: none; padding: 16px 8px; display: flex; flex-direction: column; gap: 2px; border-right: 1px solid var(--rinch-color-default-border);",
                div { style: "padding: 4px 8px 14px; display: flex; align-items: center; gap: 8px;",
                    img { src: MARK_PNG, style: "width: 30px; height: 30px; flex: none;" }
                    div { style: "font-size: 20px; font-weight: 800; letter-spacing: -0.02em;",
                        "bear" span { style: "color: #2459B8;", "dictate" }
                    }
                }
                {n1} {n2} {n3} {n4} {n5} {n6}
                div { style: "flex: 1;" }
                Button {
                    variant: {move || if ui::is_listening(&listening) { "filled" } else { "light" }},
                    onclick: {let b = button.clone(); move || {
                        if ui::main_button(&b).1 {
                            change(&b, |st| st.microphone_on = true);
                        } else {
                            crate::engine_send(crate::engine::Command::Toggle);
                        }
                    }},
                    {move || ui::main_button(&label).0}
                }
            }
            div { style: "flex: 1; min-width: 0; padding: 24px 28px; overflow-y: auto;",
                {setup}
                div { style: {move || shown(section.get() == Section::General)}, {general} }
                div { style: {move || shown(section.get() == Section::Microphone)}, {mic} }
                div { style: {move || shown(section.get() == Section::Writing)}, {writing} }
                div { style: {move || shown(section.get() == Section::Words)}, {words} }
                div { style: {move || shown(section.get() == Section::Models)}, {models} }
                div { style: {move || shown(section.get() == Section::About)}, {about} }
            }
            {news}
        }
    }
}

/// The mark (`design/logo/mark-96.png`, from `mark.svg`) as a data URI. A
/// raster, because rinch's SVG painter lacks the rounded rect and ellipse
/// the mark uses (rinch#1538).
const MARK_PNG: &str = concat!("data:image/png;base64,", include_str!("mark-96.png.b64"));

fn nav(__scope: &mut RenderScope, s: &Shared, section: Section, label: &'static str) -> NodeHandle {
    let (a, b) = (s.clone(), s.clone());
    rsx! {
        NavLink {
            label: label,
            active_fn: move || a.section.get() == section,
            onclick: move || {
                b.section.set(section);
                section.save(&b.paths);
            },
        }
    }
}

fn shown(on: bool) -> &'static str {
    if on { "display: flex; flex-direction: column; gap: 18px;" } else { "display: none;" }
}
