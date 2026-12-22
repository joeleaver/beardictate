//! Models › Speech model: which speech recognizer turns speech into words,
//! what each is good at, and downloading or deleting each one's models.
//! Choosing one loads it, as choosing a tidying model does; one not
//! downloaded can't be chosen until it is.

use bd_pipeline::setup::SpeechRecognizer;
use rinch::prelude::*;

use crate::models::{self, ModelState, combined, recognizer_models, recognizer_name, size};
use crate::ui::{Shared, change};

/// What it's good at, and who made it.
fn about(recognizer: SpeechRecognizer) -> (&'static str, &'static str) {
    match recognizer {
        SpeechRecognizer::Nemotron => (
            "Words appear as you speak. Uses more of your processor.",
            "NVIDIA · NVIDIA Open Model License",
        ),
        SpeechRecognizer::Nano => (
            "More accurate and uses less of your processor. Words appear when you pause.",
            "Cohere Labs · Apache-2.0",
        ),
    }
}

pub(super) fn speech_model(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let rows: Vec<NodeHandle> = SpeechRecognizer::ALL.into_iter().map(|r| row(__scope, s, r)).collect();
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 8px;",
            Text { style: "font-weight: 600;", "Speech model" }
            Text { size: "sm", color: "dimmed", "Turns your speech into words on your computer. Download a model to choose it." }
            {rows}
        }
    }
}

/// One recognizer: choose it, and download, cancel or delete its models.
fn row(__scope: &mut RenderScope, s: &Shared, recognizer: SpeechRecognizer) -> NodeHandle {
    let total: u64 = recognizer_models(recognizer).iter().map(|m| m.total_size()).sum();
    let states = s.models.states;
    // Signals and a Copy enum: the closures are Copy.
    let state = move || states.with(|st| combined(&recognizer_models(recognizer), st));
    let settings = s.settings;
    let chosen = move || settings.with(|st| st.recognizer == recognizer);
    let (good_at, maker) = about(recognizer);
    let details = format!("{good_at}\n{} · {maker}", size(total));
    let store = move |s: &Shared| models::store(&s.settings.with(|st| st.models_dir.clone()));
    let (choose, del, dl, cancel) = (s.clone(), s.clone(), s.clone(), s.clone());
    rsx! {
        div { key: recognizer.key(), style: "display: flex; gap: 12px; align-items: center; padding: 10px 12px; border: 1px solid var(--rinch-color-default-border); border-radius: 8px;",
            div { style: "flex: 1; min-width: 0;",
                Radio {
                    name: "recognizer",
                    label: recognizer_name(recognizer),
                    description: details.clone(),
                    disabled: {move || state() != ModelState::Installed},
                    checked_fn: move || settings.with(|st| st.recognizer == recognizer),
                    onchange: {let choose = choose.clone(); move || change(&choose, |st| st.recognizer = recognizer)},
                }
            }
            match state() {
                ModelState::Installed => {
                    let del = del.clone();
                    div { style: "display: flex; gap: 8px; align-items: center;",
                        Text { size: "xs", color: "dimmed", {move || if chosen() { "In use" } else { "Downloaded" }} }
                        // The one in use can't go: dictation needs it.
                        Button { variant: "subtle", color: "red", size: "xs", disabled: {move || settings.with(|st| st.recognizer == recognizer)},
                            onclick: {let del = del.clone(); move || if let Some(st) = store(&del) {
                                for m in recognizer_models(recognizer) {
                                    del.models.delete(st.clone(), &m.id);
                                }
                            }},
                            "Delete"
                        }
                    }
                }
                ModelState::Downloading { .. } => {
                    let cancel = cancel.clone();
                    // The arm stays while the numbers change: read them live.
                    let progress = move || match state() {
                        ModelState::Downloading { done, total } => (done, total),
                        _ => (0, 1),
                    };
                    div { style: "display: flex; gap: 8px; align-items: center; width: 240px;",
                        div { style: "flex: 1;",
                            Progress { value_fn: move || { let (d, t) = progress(); d as f32 / t.max(1) as f32 * 100.0 }, size: "sm" }
                            Text { size: "xs", color: "dimmed", {move || { let (d, t) = progress(); format!("{} of {}", size(d), size(t)) }} }
                        }
                        Button { variant: "subtle", size: "xs",
                            onclick: move || for m in recognizer_models(recognizer) { cancel.models.cancel(&m.id) },
                            "Cancel"
                        }
                    }
                }
                ModelState::Deleting => Text { size: "xs", color: "dimmed", "Deleting…" },
                other => {
                    let dl = dl.clone();
                    let (label, note) = match &other {
                        ModelState::Partial(bytes) => ("Resume", format!("{} downloaded", size(*bytes))),
                        ModelState::Failed(why) => ("Try again", why.clone()),
                        _ => ("Download", String::new()),
                    };
                    div { style: "display: flex; gap: 8px; align-items: center; max-width: 280px;",
                        Text { size: "xs", color: {if matches!(other, ModelState::Failed(_)) { "red" } else { "dimmed" }}, {note} }
                        Button { variant: "light", size: "xs",
                            // What's already here stays; the rest downloads.
                            onclick: move || if let Some(st) = store(&dl) {
                                for m in recognizer_models(recognizer) {
                                    if dl.models.states.with(|s| s.get(&m.id) != Some(&ModelState::Installed)) {
                                        dl.models.download(st.clone(), &m.id);
                                    }
                                }
                            },
                            {label}
                        }
                    }
                }
            }
        }
    }
}
