//! Loading the models into a pipeline, and the pipeline settings that change
//! without loading.

use anyhow::Result;
use bd_cleanup::GpuLayers;
use bd_models::Store;
use bd_pipeline::setup::{self, CleanupOptions, CleanupSource};
use bd_pipeline::{Parts, Pipeline, PipelineConfig, Recognizer};

use std::sync::Arc;
use std::time::Instant;

use serde_json::json;

use super::loader::Load;
use super::{Loaded, Ui, Worker};

/// Models being loaded.
pub(super) struct Loading {
    pub load: Load,
    /// Always listening is to be awake after: it was when the load started,
    /// or the microphone was turned on meanwhile. It goes with the load, so
    /// one that fails wakes nothing later.
    pub wake: bool,
}

/// Loads the models into a pipeline, on the loader's thread: [`load`], or a
/// test's own.
pub(super) type Loader = Arc<dyn Fn(&Settings, f32) -> Result<Loaded> + Send + Sync>;

use crate::settings::{Settings, TidyDevice, vocabulary};

/// Why loading stopped on first run. The settings window is open with its
/// download card then, so this needs no notification.
pub(super) const NOT_DOWNLOADED: &str = "Download the speech model in Settings";

/// Loads every model and starts a pipeline. Runs on its own thread.
pub(super) fn load(settings: &Settings, gain: f32) -> Result<Loaded> {
    let store = match settings.models_dir.trim() {
        "" => Store::from_env()?,
        dir => Store::at(dir),
    };
    if crate::models::speech(settings.recognizer).iter().any(|m| !bd_pipeline::setup::installed(&store, m)) {
        anyhow::bail!(NOT_DOWNLOADED);
    }
    let segmenter = setup::load_segmenter(&store)?;
    let hotwords = vocabulary(&settings.live().special_words).hotwords();
    let asr = Recognizer::Live(setup::load_streaming_asr(&store, settings.recognizer, &hotwords, settings.hotword_boost)?);
    tracing::info!(destination = ?settings.destination, tidy = settings.tidy, recognizer = settings.recognizer.key(), "speech loaded");
    let source = if settings.tidy { CleanupSource::parse(&settings.cleanup) } else { CleanupSource::Off };
    let cleanup = setup::load_cleanup(&source, &cleanup_options(settings), &store)?;
    let name = cleanup.as_ref().map_or_else(|| "off".to_string(), |c| c.name.clone());
    let template = cleanup.as_ref().map(|c| c.template.clone());
    let info = cleanup.as_ref().and_then(|c| c.info.clone());
    if let Some(c) = &cleanup {
        tracing::info!("{}", c.description);
    }
    let config = pipeline_config(settings, template.as_deref(), gain);
    let parts = Parts {
        segmenter: Box::new(segmenter),
        asr,
        cleanup: cleanup.map(|c| Box::new(c.engine) as _),
        focus: Some(focus_probe()),
        by_hand: Some(hands_probe()),
    };
    let pipeline = Pipeline::spawn(parts, config).map_err(|e| anyhow::anyhow!(e))?;
    Ok(Loaded { pipeline, recognizer: settings.recognizer, cleanup: name, template, info })
}

/// The `load` telemetry event: what loaded and how, or why it didn't.
fn note_load(settings: &Settings, loaded: &Result<Loaded>, started: Instant) {
    let load_ms = crate::telemetry::ms(started.elapsed());
    crate::telemetry::record("load", None, || {
        let (cleanup, template, info, error) = match loaded {
            Ok(l) => ((l.template.is_some()).then(|| l.cleanup.clone()), l.template.clone(), l.info.as_ref(), None),
            Err(e) => (None, None, None, Some(format!("{e:#}"))),
        };
        json!({
            "destination": settings.destination,
            "tidy": settings.tidy,
            "asr": settings.recognizer.key(),
            "cleanup": cleanup,
            "template": template,
            "gpu_layers": info.map(|i| i.gpu_layers),
            "n_layer": info.map(|i| i.n_layer),
            "n_ctx": info.map(|i| i.n_ctx),
            "threads": info.map(|i| i.threads),
            "load_ms": load_ms,
            "error": error,
        })
    });
}

/// How the tidying model runs: on the graphics card if there is one, unless
/// the settings say the processor.
fn cleanup_options(settings: &Settings) -> CleanupOptions {
    let gpu_layers = match settings.tidy_device {
        TidyDevice::Auto => GpuLayers::Auto,
        TidyDevice::Cpu => GpuLayers::None,
    };
    CleanupOptions { gpu_layers, ..CleanupOptions::default() }
}

/// Which app has the focus, for the pipeline to start a new passage when
/// that changes: the executable's name, lowercased.
fn focus_probe() -> bd_pipeline::FocusProbe {
    let mut probe = bd_platform::FocusProbe::new();
    Box::new(move || probe.current().map(|app| app.exe_name.to_lowercase()))
}

/// What the user did by hand between two utterances, for the pipeline to
/// know whether the next goes on the same line.
fn hands_probe() -> bd_pipeline::HandsProbe {
    let mut probe = bd_platform::HandsProbe::new();
    Box::new(move || match probe.since() {
        bd_platform::Hands::Moved => bd_pipeline::Hands::Moved,
        bd_platform::Hands::Still => bd_pipeline::Hands::Still,
        bd_platform::Hands::Unknown => bd_pipeline::Hands::Unknown,
    })
}

/// The pipeline settings, for the cleanup model whose prompt is `template`
/// (`None` for no model), with `gain` the microphone gain to start from.
pub(super) fn pipeline_config(settings: &Settings, template: Option<&str>, gain: f32) -> PipelineConfig {
    let mut live = settings.live();
    // A model that's never told about topics would only be let add breaks
    // nobody asked for. The setting is hidden then, and kept.
    live.style.topic_paragraphs &= template.is_none_or(crate::models::prompt_has_topics);
    PipelineConfig {
        style: live.style,
        commands: live.commands,
        vocabulary: vocabulary(&live.special_words),
        hotword_boost: live.hotword_boost,
        blank_line_paragraphs: live.blank_line_paragraphs,
        voice_wake: live.voice_wake,
        pause_paragraph: live.pause_paragraph,
        input_gain: gain,
        microphone: settings.microphone.clone(),
        auto_gain: live.auto_gain,
        drop_far_voices: true,
        pad: live.pad,
        list_mode: live.list_mode,
        case_mode: live.case_mode,
        sentence_wait: live.sentence_wait,
        ..PipelineConfig::default()
    }
}

/// What the tooltip says of the cleanup model that's loaded, or "off".
fn tidying(name: &str) -> String {
    format!("Tidying: {name}")
}

/// The cleanup model `settings` will load, by name; `None` for none.
fn cleanup_label(settings: &Settings) -> Option<String> {
    let manifest = bd_models::Manifest::builtin();
    if !settings.tidy {
        return None;
    }
    match settings.cleanup.as_str() {
        "off" => None,
        "auto" => {
            let store = crate::models::store(&settings.models_dir)?;
            setup::auto_cleanup_model(&store).map(|m| m.name.clone())
        }
        id if !id.ends_with(".gguf") => manifest.get(id).map(|m| m.name.clone()),
        path => std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()),
    }
}

impl<U: Ui> Worker<U> {
    /// The model to name when the settings' models load: the speech model if
    /// it's the one that changed, else the cleanup model, if there's one.
    fn what_loads(&self) -> Option<String> {
        let loaded_before = !self.cleanup_name.is_empty();
        if loaded_before && self.settings.recognizer != self.recognizer {
            return Some(crate::models::recognizer_name(self.settings.recognizer).to_string());
        }
        cleanup_label(&self.settings)
    }

    /// What a change of models that waits for the dictation to end will do.
    pub(super) fn loads_when_idle(&self) -> String {
        match self.what_loads() {
            Some(name) => format!("{name} loads when you stop dictating"),
            None if self.cleanup_name != tidying("off") => "Tidy up turns off when you stop dictating".into(),
            None => "The speech model loads again when you stop dictating".into(),
        }
    }

    pub(super) fn start_load(&mut self) {
        self.loading_detail = match self.what_loads() {
            Some(name) => format!("Loading {name}…"),
            None => "Loading the speech model…".into(),
        };
        let settings = self.settings.clone();
        let gain = self.starting_gain();
        self.gain = gain;
        let load = self.loader.clone();
        self.begin_load(move |old| {
            Load::spawn(old, move || {
                let started = Instant::now();
                let loaded = load(&settings, gain);
                note_load(&settings, &loaded, started);
                loaded.map_err(|e| format!("{e:#}"))
            })
        });
    }

    /// Starts a load: `start` does, given the pipeline there was, which is to
    /// be gone before anything is loaded. Awake, it's woken after; a load
    /// restarted before its end is still to wake it, or not.
    pub(super) fn begin_load(&mut self, start: impl FnOnce(Option<Pipeline>) -> Load) {
        self.reload_when_idle = false;
        self.load_error = None;
        // What the old pipeline has said already counts: it may have woken,
        // or gone to sleep.
        self.catch_up();
        let wake = self.is_awake();
        // Dropping the old pipeline joins its threads, the cleanup model's
        // too, which frees its models: before the load starts, as two copies
        // may not fit. They first finish what was being said, or in the pad
        // the batch the cleanup model is on, which can take many seconds. So
        // the loader drops it (`loader.rs`), not the engine: that would miss
        // the hotkey and take the microphone for stalled. From here it gets
        // no audio, and nothing takes its events, so nothing it still
        // finishes is typed or shown.
        // (Or what the last loader got no thread to free.)
        let old = self.pipeline.take().or_else(|| self.unfreed.take());
        self.ending = 0;
        // Nothing the old one was told is answered now.
        (self.asked, self.resuming) = (None, false);
        self.forget_suspended();
        self.listening_since = None;
        self.loading = Some(Loading { load: start(old), wake });
        self.publish();
    }

    /// Whether always listening wakes once the models now loading have;
    /// nothing when none are.
    pub(super) fn wake_after_load(&mut self, wake: bool) {
        if let Some(loading) = self.loading.as_mut() {
            loading.wake = wake;
        }
    }

    /// Dictating: typing what it hears, or about to (the pipeline has been
    /// told and hasn't said so yet), or to be once the models have loaded.
    pub(super) fn is_awake(&self) -> bool {
        let now = self.asked.unwrap_or(self.listening_since.is_some());
        self.loading.as_ref().map_or(now, |l| l.wake)
    }

    pub(super) fn on_loaded(&mut self, loaded: Result<Loaded, String>) {
        if let Some(loading) = self.loading.as_mut() {
            self.unfreed = loading.load.unfreed.take();
        }
        if std::mem::take(&mut self.reload_after_load) {
            // Loaded with settings that changed meanwhile: load anew, which
            // frees it like any other.
            self.pipeline = loaded.ok().map(|l| l.pipeline);
            return self.start_load();
        }
        // Until it's done here the state is still loading, whatever publishes
        // meanwhile: nobody sees it off or asleep on the way to awake.
        let was_awake = self.loading.as_ref().is_some_and(|l| l.wake);
        let mut wake = false;
        match loaded {
            Ok(l) => {
                tracing::info!(cleanup = %l.cleanup, "models loaded");
                self.cleanup_name = tidying(&l.cleanup);
                self.recognizer = l.recognizer;
                self.cleanup_template = l.template;
                // Settings changed while loading reach it now.
                l.pipeline.reconfigure(self.live_config());
                if self.testing {
                    l.pipeline.set_testing(true);
                }
                self.pipeline = Some(l.pipeline);
                // The first load after starting: dictation comes on, in either
                // mode. Later loads (a settings change) keep what was.
                let starting = std::mem::take(&mut self.start_on_load);
                if starting && self.settings.voice_wake {
                    self.record_mic(true);
                }
                if self.wants_standby() {
                    wake = was_awake || starting;
                    self.stand_by(wake);
                } else if starting
                    && !self.settings.voice_wake
                {
                    self.start_or_say();
                }
            }
            Err(e) => {
                if e != NOT_DOWNLOADED {
                    self.notifier.notify("load", "beardictate can't start", &e);
                }
                self.load_error = Some(e);
            }
        }
        self.loading = None;
        if wake && self.standby {
            // The pipeline has been told, and says so (`Event::Woke`) a
            // little later; it was told before any audio, so it's awake for
            // all it hears. (Not in standby, the microphone didn't open or is
            // away: mic_recover.rs wakes it.)
            self.set_listening();
        }
        self.publish();
        // A load that failed hears nothing until another is asked for.
        self.end_unheard_test();
    }
}
