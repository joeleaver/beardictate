# Exporting Cohere Transcribe 2 Nano

How `asr-cohere-transcribe-2-nano-uint8` (`crates/bd-models/manifest.toml`)
was made: an ONNX export of [Cohere Transcribe 2 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano)
(Apache 2.0) with unsigned int8 weights, run by `bd_asr::NanoAsr`
(`crates/bd-asr/src/nano/`). The research behind it is in
`docs/research/2026-12-nano-decoder.md`.

- `nano_torch.py`: the model re-expressed as two exportable modules, the
  encoder (with the log-Mel frontend) and one cached decoder step.
- `export.py <model dir> <out dir>`: exports both, quantizes them to int8,
  and writes `vocab.txt` (`vocab.py`).
- `check.py <model dir> <file.wav>...`: the modules against transformers.

## Steps

1. Download the original at revision
   `5c711e69110b7a9759876fe2e1ad4d831ab7bdc8`:
   `hf download CohereLabs/cohere-transcribe-2.0-nano --revision 5c711e69110b7a9759876fe2e1ad4d831ab7bdc8 --local-dir <model dir>`.
2. In a Python environment with torch 2.13, transformers 5.28 (a build
   with `cohere_asr_v2`), onnx 1.23, onnxruntime 1.32 and soundfile, run
   `python export.py <model dir> <out dir>` from this folder. It takes
   about 2 minutes and 8 GB of memory. With those versions it gives
   exactly the hosted files (same sha256), checked 2026-12-15 against
   Hugging Face commit `ba0b7503` (unsigned weights; the signed ones of
   commit `89c36385`, 0.1.26's, came from `QuantType.QInt8`).
3. Optionally `python check.py <model dir> some.wav` on a few clips.
4. The model's files are `encoder.int8.onnx`, `decoder.int8.onnx` and
   `vocab.txt`. Hosted on Hugging Face as
   `joeleaver/cohere-transcribe-2-nano-onnx`, with the model card in
   `MODEL_CARD.md`. A new export gets a new manifest id, sizes and
   hashes.
