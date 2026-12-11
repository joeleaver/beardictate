//! The non-speech gate: sherpa-onnx's zipformer-small AudioSet tagger
//! (k2-fsa, from icefall). An utterance is speech when the likeliest of
//! AudioSet's speech classes reaches a threshold. Nano writes words for
//! sounds that aren't speech (a cough, a door) more readily than Nemotron
//! does; the gate drops those before they're decoded.
//! (docs/research/2026-12-nonspeech-gate.md.)

use std::path::Path;

use bd_core::SAMPLE_RATE;
use sherpa_onnx::{AudioTagging, AudioTaggingConfig, AudioTaggingModelConfig, OfflineZipformerAudioTaggingModelConfig};

use crate::{AsrError, existing};

/// AudioSet's classes that are someone speaking, by display name.
const SPEECH: &[&str] = &[
    "Speech",
    "Male speech, man speaking",
    "Female speech, woman speaking",
    "Child speech, kid speaking",
    "Conversation",
    "Narration, monologue",
    "Babbling",
    "Speech synthesizer",
    "Whispering",
];

/// AudioSet's 527 classes: all are scored, so none of the speech ones is cut.
const CLASSES: i32 = 527;

pub(crate) struct Tagger {
    tagger: AudioTagging,
}

impl Tagger {
    /// Loads `model.int8.onnx` and `class_labels_indices.csv` from `dir`.
    pub(crate) fn load(dir: &Path, threads: usize) -> Result<Self, AsrError> {
        let config = AudioTaggingConfig {
            model: AudioTaggingModelConfig {
                zipformer: OfflineZipformerAudioTaggingModelConfig { model: Some(existing(&dir.join("model.int8.onnx"))?) },
                num_threads: i32::try_from(threads.max(1)).map_err(|_| AsrError::InvalidConfig("too many threads".into()))?,
                ..Default::default()
            },
            labels: Some(existing(&dir.join("class_labels_indices.csv"))?),
            top_k: CLASSES,
        };
        let tagger = AudioTagging::create(&config).ok_or(AsrError::CreateFailed("audio tagger"))?;
        Ok(Self { tagger })
    }

    /// How likely `audio` is someone speaking: the likeliest speech class.
    pub(crate) fn speech(&self, audio: &[f32]) -> f32 {
        let stream = self.tagger.create_stream();
        stream.accept_waveform(SAMPLE_RATE as i32, audio);
        self.tagger
            .compute(&stream, CLASSES)
            .iter()
            .filter(|e| SPEECH.contains(&e.name.as_str()))
            .map(|e| e.prob)
            .fold(0.0, f32::max)
    }
}
