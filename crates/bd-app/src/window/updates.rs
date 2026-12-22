//! The About page's updates: what the checker found, the buttons for it,
//! and whether it checks by itself.

use rinch::prelude::*;

use crate::models::size;
use crate::ui::{Shared, change};
use crate::update::{self, Phase};

fn describe(phase: &Phase) -> String {
    match phase {
        Phase::Idle => "Not checked for updates yet.".into(),
        Phase::Checking => "Checking for updates…".into(),
        Phase::UpToDate => "beardictate is up to date.".into(),
        Phase::Downloading {
            version,
            done,
            total,
        } => format!("Downloading {version}… {} of {}", size(*done), size(*total)),
        Phase::Ready { version } => {
            format!("Version {version} is ready to install.")
        }
        Phase::Manual { version } => format!(
            "Version {version} is available. This copy can\u{2019}t update itself, so download it from the website."
        ),
        Phase::Failed(e) => format!("Couldn\u{2019}t check for updates: {e}"),
    }
}

pub fn updates(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let phase = s.updates.phase;
    let note = s.updates.note.clone();
    let (check, ready, manual) = (s.updates.clone(), phase, phase);
    let (a, b) = (s.clone(), s.clone());
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 8px;",
            if let Some(n) = note.clone() {
                Text { size: "sm", {n} }
            }
            Text { {move || describe(&phase.get())} }
            Group {
                if matches!(ready.get(), Phase::Ready { .. }) {
                    Button { onclick: update::restart_to_update, "Restart to update" }
                }
                if matches!(manual.get(), Phase::Manual { .. }) {
                    Button { variant: "light", onclick: move || crate::ui::open_url(&update::page()), "Open download page" }
                }
                Button {
                    variant: "light",
                    disabled: {move || matches!(phase.get(), Phase::Checking | Phase::Downloading { .. })},
                    onclick: {let c = check.clone(); move || c.check_now()},
                    "Check for updates"
                }
            }
            Switch {
                label: "Keep beardictate up to date",
                description: "Downloads new versions and installs them when beardictate starts or has been idle for 30 minutes.",
                checked_fn: move || a.settings.with(|st| st.auto_update),
                onchange: move || change(&b, |st| st.auto_update = !st.auto_update),
            }
        }
    }
}
