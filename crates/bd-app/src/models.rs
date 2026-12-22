//! The model manager: the speech models dictation needs and the catalog's
//! cleanup models, what's on disk for each, and downloads and deletes on
//! worker threads. The settings window's Models page shows them; its
//! first-run card (`window/setup.rs`) the speech models still missing. The
//! engine hears when the set of downloaded models changes
//! (`Command::ModelsChanged`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use bd_pipeline::setup::{CleanupSource, SpeechRecognizer};
use bd_models::{Downloader, Error, Event, Manifest, ModelEntry, ModelKind, ModelStatus, Store};
use rinch::prelude::*;

use crate::engine::Command;

/// Progress reaches the UI at most this often.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);

/// What's on disk for one model, or what's being done to it.
#[derive(Debug, Clone, PartialEq)]
pub enum ModelState {
    Missing,
    /// An interrupted download: these bytes are kept, and Download resumes.
    Partial(u64),
    Installed,
    Downloading { done: u64, total: u64 },
    Deleting,
    Failed(String),
}

/// The cleanup models a user can download, smallest first.
pub fn catalog() -> Vec<&'static ModelEntry> {
    Manifest::builtin().of_kind(ModelKind::Cleanup).filter(|m| m.available).collect()
}

/// The models dictation can't start without: the VAD and `recognizer`'s.
pub fn speech(recognizer: SpeechRecognizer) -> Vec<&'static ModelEntry> {
    let manifest = Manifest::builtin();
    let chosen = recognizer.models().iter().filter_map(|id| manifest.get(id));
    manifest.models.iter().filter(|m| m.required && m.available).chain(chosen).collect()
}

/// What the app calls `recognizer`.
pub fn recognizer_name(recognizer: SpeechRecognizer) -> &'static str {
    match recognizer {
        SpeechRecognizer::Nemotron => "Nemotron Speech Streaming",
        SpeechRecognizer::Nano => "Cohere Transcribe 2 Nano",
    }
}

/// Every recognizer's models, whichever is chosen.
fn recognizers() -> impl Iterator<Item = &'static ModelEntry> {
    let manifest = Manifest::builtin();
    SpeechRecognizer::ALL.into_iter().flat_map(|r| r.models()).filter_map(|id| manifest.get(id))
}

/// Models earlier versions downloaded that nothing uses now (see
/// `retired` in the manifest).
pub fn retired() -> Vec<&'static ModelEntry> {
    Manifest::builtin().models.iter().filter(|m| m.retired).collect()
}

/// Every model the manager tracks: every recognizer's and the VAD, the
/// catalog, and the retired ones, to offer deleting.
fn tracked() -> impl Iterator<Item = &'static ModelEntry> {
    let required = Manifest::builtin().models.iter().filter(|m| m.required && m.available);
    required.chain(recognizers()).chain(catalog()).chain(retired())
}

/// The speech models `recognizer` needs not yet downloaded and verified.
pub fn missing_speech(recognizer: SpeechRecognizer, states: &HashMap<String, ModelState>) -> Vec<&'static ModelEntry> {
    speech(recognizer).into_iter().filter(|m| states.get(&m.id) != Some(&ModelState::Installed)).collect()
}

/// The model store `models_dir` names, or the default one.
pub fn store(models_dir: &str) -> Option<Store> {
    match models_dir.trim() {
        "" => Store::from_env().ok(),
        dir => Some(Store::at(dir)),
    }
}

fn on_disk(store: Option<&Store>, model: &ModelEntry) -> ModelState {
    match store.map(|s| s.status(model)) {
        Some(ModelStatus::Installed { .. }) => ModelState::Installed,
        Some(ModelStatus::Partial { bytes_present }) => ModelState::Partial(bytes_present),
        _ => ModelState::Missing,
    }
}

/// The model `cleanup` (a setting: "auto", "off", an id or a path) loads,
/// if it is a catalog model: "auto" is the recommended one if downloaded,
/// else the largest downloaded (as `setup::auto_cleanup_model` decides).
pub fn in_use(cleanup: &str, states: &HashMap<String, ModelState>) -> Option<String> {
    let installed = |id: &str| states.get(id) == Some(&ModelState::Installed);
    match cleanup {
        "auto" => {
            let catalog = catalog();
            let recommended = catalog.iter().find(|m| m.recommended && installed(&m.id));
            recommended.or_else(|| catalog.iter().rev().find(|m| installed(&m.id))).map(|m| m.id.clone())
        }
        id if installed(id) => Some(id.to_string()),
        _ => None,
    }
}

/// Whether there's a model to tidy with: the one `cleanup` (a setting)
/// names is downloaded, or is a file of the user's.
pub fn can_tidy(cleanup: &str, states: &HashMap<String, ModelState>) -> bool {
    matches!(CleanupSource::parse(cleanup), CleanupSource::File(_)) || in_use(cleanup, states).is_some()
}

/// Whether the cleanup model `cleanup` (a setting) names is told in its
/// prompt when to start a paragraph for a new topic, place or time. Bear's
/// prompt has no place for it. A .gguf file gets the default prompt.
pub fn told_about_topics(cleanup: &str, states: &HashMap<String, ModelState>) -> bool {
    let id = if cleanup == "auto" { in_use(cleanup, states) } else { Some(cleanup.to_string()) };
    let prompt = id
        .and_then(|id| Manifest::builtin().get(&id)?.cleanup.as_ref())
        .map_or(bd_cleanup::prompt::DEFAULT_TEMPLATE, |c| &c.prompt_template);
    prompt_has_topics(prompt)
}

/// Whether the prompt template `id` tells the model about topics: what the
/// Writing page offers (above) and what the engine asks for
/// (`engine/load.rs`) both follow it.
pub fn prompt_has_topics(id: &str) -> bool {
    bd_cleanup::prompt::template(id).is_none_or(|t| t.sections().iter().any(|(_, text)| text.contains("{style_rule}")))
}

/// Shared by the page's closures: cheap to clone, used on the UI thread.
#[derive(Clone)]
pub struct Models {
    pub states: Signal<HashMap<String, ModelState>>,
    cancels: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    downloader: Downloader,
}

impl Models {
    pub fn new(store: Option<&Store>) -> Models {
        let states = tracked().map(|m| (m.id.clone(), on_disk(store, m))).collect();
        Models { states: Signal::new(states), cancels: Arc::default(), downloader: Downloader::default() }
    }

    /// Reads the disk again (the models folder changed), leaving models
    /// being downloaded or deleted alone.
    pub fn refresh(&self, store: Option<&Store>) {
        self.states.update(|states| {
            for m in tracked() {
                let busy = matches!(states.get(&m.id), Some(ModelState::Downloading { .. } | ModelState::Deleting));
                if !busy {
                    states.insert(m.id.clone(), on_disk(store, m));
                }
            }
        });
    }

    /// Starts (or resumes) downloading `id` into `store`.
    pub fn download(&self, store: Store, id: &str) {
        let Some(model) = tracked().find(|m| m.id == id) else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_string(), cancel.clone());
        let total = model.total_size();
        self.states.update(|s| {
            s.insert(model.id.clone(), ModelState::Downloading { done: 0, total });
        });
        let (states, cancels, downloader) = (self.states, self.cancels.clone(), self.downloader.clone());
        let spawned = thread::Builder::new().name("bd-download".into()).spawn(move || {
            tracing::info!(model = %model.id, "downloading");
            let mut last = Instant::now() - PROGRESS_EVERY;
            let mut on_event = |event: &Event<'_>| {
                if let Event::Progress(p) = event
                    && last.elapsed() >= PROGRESS_EVERY
                {
                    last = Instant::now();
                    let (id, done) = (model.id.clone(), p.model_done);
                    states.update_send(move |s| {
                        s.insert(id, ModelState::Downloading { done, total });
                    });
                }
            };
            let result = downloader.download(&store, model, &cancel, &mut on_event);
            cancels.lock().unwrap_or_else(|e| e.into_inner()).remove(&model.id);
            let state = match result {
                Ok(()) => {
                    tracing::info!(model = %model.id, "downloaded");
                    ModelState::Installed
                }
                Err(Error::Cancelled) => on_disk(Some(&store), model),
                Err(e) => {
                    tracing::warn!(model = %model.id, "download failed: {e}");
                    ModelState::Failed(e.to_string())
                }
            };
            let id = model.id.clone();
            states.update_send(move |s| {
                s.insert(id, state);
            });
            rinch::run_on_main_thread(|| crate::engine_send(Command::ModelsChanged));
        });
        if let Err(e) = spawned {
            self.states.update(|s| {
                s.insert(id.to_string(), ModelState::Failed(e.to_string()));
            });
        }
    }

    /// Stops a download; what arrived is kept for a resume.
    pub fn cancel(&self, id: &str) {
        if let Some(flag) = self.cancels.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// Removes `id` from `store`, partial downloads included.
    pub fn delete(&self, store: Store, id: &str) {
        let id = id.to_string();
        self.states.update(|s| {
            s.insert(id.clone(), ModelState::Deleting);
        });
        let states = self.states;
        thread::spawn(move || {
            let state = match store.delete(&id) {
                Ok(()) => {
                    tracing::info!(model = %id, "deleted");
                    ModelState::Missing
                }
                Err(e) => ModelState::Failed(format!("couldn't delete: {e}")),
            };
            states.update_send(move |s| {
                s.insert(id, state);
            });
            rinch::run_on_main_thread(|| crate::engine_send(Command::ModelsChanged));
        });
    }
}

/// `recognizer`'s own models, without the VAD every recognizer shares.
pub fn recognizer_models(recognizer: SpeechRecognizer) -> Vec<&'static ModelEntry> {
    let manifest = Manifest::builtin();
    recognizer.models().iter().filter_map(|id| manifest.get(id)).collect()
}

/// One state for several models handled together (a recognizer and the
/// tagger it needs): busy if any is, installed only when all are, and the
/// bytes summed, counting an installed model whole.
pub fn combined(models: &[&ModelEntry], states: &HashMap<String, ModelState>) -> ModelState {
    let state = |m: &ModelEntry| states.get(&m.id).cloned().unwrap_or(ModelState::Missing);
    let all: Vec<ModelState> = models.iter().map(|m| state(m)).collect();
    if all.contains(&ModelState::Deleting) {
        return ModelState::Deleting;
    }
    let had = |m: &ModelEntry, s: &ModelState| match s {
        ModelState::Installed => m.total_size(),
        ModelState::Partial(bytes) => *bytes,
        ModelState::Downloading { done, .. } => *done,
        _ => 0,
    };
    let done: u64 = models.iter().zip(&all).map(|(m, s)| had(m, s)).sum();
    if all.iter().any(|s| matches!(s, ModelState::Downloading { .. })) {
        let total = models.iter().map(|m| m.total_size()).sum();
        return ModelState::Downloading { done, total };
    }
    if let Some(ModelState::Failed(why)) = all.iter().find(|s| matches!(s, ModelState::Failed(_))) {
        return ModelState::Failed(why.clone());
    }
    if all.iter().all(|s| *s == ModelState::Installed) {
        return ModelState::Installed;
    }
    if done > 0 { ModelState::Partial(done) } else { ModelState::Missing }
}

/// "2.3 GB", "610 MB".
pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000.0 { format!("{:.1} GB", mb / 1000.0) } else { format!("{mb:.0} MB") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_prefers_the_recommended_model() {
        let catalog = catalog();
        let recommended = catalog.iter().find(|m| m.recommended).expect("a recommended cleanup model").id.clone();
        let other = catalog.iter().find(|m| !m.recommended).expect("another cleanup model").id.clone();
        let mut states: HashMap<String, ModelState> =
            catalog.iter().map(|m| (m.id.clone(), ModelState::Missing)).collect();
        assert_eq!(in_use("auto", &states), None);
        states.insert(other.clone(), ModelState::Installed);
        assert_eq!(in_use("auto", &states), Some(other.clone()), "without the recommended one, what there is");
        states.insert(recommended.clone(), ModelState::Installed);
        assert_eq!(in_use("auto", &states), Some(recommended));
        assert_eq!(in_use(&other, &states), Some(other));
        assert_eq!(in_use("off", &states), None);
        assert_eq!(in_use("cleanup-gone-from-the-catalog", &states), None);
        assert_eq!(size(2_300_000_000), "2.3 GB");
        assert_eq!(size(610_000_000), "610 MB");
    }

    /// Bear's prompt can't be told about topics; the others' can, and a
    /// file's, whatever it's called.
    #[test]
    fn only_bear_isnt_told_about_topics() {
        let mut states: HashMap<String, ModelState> = HashMap::new();
        assert!(told_about_topics("auto", &states), "no model yet");
        for m in catalog() {
            let bear = m.cleanup.as_ref().is_some_and(|c| c.prompt_template.starts_with("bear-tags"));
            assert_eq!(told_about_topics(&m.id, &states), !bear, "{}", m.id);
        }
        assert!(told_about_topics("/models/bear.gguf", &states));
        let recommended = catalog().into_iter().find(|m| m.recommended).expect("a recommended cleanup model");
        states.insert(recommended.id.clone(), ModelState::Installed);
        assert_eq!(told_about_topics("auto", &states), told_about_topics(&recommended.id, &states));
    }

    #[test]
    fn a_model_downloaded_or_of_ones_own_can_tidy() {
        let id = catalog()[0].id.clone();
        let mut states = HashMap::from([(id.clone(), ModelState::Partial(5))]);
        assert!(!can_tidy("auto", &states) && !can_tidy(&id, &states));
        assert!(can_tidy("/models/mine.gguf", &states));
        states.insert(id.clone(), ModelState::Installed);
        assert!(can_tidy("auto", &states) && can_tidy(&id, &states));
        assert!(!can_tidy("cleanup-gone-from-the-catalog", &states));
    }

    #[test]
    fn speech_models_are_tracked_and_missing_until_installed() {
        let models = Models::new(None);
        for recognizer in SpeechRecognizer::ALL {
            let speech = speech(recognizer);
            let kinds: Vec<ModelKind> = speech.iter().map(|m| m.kind).collect();
            assert!(kinds.contains(&ModelKind::Asr) && kinds.contains(&ModelKind::Vad), "{recognizer:?}");
            let mut states = models.states.get();
            assert!(speech.iter().all(|m| states.contains_key(&m.id)));
            assert_eq!(missing_speech(recognizer, &states).len(), speech.len());
            for m in &speech {
                states.insert(m.id.clone(), ModelState::Installed);
            }
            assert!(missing_speech(recognizer, &states).is_empty());
        }
        // Each recognizer needs only its own models.
        let ids = |r| speech(r).into_iter().map(|m| m.id.as_str()).collect::<Vec<_>>();
        let (nemotron, nano) = (ids(SpeechRecognizer::Nemotron), ids(SpeechRecognizer::Nano));
        assert!(nano.contains(&"tagger-zipformer-small-audioset-int8") && !nemotron.contains(&"tagger-zipformer-small-audioset-int8"));
        assert!(!nano.iter().any(|id| id.contains("nemotron")));
    }

    #[test]
    fn a_recognizer_and_its_tagger_download_as_one() {
        let models = recognizer_models(SpeechRecognizer::Nano);
        let [nano, tagger] = models[..] else { panic!("{models:?}") };
        let (n, t) = (nano.total_size(), tagger.total_size());
        let with = |a: ModelState, b: ModelState| {
            let states = HashMap::from([(nano.id.clone(), a), (tagger.id.clone(), b)]);
            combined(&models, &states)
        };
        use ModelState::*;
        assert_eq!(with(Missing, Missing), Missing);
        assert_eq!(with(Installed, Installed), Installed);
        // Half there: resumable, the installed one counted whole.
        assert_eq!(with(Missing, Installed), Partial(t));
        assert_eq!(with(Partial(5), Installed), Partial(5 + t));
        assert_eq!(with(Downloading { done: 7, total: n }, Missing), Downloading { done: 7, total: n + t });
        assert_eq!(with(Installed, Failed("x".into())), Failed("x".into()));
        assert_eq!(with(Downloading { done: 7, total: n }, Failed("x".into())), Downloading { done: 7, total: n + t });
        assert_eq!(with(Deleting, Installed), Deleting);
    }
}
