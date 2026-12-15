//! Nano's two ONNX graphs, through ONNX Runtime. The encoder takes 16 kHz
//! audio (its own frontend inside) and gives each decoder layer's
//! cross-attention keys and values; the decoder takes new tokens and its
//! self-attention cache, and gives the last position's logits and the cache
//! grown by those tokens. Our export (`scripts/nano-export/`).

use std::path::Path;

use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::{DynValue, Tensor};

use super::decode::Decoder;
use super::runtime;
use crate::{AsrError, existing};

const LAYERS: usize = 4;
const KV_HEADS: usize = 4;
const HEAD_DIM: usize = 128;

/// The encoder and decoder sessions.
pub(crate) struct Model {
    encoder: Session,
    decoder: Session,
    vocab: usize,
}

/// One stream's audio as the decoder attends to it: kept as ONNX Runtime
/// values, so each step passes them without a copy.
pub(crate) struct Heard {
    k: DynValue,
    v: DynValue,
}

/// The self-attention cache of a batch of hypotheses: `[layers, rows,
/// heads, positions, 128]`, position 0 the decoder's always-masked slot.
pub(crate) struct Cache {
    rows: usize,
    positions: usize,
    k: Vec<f32>,
    v: Vec<f32>,
}

impl Cache {
    fn empty() -> Self {
        let n = LAYERS * KV_HEADS * HEAD_DIM;
        Self { rows: 1, positions: 1, k: vec![0.0; n], v: vec![0.0; n] }
    }

    /// Rows `rows` of the cache, in that order.
    fn select(self, rows: &[usize]) -> Self {
        let row = KV_HEADS * self.positions * HEAD_DIM;
        let mut k = Vec::with_capacity(LAYERS * rows.len() * row);
        let mut v = Vec::with_capacity(LAYERS * rows.len() * row);
        for l in 0..LAYERS {
            for &r in rows {
                let o = (l * self.rows + r) * row;
                k.extend_from_slice(&self.k[o..o + row]);
                v.extend_from_slice(&self.v[o..o + row]);
            }
        }
        Self { rows: rows.len(), positions: self.positions, k, v }
    }
}

fn session(env: &Environment, path: &Path, threads: usize) -> Result<Session, AsrError> {
    let path = existing(path)?;
    let fail = |e: &dyn std::fmt::Display| AsrError::Onnx(format!("loading {path}: {e}"));
    let mut builder = Session::builder(env).map_err(|e| fail(&e))?;
    builder = builder.with_optimization_level(GraphOptimizationLevel::Level3).map_err(|e| fail(&e))?;
    builder = builder.with_intra_threads(threads).map_err(|e| fail(&e))?;
    builder = builder.with_inter_threads(1).map_err(|e| fail(&e))?;
    builder.commit_from_file(&path).map_err(|e| fail(&e))
}

fn onnx(e: ort::Error) -> AsrError {
    AsrError::Onnx(e.to_string())
}

impl Model {
    /// Loads `encoder.int8.onnx` and `decoder.int8.onnx` from `dir`, each
    /// on `threads` threads; `vocab` is the vocabulary's size.
    pub(crate) fn load(dir: &Path, threads: usize, vocab: usize) -> Result<Self, AsrError> {
        let env = runtime::environment()?;
        let encoder = session(&env, &dir.join("encoder.int8.onnx"), threads)?;
        let decoder = session(&env, &dir.join("decoder.int8.onnx"), threads)?;
        Ok(Self { encoder, decoder, vocab })
    }

    /// Encodes 16 kHz mono `audio`.
    pub(crate) fn encode(&mut self, audio: &[f32]) -> Result<Heard, AsrError> {
        let wav = Tensor::from_array(([1usize, audio.len()], audio.to_vec())).map_err(onnx)?;
        let mut out = self.encoder.run(ort::inputs!["wav" => wav]).map_err(onnx)?;
        let missing = |name: &str| AsrError::Onnx(format!("Nano's encoder gave no {name}"));
        let k = out.remove("cross_k").ok_or_else(|| missing("cross_k"))?;
        let v = out.remove("cross_v").ok_or_else(|| missing("cross_v"))?;
        Ok(Heard { k, v })
    }

    /// The decoder, attending to `heard`.
    pub(crate) fn decoder<'a>(&'a mut self, heard: &'a Heard) -> Run<'a> {
        Run { decoder: &mut self.decoder, heard, vocab: self.vocab }
    }
}

impl Heard {
    /// The mean magnitude of the keys and of the values.
    pub(crate) fn mean_abs(&self) -> Result<(f32, f32), AsrError> {
        let mean = |v: &DynValue| -> Result<f32, AsrError> {
            let (_, x) = v.try_extract_tensor::<f32>().map_err(onnx)?;
            Ok(x.iter().map(|x| x.abs()).sum::<f32>() / x.len().max(1) as f32)
        };
        Ok((mean(&self.k)?, mean(&self.v)?))
    }
}

/// The decoder over one stream's audio.
pub(crate) struct Run<'a> {
    decoder: &'a mut Session,
    heard: &'a Heard,
    vocab: usize,
}

impl Run<'_> {
    /// Feeds `tokens` (a row of `width` each) after `cache`.
    fn feed(&mut self, tokens: Vec<i64>, width: usize, cache: Cache) -> Result<(Vec<f32>, Cache), AsrError> {
        let rows = cache.rows;
        let shape = [LAYERS, rows, KV_HEADS, cache.positions, HEAD_DIM];
        let out = self
            .decoder
            .run(ort::inputs![
                "tokens" => Tensor::from_array(([rows, width], tokens)).map_err(onnx)?,
                "offset" => Tensor::from_array(((), vec![cache.positions as i64 - 1])).map_err(onnx)?,
                "self_k" => Tensor::from_array((shape, cache.k)).map_err(onnx)?,
                "self_v" => Tensor::from_array((shape, cache.v)).map_err(onnx)?,
                "cross_k" => &self.heard.k,
                "cross_v" => &self.heard.v,
            ])
            .map_err(onnx)?;
        let (_, logits) = out["logits"].try_extract_tensor::<f32>().map_err(onnx)?;
        let (_, k) = out["new_self_k"].try_extract_tensor::<f32>().map_err(onnx)?;
        let (_, v) = out["new_self_v"].try_extract_tensor::<f32>().map_err(onnx)?;
        if logits.len() != rows * self.vocab {
            return Err(AsrError::Onnx(format!("Nano's decoder gave {} logits for {rows} rows of {}", logits.len(), self.vocab)));
        }
        let cache = Cache { rows, positions: cache.positions + width, k: k.to_vec(), v: v.to_vec() };
        Ok((logits.to_vec(), cache))
    }
}

impl Decoder for Run<'_> {
    type Cache = Cache;

    fn start(&mut self, tokens: &[u32]) -> Result<(Vec<f32>, Cache), AsrError> {
        self.feed(tokens.iter().map(|&t| i64::from(t)).collect(), tokens.len(), Cache::empty())
    }

    fn step(&mut self, cache: Cache, rows: &[usize], tokens: &[u32]) -> Result<(Vec<f32>, Cache), AsrError> {
        self.feed(tokens.iter().map(|&t| i64::from(t)).collect(), 1, cache.select(rows))
    }
}
