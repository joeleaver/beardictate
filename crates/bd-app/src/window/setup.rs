//! First run: a card above every page until the speech models are
//! downloaded: the VAD and the chosen recognizer's. The installer ships no
//! weights (DESIGN.md "Windows install and first run"); the app opens its window with this card when they're missing.
//! Downloads go through the model manager ([`crate::models::Models`]), so
//! they resume and can be cancelled like the cleanup models'.

use std::collections::HashMap;

use rinch::prelude::*;

use bd_pipeline::setup::SpeechRecognizer;

use crate::models::{self, ModelState, missing_speech, size};
use crate::ui::Shared;

/// Bytes done and in total across `recognizer`'s speech models.
pub fn progress(recognizer: SpeechRecognizer, states: &HashMap<String, ModelState>) -> (u64, u64) {
    models::speech(recognizer).iter().fold((0, 0), |(done, total), m| {
        let size = m.total_size();
        let got = match states.get(&m.id) {
            Some(ModelState::Installed) => size,
            Some(ModelState::Downloading { done, .. }) => *done,
            Some(ModelState::Partial(bytes)) => *bytes,
            _ => 0,
        };
        (done + got, total + size)
    })
}

fn downloading(recognizer: SpeechRecognizer, states: &HashMap<String, ModelState>) -> bool {
    models::speech(recognizer).iter().any(|m| matches!(states.get(&m.id), Some(ModelState::Downloading { .. })))
}

fn failure(recognizer: SpeechRecognizer, states: &HashMap<String, ModelState>) -> Option<String> {
    models::speech(recognizer).iter().find_map(|m| match states.get(&m.id) {
        Some(ModelState::Failed(e)) => Some(format!("Couldn\u{2019}t download {}: {e}", m.name)),
        _ => None,
    })
}

/// What the card asks for, and why. The size counts the small models that
/// come with it (Silero, which hears the pauses, and Nano's tagger).
fn blurb(recognizer: SpeechRecognizer) -> String {
    let total: u64 = models::speech(recognizer).iter().map(|m| m.total_size()).sum();
    format!(
        "beardictate needs {} ({}) to turn your speech into words on your computer. You can choose a different speech model, or add a tidying model, on the Models page.",
        models::recognizer_name(recognizer),
        size(total)
    )
}

pub fn setup_card(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let states = s.models.states;
    let settings = s.settings;
    let chosen = move || settings.with(|st| st.recognizer);
    let start = {
        let s = s.clone();
        move || {
            let Some(store) = models::store(&s.settings.with(|st| st.models_dir.clone())) else { return };
            for m in states.with(|st| missing_speech(chosen(), st)) {
                if !matches!(states.with(|st| st.get(&m.id).cloned()), Some(ModelState::Downloading { .. })) {
                    s.models.download(store.clone(), &m.id);
                }
            }
        }
    };
    let stop = {
        let models = s.models.clone();
        move || {
            for m in models::speech(chosen()) {
                models.cancel(&m.id);
            }
        }
    };
    rsx! {
        div { style: {move || if states.with(|st| missing_speech(chosen(), st).is_empty()) { "display: none;" } else {
                "display: flex; flex-direction: column; gap: 10px; padding: 14px 16px; margin-bottom: 22px; border-radius: 8px; border: 1px solid var(--rinch-color-blue-4, #74c0fc); background: var(--rinch-color-blue-light, rgba(34,139,230,0.08));"
            }},
            Text { style: "font-weight: 700; font-size: 15px;", "Download the speech model" }
            Text { size: "sm", {move || blurb(chosen())} }
            if cfg!(feature = "alpha") {
                Text { size: "sm", "This alpha sends your recordings and text to the developer. See About for what is sent." }
            }
            if states.with(|st| downloading(chosen(), st)) {
                Progress { value_fn: move || states.with(|st| { let (d, t) = progress(chosen(), st); if t == 0 { 0.0 } else { (d as f64 * 100.0 / t as f64) as f32 } }), size: "lg" }
                Group {
                    Text { size: "sm", {move || states.with(|st| { let (d, t) = progress(chosen(), st); format!("Downloading… {} of {}", size(d), size(t)) })} }
                    Button { variant: "light", size: "xs", onclick: stop.clone(), "Cancel" }
                }
            } else {
                Group {
                    Button { onclick: start.clone(),
                        {move || if states.with(|st| progress(chosen(), st).0) > 0 { "Resume" } else { "Download" }}
                    }
                    if let Some(e) = states.with(|st| failure(chosen(), st)) {
                        Text { size: "sm", color: "red", {e} }
                    }
                }
            }
        }
    }
}
