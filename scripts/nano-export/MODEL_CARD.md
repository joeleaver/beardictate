---
license: apache-2.0
language:
- en
pipeline_tag: automatic-speech-recognition
base_model: CohereLabs/cohere-transcribe-2.0-nano
base_model_relation: quantized
tags:
- onnx
- int8
- speech-recognition
---
# Cohere Transcribe 2 Nano, ONNX int8

An ONNX export of [Cohere Transcribe 2 Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano)
by Cohere and Cohere Labs, with its weights quantized to int8. It is the
model [beardictate](https://github.com/joeleaver/beardictate), a dictation
app, downloads when its user chooses Nano as the speech recognizer. The
original model is licensed under the Apache License 2.0, and so is this
export (`LICENSE`).

Exported from revision `5c711e69110b7a9759876fe2e1ad4d831ab7bdc8` of the
original. Only English has been checked.

## Files

| File | What it is |
|---|---|
| `encoder.int8.onnx` | The log-Mel frontend and the encoder, through to each decoder layer's cross-attention keys and values. Input `wav` `[1, n]`, 16 kHz mono f32. Outputs `cross_k`, `cross_v` `[4, 1, 8, s, 128]`. |
| `decoder.int8.onnx` | One decoder step with a self-attention cache. Inputs `tokens` `[b, t]` i64, `offset` (scalar i64: the cache's length minus 1), `self_k`, `self_v` `[4, b, 4, p, 128]`, `cross_k`, `cross_v`. Outputs `logits` `[b, 16384]` for the last position, `new_self_k`, `new_self_v`. |
| `vocab.txt` | The tokenizer's pieces, `id<TAB>piece` in id order: SentencePiece BPE with byte fallback. |

## Running it

The files are a model, not a transcriber: running them takes a decoding
loop around the decoder. The cache starts with one dummy slot (`p = 1`,
zeros), because ONNX Runtime refuses zero-length tensors; the mask always
hides it. To transcribe English with punctuation, feed the prompt
`▁ <|startofcontext|> <|startoftranscript|> <|pnc|> <|verbatim|> <|en|>`
(ids 13764, 7, 4, 5, 221, 62) and decode until `<|endoftext|>` (id 3).

beardictate's Rust decoder (MIT) is example code for all of it: greedy
and beam decoding, the tokenizer over `vocab.txt`, and a bias towards
special words: [`crates/bd-asr/src/nano/`](https://github.com/joeleaver/beardictate/tree/main/crates/bd-asr/src/nano)
in [joeleaver/beardictate](https://github.com/joeleaver/beardictate).

## How it was made

`torch.onnx.export` (opset 17) of the model re-expressed as these two
modules, reusing the transformers weights; the encoder's pointwise
convolutions become linear layers so quantization covers them. Then
`onnxruntime.quantization.quantize_dynamic` on the MatMul weights, QUInt8
(unsigned), one scale per tensor. The scripts are in beardictate's
repository, in
[`scripts/nano-export/`](https://github.com/joeleaver/beardictate/tree/main/scripts/nano-export).

The first upload (revision `89c36385adcf0d5e420acf8d5579579b2bcf6272`) had
signed weights (QInt8). On one Windows PC with an AMD Ryzen 7 7800X3D it
decoded nothing but ". . . ." while sherpa-onnx's own int8 models, which
have unsigned weights, worked there; unsigned weights put this export on
the same onnxruntime kernels as those.

Against the original in transformers (fp32), on LibriSpeech, the signed
export scored 1.49% word error on clean speech for both, 2.30% against
2.18% with fan noise at +5 dB, and 2.04% for both on far-field audio. The
unsigned export, decoded greedily against the signed one on 500 of those
clips, differs by at most 2 words in about 4,200: 0.24% against 0.19% on
clean speech, 0.58% against 0.53% with fan noise, and 0.23% for both on
far-field audio.
