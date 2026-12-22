//! Models › Tidying model: which model Tidy up uses, downloading and
//! deleting them, what it runs on, and a model file of the user's own.

use rinch::prelude::*;
use rinch::reactive::untracked;

use crate::models::{self, ModelState, catalog, in_use, size};
use crate::settings::TidyDevice;
use crate::ui::{Shared, change};

pub(super) fn tidying_model(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let devices: Vec<NodeHandle> = [TidyDevice::Auto, TidyDevice::Cpu].into_iter().map(|d| device(__scope, s, d)).collect();
    let rows: Vec<NodeHandle> = catalog().into_iter().map(|m| row(__scope, s, m)).collect();
    let own = own_file(__scope, s);
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 22px;",
            div { style: "display: flex; flex-direction: column; gap: 8px;",
                Text { style: "font-weight: 600;", "Tidying model" }
                Text { size: "sm", color: "dimmed", "Tidy up uses this model. It runs on your computer." }
                {rows}
            }
            div { style: "display: flex; flex-direction: column; gap: 8px;",
                Text { style: "font-weight: 600;", "Tidying model runs on" }
                {devices}
            }
            {own}
        }
    }
}

/// The path of a model file of the user's own. It's used at Enter or by the
/// button, not as it's typed: the model loads then.
fn own_file(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let settings = s.settings;
    let path = Signal::new(untracked(|| settings.with(|st| if st.cleanup.ends_with(".gguf") { st.cleanup.clone() } else { String::new() })));
    let unused = move || path.with(|p| !p.trim().is_empty() && settings.with(|st| st.cleanup != p.trim()));
    let s = s.clone();
    let set = move || {
        if untracked(unused) {
            change(&s, |st| st.cleanup = path.get().trim().to_string());
        }
    };
    let set_too = set.clone();
    rsx! {
        div { style: "display: flex; gap: 8px; align-items: flex-end;",
            div { style: "flex: 1; min-width: 0;",
                TextInput {
                    spellcheck: false,
                    label: "Your own tidying model (.gguf)",
                    placeholder: "/path/to/model.gguf",
                    value_fn: move || path.get(),
                    oninput: move |v: String| path.set(v),
                    onsubmit: set,
                }
            }
            Button { variant: "light", disabled: {move || !unused()}, onclick: set_too.clone(), "Use" }
        }
    }
}

/// Where the model runs: the graphics card, or the processor alone.
fn device(__scope: &mut RenderScope, s: &Shared, device: TidyDevice) -> NodeHandle {
    let (a, b) = (s.clone(), s.clone());
    let (label, description) = match device {
        TidyDevice::Auto => ("Automatic", "Uses your graphics card if you have one."),
        TidyDevice::Cpu => ("Processor only", "Try this if tidying is slow."),
    };
    rsx! {
        Radio {
            name: "tidy-device",
            label: label,
            description: description,
            checked_fn: move || a.settings.with(|st| st.tidy_device == device),
            onchange: move || change(&b, |st| st.tidy_device = device),
        }
    }
}

/// One catalog model: choose it, and download, cancel or delete it.
fn row(__scope: &mut RenderScope, s: &Shared, model: &'static bd_models::ModelEntry) -> NodeHandle {
    let id: &'static str = &model.id;
    let states = s.models.states;
    let state = move || states.with(|m| m.get(id).cloned().unwrap_or(ModelState::Missing));
    let details = format!(
        "{}{} · {}",
        if model.recommended { "Recommended · " } else { "" },
        size(model.total_size()),
        model.license
    );
    let (a, b, c, d, e) = (s.clone(), s.clone(), s.clone(), s.clone(), s.clone());
    let store = move |s: &Shared| models::store(&s.settings.with(|st| st.models_dir.clone()));
    rsx! {
        div { key: id, style: "display: flex; gap: 12px; align-items: center; padding: 10px 12px; border: 1px solid var(--rinch-color-default-border); border-radius: 8px;",
            div { style: "flex: 1; min-width: 0;",
                Radio {
                    name: "cleanup-model",
                    label: model.name.clone(),
                    description: details.clone(),
                    disabled: {move || state() != ModelState::Installed},
                    // The model that runs, which "auto" resolves to the recommended one.
                    checked_fn: {let a = a.clone(); move || in_use(&a.settings.with(|st| st.cleanup.clone()), &states.get()).as_deref() == Some(id)},
                    onchange: {let b = b.clone(); move || change(&b, |st| st.cleanup = id.to_string())},
                }
            }
            match state() {
                ModelState::Installed => {
                    // Follows the setting, which can change while this stays Installed.
                    let settings = c.settings;
                    // Signals and a &'static str: the closure is Copy.
                    let used = move || in_use(&settings.with(|st| st.cleanup.clone()), &states.get()).as_deref() == Some(id);
                    let c = c.clone();
                    div { style: "display: flex; gap: 8px; align-items: center;",
                        Text { size: "xs", color: "dimmed", {move || if used() { "In use" } else { "Downloaded" }} }
                        Button { variant: "subtle", color: "red", size: "xs", disabled: {move || in_use(&settings.with(|st| st.cleanup.clone()), &states.get()).as_deref() == Some(id)},
                            onclick: {let c = c.clone(); move || if let Some(st) = store(&c) { c.models.delete(st, id) }},
                            "Delete"
                        }
                    }
                }
                ModelState::Downloading { .. } => {
                    let d = d.clone();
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
                        Button { variant: "subtle", size: "xs", onclick: move || d.models.cancel(id), "Cancel" }
                    }
                }
                ModelState::Deleting => Text { size: "xs", color: "dimmed", "Deleting…" },
                other => {
                    let e = e.clone();
                    let (label, note) = match &other {
                        ModelState::Partial(bytes) => ("Resume", format!("{} downloaded", size(*bytes))),
                        ModelState::Failed(why) => ("Try again", why.clone()),
                        _ => ("Download", String::new()),
                    };
                    div { style: "display: flex; gap: 8px; align-items: center; max-width: 280px;",
                        Text { size: "xs", color: {if matches!(other, ModelState::Failed(_)) { "red" } else { "dimmed" }}, {note} }
                        Button { variant: "light", size: "xs",
                            onclick: move || if let Some(st) = store(&e) { e.models.download(st, id) },
                            {label}
                        }
                    }
                }
            }
        }
    }
}
