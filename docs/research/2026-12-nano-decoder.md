# Cohere Transcribe 2 Nano with our own decoder (2026-12-09)

Measurement and prototype only; no app code changed. This follows
[2026-12-cohere-transcribe-2.md](2026-12-cohere-transcribe-2.md), which ruled
Nano out as a replacement for Nemotron on three counts: it can't be biased
towards special words, it writes words on non-speech that gets past the VAD,
and its end-of-clip full stop says nothing about whether a sentence ended.
The question here: if we run Nano ourselves (ONNX Runtime from Rust, as the
app already ships) and own the decoding loop, do those weaknesses go away?

**Verdict: neither hotkey mode nor always listening, yet; Nano alone does not
replace Nemotron.** Owning the loop fixes special words outright and gives a
better sentence-end signal than Nemotron's. It does not fix non-speech, and
non-speech is the reason Nano can't decide alone what was said.
- **Special words: fixed.** A prefix-trie bias in the beam takes Nano from
  14 to 70 of 88 names alone, and to 75 of 88 after Bear (today's chain:
  39 and 51). It put no name into 500 LibriSpeech clips, and LibriSpeech's
  word error rate stays within 0.1 points.
- **Non-speech: not fixed.** No decoder confidence separates non-speech
  from short real speech. At no loss of real speech, the best rule rejects
  4 of the 25 ESC-50 clips that pass the VAD and come out with text.
- **Sentence ends: better than Nemotron.** The probability of `.`/`?`/`!`
  after the last word, at the same 71 of 87 real ends Nemotron finds, makes
  9 false ends in 34 mid-sentence pauses against Nemotron's 16.
- **Runtime: works.** Int8 ONNX of 515 MB, 0.8–1.2 GB of RAM, text
  identical to transformers on 199 of 200 clean clips in fp32, and about
  0.1 s per sentence on 8 desktop cores (beam 4 with special words: median
  120 ms, 367 ms for a 28 s clip).
- **Hotkey mode** is the nearer fit: the user decides when speech happens,
  so non-speech matters less. What still stands in the way is that a
  hotkey hold still has non-speech in it (breath, keyboard, room noise
  between words), and Nano writes text on it where Nemotron writes none.
  That would need a separate speech/non-speech check, which is not
  measured here. **Always listening** is ruled out by non-speech.
- **What this does make possible:** the hybrid the earlier report
  recommended (Nemotron types live, Nano re-decodes each finished sentence)
  can now bias Nano directly with the trie, instead of aligning Nemotron's
  hotwords into Nano's text afterwards, and can use Nano's end probability
  as a second opinion on sentence ends.

## What was built

All of it is outside the repo, in `/mnt/data/cohere-eval/nd/`.

- **Export.** `scripts/nano_torch.py` re-expresses the model for export:
  the mel frontend as convolutions (STFT kernels as a conv1d), the encoder
  with an explicit attention mask, and a decoder step that takes and returns
  its own key/value cache. `scripts/export.py` writes `encoder.onnx`
  (audio → cross-attention keys and values for all 4 decoder layers) and
  `decoder.onnx` (tokens + cache → last logits + new cache). Opset 17,
  `torch.onnx.export` without dynamo.
- **Two export snags.** ONNX Runtime refuses zero-length tensors, so the
  cache starts with one dummy slot that the mask always hides. The
  encoder's pointwise convolutions had to become `Linear` layers, or
  dynamic int8 quantization skips them (the int8 encoder was only a third
  smaller before).
- **Int8.** `onnxruntime.quantization.quantize_dynamic`, MatMul weights,
  QInt8, per tensor. Per-channel was also tried.
- **Runtime.** `rs/` (`nanod`, about 540 lines of Rust over the `ort`
  crate, 2.0.0-rc.12, loading the app's own `libonnxruntime.so` 1.28.2):
  frontend in ONNX, greedy and beam decoding, special-word trie, and a JSON
  line per clip with the decoder's confidence numbers.

## Runtime check

**Same text as transformers?** fp32 ONNX against transformers fp32 (vocab
sets on the CPU, LibriSpeech on the GPU in bf16).

| | vocab (32) | LibriSpeech clean (200) | fan noise +5 dB (200) | far (100) |
|---|---|---|---|---|
| fp32 ONNX, identical texts | 31 | 199 | 195 | 66 of 68 run |
| int8 ONNX, identical texts | 18 | 172 | 165 | 77 |
| int8 ONNX, word difference from transformers | — | 0.34% | 0.38% | 0.23% |

- **Int8 changes words, not accuracy.** Against the true transcripts, the
  int8 build scores 1.49% / 2.30% / 2.04% word error on clean / fan / far
  LibriSpeech; transformers scored 1.49% / 2.18% / 2.04%. On the vocab sets
  it finds 14 of 88 names against fp32's 12. Its differences are on the
  names, which neither build gets right.
- **The drift comes from the encoder.** An fp32 encoder with a per-channel
  int8 decoder matches transformers on 31 of 32 vocab clips. Per-channel on
  both scores like per-tensor (1.41% / 2.30% / 2.14%), so per-tensor is
  the build measured below.

**Size and memory**

| Build | Files | Peak RAM (max RSS, whole process) |
|---|---|---|
| fp32 | 1.47 GB encoder + 369 MB decoder | 2.8–3.1 GB |
| int8 | 372 MB encoder + 143 MB decoder = 515 MB | 0.76 GB (vocab clips), 1.16 GB (LibriSpeech, up to 35 s) |
| int8, beam 4 + special words | same | 1.08–1.13 GB |

The earlier transformers-based Rust port needed 3.0–3.2 GB.

## Speed

Int8 ONNX through `nanod`, 8 threads pinned to 8 cores of a desktop Ryzen 9
9950X3D (32 threads), on vocab clips (31, median 3.9 s of audio) and
LibriSpeech clean (200, median 5.8 s, longest 28.4 s). Time is the encoder
plus the whole decode, per clip, with the first (warm-up) clip dropped.
Each run started at a 1-minute load average below 10.

| Decoding | load at start → end | vocab: median / max ms | LibriSpeech: median / max ms | 28.4 s clip | real-time factor (LibriSpeech) |
|---|---|---|---|---|---|
| greedy | 9.2 → 10.7 | 88 / 120 | 108 / 372 | 265 ms | 0.015 |
| beam 4 | 9.3 → 14.0 | 104 / 198 | 129 / 595 | 377 ms | 0.020 |
| beam 4 + special words | 9.6 → 12.0 | 100 / 134 | 120 / 436 | 367 ms | 0.018 |

- **About half the time is the encoder** (median 46–61 ms), half the
  decoder (38–65 ms). Biasing costs nothing measurable over plain beam 4.
- **Against transformers on the CPU** (earlier report, fp32, load 5–7):
  174 ms median for 2.5 s segments and 1,223 ms for a 19.5 s clip. The int8
  ONNX build takes 3 to 7 times less time per second of audio.
- The maxima are single clips, not the longest ones; the machine was shared,
  so they are probably other load.

## (a) Special words

**How the bias works.** The listed words are tokenized into a prefix trie.
At each beam step, a hypothesis that is inside a listed word, or could start
one, gets a bonus for each trie token it takes. A word's bonus is shared
over its tokens (14 per word, so a 4-token name gets 3.5 per token). If the
hypothesis leaves the word unfinished, the bonus it had collected is taken
back, so half a name gains nothing. Once a word is complete, the same word
earns nothing again until another word has started, which guards against
"Claude Claude Claude". The trie's candidates join the beam's top-k, so a
name the model ranks low can still be tried.

**88 names: 22 names × 2 synthetic voices × near and far.** Bear is
`cleanup-bear-gemma-4-e2b-v4-q4_0` through `bd eval` with the names in each
case, as in the earlier report.

| Chain | recognizer alone | after Bear |
|---|---|---|
| Nemotron + hotwords (today's chain, earlier report) | 39 / 88 | 51 / 88 |
| Nano + Nemotron's words aligned in (earlier report's hybrid) | 43 / 88 | 65 / 88 |
| Nano int8, greedy, no bias | 14 / 88 | 53 / 88 |
| Nano int8, beam 4, no bias | 15 / 88 | — |
| **Nano int8, beam 4, bias 14 per word** | **70 / 88** | **75 / 88** |

Word error rate on the same clips, biased: 4.8–10.8% alone (unbiased
22.9–27.7%), 4.8–7.2% after Bear.

**Settings tried** (int8, vocab sets and LibriSpeech clean)

| Beam | Bonus | Names / 88 | LibriSpeech clean WER | Names put into LibriSpeech |
|---|---|---|---|---|
| 1 | none | 14 | 1.49% | 0 |
| 1 | 1.5 per token | 33 | — | — |
| 1 | 3 per token | 62 | — | — |
| 1 | 4.5 per token | 68 | — | — |
| 1 | 10 per word | 58 | 1.53% | 0 |
| 4 | 1.5 per token | 35 | — | — |
| 4 | 3 per token | 63 | 1.56% | 0 |
| 4 | 4.5 per token | 77 | 1.61% | **1** ("Seraphine" for "Saturday") |
| 4 | 4.5 per token, only where the token's log-prob ≥ −8 | 68 | 1.61% | 0 |
| 4 | 10 per word | 59 | 1.56% | 0 |
| 4 | 14 per word | **70** | 1.56% | 0 |
| 4 | 14 per word, log-prob ≥ −8 | 66 | 1.61% | 0 |

- **Per word, not per token.** A flat bonus per token favours long names;
  4.5 per token got 77 names but put "Seraphine" into one LibriSpeech clip,
  the same clip in all three LibriSpeech conditions. Sharing 14 over each
  word's tokens gets 70 with none.
- **No names put into ordinary speech.** With beam 4 and 14 per word, none
  of the 22 names appeared in 500 LibriSpeech clips (clean, fan noise, far).
  Word error 1.56% / 2.28% / 2.14% against 1.49% / 2.30% / 2.04% unbiased.
- **The repeat guard holds.** Across the 32 vocab clips, the biased output
  has one name occurrence more than the reference, and no doubled words.
- **Bear still helps**, from 70 to 75: what's left after biasing is mostly
  near-spellings that Bear's sounds-alike respelling restores.

## (b) Non-speech

The decoder's own numbers per clip: average and minimum token log-prob,
probability of ending at once, probability of `<|nospeech|>` first, and the
probability of an empty transcript (Nano says "nothing" as `▁` then end, so
that is p(`▁`) × p(end | `▁`)).

**Clips.** Non-speech: the 34 ESC-50 clips that pass the app's VAD (Nano
int8 writes text on 25 of them), the other 86 ESC-50 clips (text on 3), and
29 clips of silence and synthetic noise (none). Real speech: 906 clips on
which Nano wrote text: 500 LibriSpeech, 32 vocab, and 374 testers'
segments from telemetry, including slices of quiet (below −50 dBFS) and
distant (−50 to −38 dBFS) speech.

| Rule (reject the clip when…) | real speech lost (of 906) | non-speech rejected (of 25) |
|---|---|---|
| p(end at once) or p(`<|nospeech|>`) high | — (both near 0 on everything) | 0 |
| average token log-prob below any threshold that loses no speech | 0 | 0 |
| minimum token log-prob, same | 0 | 0 |
| p(empty) > 0.059 | 0 | 2 |
| p(empty) > 0.001 | 9 | 21 |
| 4 words or fewer and p(empty) > 0.02 | 0 | 4 |
| 4 words or fewer and p(empty) > 0.005 | 1 | 11 |
| 4 words or fewer and p(empty) > 0.002 | 1 | 14 |

- **Confidence doesn't tell non-speech from short speech.** Nano's short
  outputs on non-speech ("Yeah.", "Oh.") are as confident as real short
  replies. The only signal with any use, p(empty), costs real short
  utterances as soon as it rejects much non-speech.
- **Testers' segments where Parakeet heard nothing** (22): Nano wrote text
  on all 22, 15 of them filler only ("um", "hmm"), 7 with 42 real words
  between them.
- **So:** Nano can't be the one that decides whether anything was said.
  Nemotron writes text on 2 of the 34 VAD-passing clips.

## (c) Sentence ends

121 pairs of testers' segments split by a pause of 0.6–8 s, labelled END or
CONT by a separate agent from Parakeet's words with the final punctuation
removed (87 END, 34 CONT, 9 unsure and dropped; a new sample, since the
earlier report's labels were deleted with its data). Nano decodes segment A
alone. Its signal is the probability, at the step after the last word, that
the next token is `.`, `?` or `!`.

| Signal | real ends marked END (of 87) | mid-sentence pauses marked END (of 34) |
|---|---|---|
| Nemotron live (its text ends in `. ? !` at the pause) | 71 | 16 |
| Nano's text ends in `. ? !` | 84 | 29 |
| Nano p(`. ? !`) ≥ 0.9 | 77 | 14 |
| **Nano p(`. ? !`) ≥ 0.972 (same real ends as Nemotron)** | **71** | **9** |
| Nano p(`. ? !`) ≥ 0.99 | 59 | 6 |
| Nano p(`. ? !`) ≥ 0.999 | 21 | 4 |

- **The probability is a usable signal; the text isn't.** The full stop
  Nano writes is almost always there (84 of 87, 29 of 34), as before. The
  probability behind it separates ends from pauses with an AUC of 0.81. At
  Nemotron's recall it halves the false ends.
- **Comparing `.` with `,` instead** (the share of end punctuation against
  a comma) is no better: AUC 0.77, 10 false ends at the same recall.
- This is on segment A's audio alone, as the app would have it at the
  pause, but with the whole segment decoded at once rather than streamed.

## Not measured / caveats

- **Laptop speed.** Speed above is on a desktop (Ryzen 9 9950X3D, Zen 5),
  pinned to 8 cores. NICO-TOP (Ryzen 7 6800H) was not measured.
- **Windows.** Only the Linux build of `libonnxruntime` was used.
- **A non-speech check for hotkey mode** (a small speech/non-speech
  classifier, or Nemotron as the gate) is what hotkey mode would need; not
  built or measured.
- **Small sets.** 88 names in synthetic voices, 34 VAD-passing non-speech
  clips, 121 labelled pauses. Differences of a few clips are within noise.
- **Tester audio** was fetched for this run, kept out of the repo, and
  deleted afterwards. Figures here are aggregates.
