//! The tray menu, the hotkey, and keeping both in step with the engine.

use std::path::Path;

use crate::models::{self, Models};
use rinch::menu::Menu;
use rinch::prelude::*;
use rinch::reactive::{Effect, untracked};
use rinch::tray::TrayIconImage;

use crate::engine::{self, State, Status};
use crate::icon::{self, Taskbar};
use crate::settings::{Paths, Settings, TrayTheme};
use crate::{engine_send, tray};

/// State the UI shares between the menu, the effects and the window. The
/// signals are `Copy`; the rest is cheap to clone.
#[derive(Clone)]
pub struct Shared {
    pub paths: Paths,
    pub settings: Signal<Settings>,
    pub status: Signal<Status>,
    /// How the hotkey reads in the menu and tooltip.
    pub hotkey_text: Signal<String>,
    /// Why the shortcut isn't the one chosen, when the desktop keeps its own.
    pub hotkey_note: Signal<String>,
    /// The settings window's current section.
    pub section: Signal<Section>,
    /// The cleanup models: what's downloaded, downloads in progress.
    pub models: Models,
    /// The Microphone page: live level, gain in use, and the test.
    pub mic: MicView,
    pub updates: crate::update::Updates,
    /// "What's new" to show (see `whats_new.rs`); empty when not showing.
    pub news: Signal<Vec<crate::whats_new::Release>>,
    /// The window opened only to show "what's new": closing it hides the
    /// window again.
    pub news_opened_window: Signal<bool>,
    /// The sentence wait suggested from the user's pauses, in seconds, and
    /// how many pauses it's from (`engine/pauses.rs`).
    pub sentence_wait_suggested: Signal<(Option<f32>, usize)>,
}

/// What the engine reports about the microphone, for the Microphone page.
#[derive(Clone, Copy)]
pub struct MicView {
    /// RMS after gain, 0 to 1, ten times a second while the mic is open.
    pub level: Signal<f32>,
    /// The gain in use, as a factor.
    pub gain: Signal<f32>,
    /// Whether a test is on, set by the engine alone, so that the two agree
    /// (`window::mic_page` asks it for one).
    pub testing: Signal<bool>,
    /// The test's recent results: what was heard, and how loud (RMS).
    pub heard: Signal<Vec<(String, f32)>>,
}

/// The settings window's sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    General,
    Microphone,
    Recognition,
    Cleanup,
    Writing,
    Words,
    About,
}

impl Section {
    const ALL: [(Section, &'static str); 7] = [
        (Section::General, "general"),
        (Section::Microphone, "microphone"),
        (Section::Recognition, "recognition-model"),
        (Section::Cleanup, "post-processing"),
        (Section::Writing, "writing"),
        (Section::Words, "special-words"),
        (Section::About, "about"),
    ];

    fn key(self) -> &'static str {
        Self::ALL.iter().find(|(s, _)| *s == self).map_or("general", |(_, k)| k)
    }

    /// The section the window was last left on (General the first time).
    pub fn load(paths: &Paths) -> Section {
        let saved = std::fs::read_to_string(&paths.settings_section).unwrap_or_default();
        Self::ALL.iter().find(|(_, k)| *k == saved.trim()).map_or(Section::General, |(s, _)| *s)
    }

    /// Remembers it for the next time the window opens, this run or the next.
    pub fn save(self, paths: &Paths) {
        if let Some(dir) = paths.settings_section.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = std::fs::write(&paths.settings_section, self.key()) {
            tracing::warn!("remembering the settings section: {e}");
        }
    }
}

/// Changes the settings: saved at once, and sent to the engine.
pub fn change(s: &Shared, edit: impl FnOnce(&mut Settings)) {
    let current = untracked(|| s.settings.get());
    let mut new = current.clone();
    edit(&mut new);
    if new == current {
        return;
    }
    if let Err(e) = s.paths.save(&new) {
        tracing::warn!("saving settings: {e:#}");
    }
    s.settings.set(new.clone());
    engine_send(engine::Command::Apply(new));
}

impl Shared {
    pub fn new(paths: Paths, settings: Settings, updates: crate::update::Updates) -> Shared {
        let models = Models::new(models::store(&settings.models_dir).as_ref());
        Shared {
            section: Signal::new(Section::load(&paths)),
            paths,
            hotkey_text: Signal::new(readable(&settings.hotkey)),
            hotkey_note: Signal::new(String::new()),
            status: Signal::new(Status { state: State::Loading, detail: "Starting…".into(), since: None, voice: false, warning: None }),
            settings: Signal::new(settings),
            models,
            mic: MicView {
                level: Signal::new(0.0),
                gain: Signal::new(1.0),
                testing: Signal::new(false),
                heard: Signal::new(Vec::new()),
            },
            updates,
            news: Signal::new(Vec::new()),
            news_opened_window: Signal::new(false),
            sentence_wait_suggested: Signal::new((None, 0)),
        }
    }

    /// The engine's way back to the UI thread.
    pub fn bridge(&self) -> Bridge {
        Bridge { status: self.status, settings: self.settings, mic: self.mic, sentence_wait_suggested: self.sentence_wait_suggested }
    }
}

pub struct Bridge {
    status: Signal<Status>,
    settings: Signal<Settings>,
    mic: MicView,
    sentence_wait_suggested: Signal<(Option<f32>, usize)>,
}

impl engine::Ui for Bridge {
    fn status(&self, status: Status) {
        let signal = self.status;
        rinch::run_on_main_thread(move || signal.set(status));
    }

    fn settings_changed(&self, settings: Settings) {
        let signal = self.settings;
        rinch::run_on_main_thread(move || signal.set(settings));
    }

    fn meter(&self, level: f32) {
        self.mic.level.send(level);
    }

    fn gain(&self, gain: f32) {
        self.mic.gain.send(gain);
    }

    fn testing(&self, on: bool) {
        self.mic.testing.send(on);
    }

    fn act(&self, act: crate::menu::Act) {
        rinch::run_on_main_thread(move || {
            if let Some(s) = crate::shared() {
                crate::menu::perform(&s, act);
            }
        });
    }

    fn sentence_wait_suggested(&self, wait: Option<std::time::Duration>, pauses: usize) {
        let signal = self.sentence_wait_suggested;
        rinch::run_on_main_thread(move || signal.set((wait.map(|d| d.as_secs_f32()), pauses)));
    }

    fn heard(&self, text: String, level: f32) {
        self.mic.heard.update_send(move |h| {
            h.insert(0, (text, level));
            h.truncate(5);
        });
    }
}

pub fn tray_image(status: &Status, theme: TrayTheme) -> TrayIconImage {
    let rgba = icon::render(status.state, Taskbar::resolve(theme));
    TrayIconImage::from_rgba(rgba, icon::SIZE, icon::SIZE).expect("the icon is SIZE x SIZE RGBA")
}

/// The tray's tooltip. (The item's title, which Plasma sorts the tray by,
/// stays "beardictate", so the icon doesn't move as this changes.)
fn tooltip(status: &Status, hotkey: &str) -> String {
    let line = state_line(status, hotkey);
    match &status.warning {
        Some(warning) => format!("{line}\n\u{26A0} {}", warning.text()),
        None => line,
    }
}

fn state_line(status: &Status, hotkey: &str) -> String {
    match status.state {
        // "Loading Qwen3.5 4B…", "Switching to Gemma 4 E2B…".
        State::Loading => status.detail.clone(),
        State::Idle => format!("{hotkey} to dictate\n{}", status.detail),
        State::Asleep => format!("Asleep · say \u{201C}bear, wake up\u{201D} or press {hotkey}\n{}", status.detail),
        State::MicOff => "Microphone off · turn it on from this menu".into(),
        // Awake, the hotkey still sends it to sleep (`standby.rs`).
        State::Reconnecting if status.since.is_some() => format!("{} · press {hotkey} to sleep", status.detail),
        State::Reconnecting => format!("{} · press {hotkey} to try now", status.detail),
        State::Listening if status.voice => {
            let secs = status.since.map_or(0, |t| t.elapsed().as_secs());
            format!("Listening {}:{:02} · say \u{201C}bear, go to sleep\u{201D} or press {hotkey}\n{}", secs / 60, secs % 60, status.detail)
        }
        State::Listening => {
            let secs = status.since.map_or(0, |t| t.elapsed().as_secs());
            format!("Listening {}:{:02} · {hotkey} to stop\n{}", secs / 60, secs % 60, status.detail)
        }
        State::Cleaning => "Finishing the last sentences…".into(),
        State::NeedsYou => format!("Needs you: {}", status.detail),
    }
}

/// The tray's right-click menu for the current state.
pub fn tray_menu(shared: &Shared) -> Menu {
    crate::menu::tray(shared, crate::menu::entries(shared))
}

/// Opens a file in the user's default app for it.
pub fn open_path(path: &Path) {
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd").args(["/C", "start", ""]).arg(path).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(path).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(path).spawn();
    if let Err(e) = result {
        tracing::warn!("opening {}: {e}", path.display());
    }
}

/// Opens a web page in the default browser.
pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    let result = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let result = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Err(e) = result {
        tracing::warn!("opening {url}: {e}");
    }
}

/// Starts the effects that keep tray, settings and hotkey in step. Called
/// once, from the app's root component.
pub fn wire(shared: &Shared) {
    // State → icon, tooltip and menu.
    let s = shared.clone();
    Effect::new(move || {
        let status = s.status.get();
        let hotkey = s.hotkey_text.get();
        let theme = s.settings.with(|st| st.tray_theme);
        // An update ready to install adds a menu item.
        let _ = s.updates.phase.get();
        let Some(tray) = tray() else { return };
        let _ = tray.set_icon(&tray_image(&status, theme));
        let _ = tray.set_tooltip(tooltip(&status, &hotkey));
        // The menu reads signals of its own; build it untracked so this
        // effect follows the state alone.
        let s = s.clone();
        untracked(move || {
            tray.set_menu(Some(tray_menu(&s)));
        });
    });

    // Opening a page of models reads the models folder again, to catch
    // downloads made with `bd models download` or a changed folder.
    let s = shared.clone();
    Effect::new(move || {
        let dir = s.settings.with(|st| st.models_dir.clone());
        if matches!(s.section.get(), Section::Recognition | Section::Cleanup) {
            untracked(|| s.models.refresh(models::store(&dir).as_ref()));
        }
    });

    // While listening, the tooltip's clock ticks.
    fn tick(s: Shared) {
        set_timeout(1000, move || {
            let status = s.status.get();
            if status.state == State::Listening
                && let Some(tray) = tray()
            {
                let _ = tray.set_tooltip(tooltip(&status, &s.hotkey_text.get()));
            }
            tick(s);
        });
    }
    tick(shared.clone());

    // The automatic update checks follow the setting.
    let s = shared.clone();
    Effect::new(move || {
        let auto = s.settings.with(|st| st.auto_update);
        s.updates.set_auto(auto);
    });

    crate::hotkey_wiring::wire_hotkey(shared);
}

/// A shortcut as people write it: `Ctrl+Backquote` is `Ctrl+\``.
pub fn readable(shortcut: &str) -> String {
    shortcut.replace("Backquote", "`")
}

/// Every binding is at least two keys (DESIGN.md "Hotkey").
pub fn check_hotkey(shortcut: &str) -> Result<(), &'static str> {
    let keys = shortcut.split('+').filter(|k| !k.trim().is_empty()).count();
    if keys < 2 { Err("use at least two keys, e.g. Ctrl+Alt+Space") } else { Ok(()) }
}

pub fn is_listening(shared: &Shared) -> bool {
    shared.status.get().state == State::Listening
}

/// The settings window's big button: what it says, and whether it turns
/// the microphone on rather than toggling dictation.
pub fn main_button(shared: &Shared) -> (&'static str, bool) {
    let status = shared.status.get();
    match (status.state, status.voice) {
        (State::Loading, _) => ("Loading…", false),
        (State::MicOff, _) => ("Turn microphone on", true),
        (State::Reconnecting, _) if status.since.is_some() => ("Go to sleep", false),
        (State::Reconnecting, _) => ("Try the microphone now", false),
        (State::Listening, true) => ("Go to sleep", false),
        (State::Asleep, _) => ("Wake up", false),
        (State::Listening, false) => ("Stop dictating", false),
        _ => ("Start dictating", false),
    }
}

/// The status window's first line: the same as the tooltip.
pub fn status_line(shared: &Shared) -> String {
    tooltip(&shared.status.get(), &shared.hotkey_text.get())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_need_two_keys() {
        assert!(check_hotkey("Ctrl+Alt+Space").is_ok());
        assert!(check_hotkey("Super+D").is_ok());
        assert!(check_hotkey("RightCtrl").is_err());
        assert!(check_hotkey("F9").is_err());
        assert_eq!(readable("Ctrl+Backquote"), "Ctrl+`");
    }

    #[test]
    fn tooltips_say_what_to_do() {
        let idle = Status { state: State::Idle, detail: "Post-processing: Qwen3 4B".into(), since: None, voice: false, warning: None };
        assert_eq!(tooltip(&idle, "Ctrl+Alt+Space"), "Ctrl+Alt+Space to dictate\nPost-processing: Qwen3 4B");
        let asleep = Status { state: State::Reconnecting, detail: "Reopening".into(), voice: true, ..idle.clone() };
        assert!(tooltip(&asleep, "F9").contains("press F9 to try now"));
        let awake = Status { since: Some(std::time::Instant::now()), ..asleep };
        assert!(tooltip(&awake, "F9").contains("press F9 to sleep"));
        let quiet = Status { warning: Some(engine::Warning::Quiet), ..idle.clone() };
        assert!(tooltip(&quiet, "Ctrl+Alt+Space").contains("\n\u{26A0} Your microphone is quiet"));
        let taken = Status { warning: Some(engine::Warning::ShortcutTaken("Ctrl+Space".into())), ..idle };
        assert!(tooltip(&taken, "Ctrl+Space").contains("Another program is using Ctrl+Space"));
        assert_eq!(crate::menu::shorten("abcdef", 4), "abc…");
    }
}
