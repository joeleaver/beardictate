//! The About page: the version, updates, what an alpha sends, and where the
//! settings file and the log are.

use rinch::prelude::*;

use super::news;
use super::updates::updates;
use crate::ui::{self, Shared};

pub(super) fn about(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let lines = [
        format!("Settings file: {}", s.paths.settings.display()),
        format!("Log file: {}", s.paths.log.display()),
    ];
    let log = s.paths.log.clone();
    let updates = updates(__scope, s);
    let notes = s.news;
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 18px;",
            Title { order: 3, "About" }
            Group {
                Text { {format!("Version {}", env!("CARGO_PKG_VERSION"))} }
                if crate::whats_new::current().is_some() {
                    Button { variant: "subtle", size: "xs", onclick: move || news::show_current(notes), "What\u{2019}s new" }
                }
            }
            {updates}
            if cfg!(feature = "alpha") {
                div { style: "display: flex; flex-direction: column; gap: 8px;",
                    // docs/telemetry.md says what is sent.
                    Text { size: "sm",
                        "While beardictate is in alpha, it sends the developer your recordings, the text, your settings (including special words), microphone names, errors and details about your computer. This is used to fix problems and train the tidying model. Nothing you say while beardictate is asleep is sent."
                    }
                    Group {
                        Button { variant: "light", size: "xs", onclick: move || ui::open_url(&format!("{}#alpha", crate::update::page())), "See everything that is sent" }
                    }
                }
            }
            div { style: "display: flex; flex-direction: column; gap: 8px;",
                for line in lines.clone() {
                    Text { size: "sm", color: "dimmed", {line} }
                }
                Group {
                    Button { variant: "light", size: "xs", onclick: move || ui::open_path(&log), "Open log" }
                }
            }
        }
    }
}
