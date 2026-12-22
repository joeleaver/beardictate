//! The Models page: the speech model, the tidying model and what it runs
//! on, and earlier versions' models to delete.

use rinch::prelude::*;

use super::old_models::old_models;
use super::speech_model::speech_model;
use super::tidying_model::tidying_model;
use crate::engine::{Problem, State, Status};
use crate::ui::{Shared, capitalized};

pub(super) fn models_page(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let status = s.status;
    let speech = speech_model(__scope, s);
    let tidying = tidying_model(__scope, s);
    let old = old_models(__scope, s);
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 22px;",
            Title { order: 3, "Models" }
            if status.with(|st| loading_note(st).is_some()) {
                Text { size: "sm", {move || status.with(loading_note).unwrap_or_default()} }
            }
            {speech}
            {tidying}
            {old}
        }
    }
}

/// What the page says of loading the models: that they're loading, or why
/// they didn't. (Not downloaded, the setup card above says so.)
fn loading_note(status: &Status) -> Option<String> {
    matches!(status.state, State::Loading | State::NeedsYou(Problem::Load)).then(|| capitalized(&status.detail))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Press;

    #[test]
    fn only_a_load_or_its_failure_is_said() {
        let note = |state| loading_note(&Status { state, detail: "no such file".into(), since: None, voice: true, press: Press::Nothing, mic: false, warning: None });
        assert_eq!(note(State::Loading).as_deref(), Some("No such file"));
        assert_eq!(note(State::NeedsYou(Problem::Load)).as_deref(), Some("No such file"));
        for state in [State::NeedsYou(Problem::NotDownloaded), State::NeedsYou(Problem::Typing), State::Idle, State::Listening, State::Asleep] {
            assert_eq!(note(state), None, "{state:?}");
        }
    }
}
