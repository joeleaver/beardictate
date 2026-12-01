//! The Microphone page: which microphone, how loud it's coming in, its gain
//! (learned from your speech or set by hand), and a test that shows what
//! was heard without typing anything.

use rinch::prelude::*;
use rinch::reactive::{Effect, untracked};

use crate::engine::{Command, State, Status, Warning};
use crate::ui::{Section, Shared, change};

/// The Select value standing for "no particular microphone".
const DEFAULT_MIC: &str = "(default)";

const WARNING_STYLE: &str = "padding: 10px 12px; border-radius: 8px; background: #fbefd0; color: #5c4300; border: 1px solid #e0a800;";

/// dBFS for an RMS level.
fn db(level: f32) -> f32 {
    20.0 * level.max(1e-6).log10()
}

/// What the banner at the top of the page says about the microphone, if
/// anything: it's being reconnected, it's quiet, or it sends no sound.
/// Also on the bear and in the tray: Windows may silence the notification.
fn mic_banner(st: &Status) -> Option<String> {
    match (&st.warning, st.state) {
        (_, State::Reconnecting) => Some(st.detail.clone()),
        (Some(w @ (Warning::Quiet | Warning::Silent)), _) => Some(format!("{}.", w.text())),
        _ => None,
    }
}

/// Where a level sits on the meter, 0 to 100 (-60 dBFS to 0).
fn meter_pct(level: f32) -> f32 {
    ((db(level) + 60.0) / 60.0 * 100.0).clamp(0.0, 100.0)
}

/// Ends the test, if one is on, so dictation types again. Asked of the engine
/// whatever the page shows: it may be about to show one.
pub fn end_test() {
    crate::engine_send(Command::MicTest(false));
}

/// The test ends with the page: left for another section, or built anew.
/// (The window going out of sight: [`super::hide`].)
pub(super) fn ends_on_leaving(scope: &mut RenderScope, section: Signal<Section>) {
    Effect::new(move || {
        if section.get() != Section::Microphone {
            end_test();
        }
    });
    scope.on_cleanup(end_test);
}

/// The test's button: starts the test, or stops it, as the engine has it
/// (a second click before the page has heard of the first stops what it
/// started). Only on the page as it's shown: a click that comes after the
/// window was hidden, or the page left, would start a test nobody sees.
pub(super) fn click_test(section: Signal<Section>) -> bool {
    if !super::is_shown() || untracked(|| section.get()) != Section::Microphone {
        return false;
    }
    crate::engine_send(Command::ToggleMicTest);
    true
}

pub fn microphone(__scope: &mut RenderScope, s: &Shared) -> NodeHandle {
    let mut data = vec![SelectOption::new(DEFAULT_MIC, "System default")];
    match bd_audio::list_input_devices() {
        Ok(devices) => data.extend(devices.into_iter().map(|d| SelectOption::new(d.name.clone(), d.name))),
        Err(e) => tracing::warn!("listing microphones: {e}"),
    }
    let mic = s.mic;
    let settings = s.settings;
    let section = s.section;
    ends_on_leaving(__scope, section);
    let status = s.status;
    let manual_db = Signal::new(f64::from(s.settings.with(|st| st.mic_gain_db)));
    let (s1, s2, s3, s4, s5, s6) = (s.clone(), s.clone(), s.clone(), s.clone(), s.clone(), s.clone());
    rsx! {
        div { style: "display: flex; flex-direction: column; gap: 18px;",
            Title { order: 3, "Microphone" }
            div { style: {move || if status.with(|st| mic_banner(st).is_some()) { WARNING_STYLE.to_string() } else { "display: none;".to_string() }},
                Text { size: "sm", {move || status.with(|st| mic_banner(st).map(|t| format!("\u{26A0} {t}")).unwrap_or_default())} }
            }
            Select {
                label: "Microphone",
                data: data,
                value_fn: move || s1.settings.with(|st| if st.microphone.is_empty() { DEFAULT_MIC.to_string() } else { st.microphone.clone() }),
                onchange: move |v: String| change(&s2, |st| st.microphone = if v == DEFAULT_MIC { String::new() } else { v }),
            }
            div { style: "display: flex; flex-direction: column; gap: 6px;",
                div { style: "display: flex; justify-content: space-between; align-items: baseline;",
                    Text { style: "font-weight: 600;", "Input level" }
                    Text { size: "sm", color: "dimmed", {move || format!("{:.0} dBFS", db(mic.level.get()))} }
                }
                // Too quiet below -40 dBFS, good to -12, too loud past -6.
                div { style: "position: relative; height: 12px; border-radius: 6px; overflow: hidden; background: linear-gradient(to right, #f1c4c4 0%, #f1c4c4 33%, #c9ecd2 33%, #c9ecd2 80%, #f6e1b5 80%, #f6e1b5 90%, #f1c4c4 90%);",
                    div { style: {move || format!("height: 100%; width: {:.0}%; background: rgba(36, 89, 184, 0.75); transition: width 80ms linear;", meter_pct(mic.level.get()))} }
                }
                div { style: "display: flex; justify-content: space-between; font-size: 11px; color: var(--rinch-color-dimmed);",
                    span { "too quiet" } span { "good" } span { "too loud" }
                }
                Text { size: "xs", color: "dimmed", "Speak normally: the bar should sit in the green. It moves while the microphone is open (dictating, always listening, or during a test)." }
            }
            div { style: "display: flex; flex-direction: column; gap: 8px;",
                Switch {
                    label: "Adjust the gain automatically",
                    description: "Learns from what you say, like a call app, and keeps it there; silence and background noise don't change it.",
                    checked_fn: move || s3.settings.with(|st| st.auto_gain),
                    onchange: move || change(&s4, |st| st.auto_gain = !st.auto_gain),
                }
                if settings.with(|st| st.auto_gain) {
                    Text { size: "sm", color: "dimmed", {move || format!("Gain now: +{:.0} dB", db(mic.gain.get()))} }
                } else {
                    div { style: "display: flex; flex-direction: column; gap: 4px;",
                        div { style: "display: flex; justify-content: space-between;",
                            Text { size: "sm", "Gain" }
                            Text { size: "sm", color: "dimmed", {move || format!("+{:.0} dB", manual_db.get())} }
                        }
                        Slider {
                            min: Some(0.0),
                            max: Some(30.0),
                            step: Some(1.0),
                            value_signal: Some(manual_db),
                            onchange: {let s = s5.clone(); move |v: f64| {
                                manual_db.set(v);
                                change(&s, |st| st.mic_gain_db = v as f32);
                            }},
                        }
                    }
                }
            }
            div { style: "display: flex; flex-direction: column; gap: 8px; padding-top: 14px; border-top: 1px solid var(--rinch-color-default-border);",
                Group {
                    Button {
                        variant: {move || if mic.testing.get() { "filled" } else { "light" }},
                        onclick: move || {
                            if click_test(section) && !untracked(|| mic.testing.get()) {
                                mic.heard.set(Vec::new());
                            }
                        },
                        {move || if mic.testing.get() { "Stop the test" } else { "Test the microphone" }}
                    }
                    Text { size: "sm", color: "dimmed", {move || if mic.testing.get() { "Say a sentence or two. Nothing is typed while testing." } else { "" }} }
                }
                for (i, (text, level)) in mic.heard.get().into_iter().enumerate() {
                    let shown = if text.trim().is_empty() { "(nothing recognized)".to_string() } else { text.clone() };
                    div { key: format!("{i}:{text}"), style: "display: flex; gap: 10px; align-items: baseline;",
                        Text { size: "xs", color: "dimmed", style: "width: 64px; flex: none;", {format!("{:.0} dBFS", db(level))} }
                        Text { size: "sm", {shown} }
                    }
                }
            }
            Switch {
                label: "Keep the microphone open between dictations",
                description: "When Always listening is off: your first word is never clipped, but the desktop shows the microphone as in use all the time.",
                checked_fn: move || s6.settings.with(|st| st.keep_mic_open),
                onchange: {let s = s6.clone(); move || change(&s, |st| st.keep_mic_open = !st.keep_mic_open)},
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_says_what_is_wrong_with_the_microphone() {
        let ok = Status { state: State::Asleep, detail: String::new(), since: None, voice: true, warning: None };
        assert_eq!(mic_banner(&ok), None);
        let silent = Status { warning: Some(Warning::Silent), ..ok.clone() };
        assert!(mic_banner(&silent).is_some_and(|t| t.contains("sends no sound")));
        let reopening = Status { state: State::Reconnecting, detail: "reopening it…".into(), ..ok.clone() };
        assert_eq!(mic_banner(&reopening).as_deref(), Some("reopening it…"));
        let clipboard = Status { warning: Some(Warning::Clipboard(3)), ..ok };
        assert_eq!(mic_banner(&clipboard), None, "not a microphone problem");
    }
}
