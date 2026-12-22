//! Where dictated words go (the General page), and the switches at the top
//! of Writing: whether they're tidied up, and with fiction's dialog.

use rinch::prelude::*;

use crate::models;
use crate::settings::Destination;
use crate::ui::{Shared, change};

pub fn modes(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let choices: Vec<NodeHandle> = Destination::ALL.into_iter().map(|d| choice(__scope, s, d)).collect();
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 8px;",
            Text { style: "font-weight: 600;", "Where your words go" }
            {choices}
        }
    }
}

/// Tidy up and Dialog, on the Writing page.
pub fn switches(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let (b, c, e) = (s.clone(), s.clone(), s.clone());
    let (settings, states) = (s.settings, s.models.states);
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 8px;",
            Switch {
                label: "Tidy up",
                description: TIDY,
                checked_fn: move || b.settings.with(|st| st.tidy),
                onchange: move || change(&c, |st| st.tidy = !st.tidy),
            }
            if settings.with(|st| st.tidy && states.with(|m| !models::can_tidy(&st.cleanup, m))) {
                Text { size: "sm", style: "padding-left: 52px;", "Tidy up needs a tidying model. Download one on the Models page." }
            }
            Switch {
                label: "Dialog",
                description: DIALOG,
                disabled: {move || !settings.with(|st| st.tidy)},
                checked_fn: move || settings.with(|st| st.dialog),
                onchange: {let e = e.clone(); move || change(&e, |st| st.dialog = !st.dialog)},
            }
        }
    }
}

fn description(destination: Destination) -> &'static str {
    match destination {
        Destination::App => "Types at your cursor as you speak.",
        Destination::Pad => "Collects your words in a floating window until you say \u{201C}bear, send it\u{201D}, which types them at your cursor.",
    }
}

/// What "Dialog" adds to tidying.
const DIALOG: &str = "For fiction. Puts what characters say in quotation marks. Needs Tidy up.";

/// What "Tidy up" does, wherever the words go.
const TIDY: &str = "Removes filler words and false starts, and fixes punctuation and capitals, each time you pause.";

fn choice(__scope: &mut RenderScope, s: &Shared, destination: Destination) -> NodeHandle {
    let (a, b) = (s.clone(), s.clone());
    rsx! {
        Radio {
            name: "destination",
            label: destination.label(),
            description: description(destination),
            checked_fn: move || a.settings.with(|st| st.destination == destination),
            onchange: move || change(&b, |st| st.destination = destination),
        }
    }
}
