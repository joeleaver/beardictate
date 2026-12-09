# Cohere Transcribe 2 vs Nemotron streaming (2026-12-09)

Measurement only; no app code changed. Question: should beardictate use
Cohere Transcribe 2 (`CohereLabs/cohere-transcribe-2.0`, 2B) or Transcribe 2
Nano (`-nano`, 450M) as its recognizer, or as a second pass over finished
sentences, next to Nemotron Speech Streaming 0.6B 1120 ms int8 (beam search,
hotwords; built with `--features nemotron-hotwords`)?

**Recommendation: no to replacing Nemotron, and yes to prototyping a hybrid
with Nano, gated by Nemotron.** In the hybrid, Nemotron types live as now. When a
sentence is handed to the tidy step, Cohere re-decodes that sentence's audio,
Nemotron's hotword special words are aligned into Cohere's text, and Bear
tidies the result.
- **Gains:** better words on distant and noisy microphones (about a third to
  a quarter of Nemotron's errors), and more special words through the whole
  chain (67 of 88 against 51 of 88).
- **Risks it avoids:** Cohere invents words on non-speech that gets past the
  VAD, and Cohere's end-of-clip punctuation is no use as a sentence-end
  signal. Running only on sentences Nemotron already typed avoids both.
- **Still open:** whether a Rust runtime is fast enough on a laptop CPU (see
  "Runtime" and "Speed"; not yet measured on a laptop).
- **Why Nano, not 2B.** The Rust port has no GPU backend and no
  quantization, so 2B would need 13.5 GB of RAM. Nano needs 3 GB and gets
  most of 2B's gain: 65 of 88 special words against 67, and 10.1% against
  6.0% on testers' far slice, where Nemotron gets 18.9%.

## Test sets

- **Vocab:** the 8 sentences with 22 invented names (`eval/vocab`), read by
  Piper ryan and Piper lessac, near and far-field (4 × 22 = 88 names).
- **LibriSpeech:** the 200 test-clean clips from the Granite eval, the same
  clips with fan noise at 5 dB SNR, and 100 far-field copies. The far-field
  copies have a synthetic room (RT60 0.7 s, reverb at 2× the direct energy),
  are 24 dB quieter, and have fan noise at 15 dB SNR.
- **ESC-50:** 120 non-speech clips, and the 34 of them that pass the app's
  Silero VAD.
- **Testers' audio** (telemetry: the two active testers since 2026-11-15, plus
  older history from two installs; test installs
  excluded; kept in the scratchpad and deleted afterwards). The samples:
  - 80 random segments;
  - a far slice of 30 segments at ≤ −38 dBFS, judged by level only (reverb
    was not estimated);
  - 119 pairs of consecutive segments split by a 0.6–8 s pause;
  - 84 segments Nemotron typed nothing for;
  - 116 segments below −50 dBFS;
  - 100 segments from the 2026-10-20 always-listening room recording;
  - 10 segments the speaker then scratched.
- **Reference for testers' audio.** Nobody listened to these clips. The
  reference is Parakeet TDT 0.6B v3 fp32 and Granite Speech 5.0 2B: two
  recognizers outside the comparison, both offline.
  - "Agreed refs" are the segments where both give the same words after
    normalization (47 of 80, 13 of 30).
  - "Closer voter" scores every segment against whichever voter is closer.
    It favours offline models, Cohere included.
- **Nemotron's live text is not the reference baseline.** The `transcribed`
  text in telemetry often covers more speech than the uploaded clip (26 words
  against 52 on one segment), so Nemotron was re-run on the same clips with
  `bd file`.
- Cohere ran through transformers (git main, 5.28.0.dev0), bf16 on an RX
  9070 (ROCm 7.1), and fp32 on 8 pinned CPU cores, decoding greedily in
  verbatim mode with `language="en"`.

## Accuracy

| Word error rate | Nemotron | Nano | 2B |
|---|---|---|---|
| LibriSpeech clean (200) | 2.68% | 1.49% | 1.20% |
| LibriSpeech + fan 5 dB | 3.81% | 2.18% | 1.77% |
| LibriSpeech far-field (100) | 6.09% | 2.04% | 1.53% |
| Testers, agreed refs (47 segs, 468 words) | 0.00% | 0.85% | 0.85% |
| Testers, all 80, closer voter | 4.42% | 3.18% | 3.18% |
| Testers' far slice, agreed refs (13 segs) | 6.72% | 4.48% | 1.49% |
| Testers' far slice, all 30, closer voter | 18.9% | 10.1% | 6.0% |
| Quiet segments (< −50 dBFS, 116), closer voter | 29.4% | 17.5% | 14.0% |

- **Near-mic dictation:** all three are close. On the easy segments both
  voters agree on, Nemotron makes no errors.
- **Distant or quiet audio:** this is where Cohere wins, both on testers'
  far slice and on the synthetic far-field set.
- **Punctuation:** all three got every mark on the vocab sentences right
  (F1 1.00). Without a human reference, punctuation on testers' audio could
  not be scored.

### Special words (88 names: 22 × 2 voices × near/far)

Bear is `cleanup-bear-gemma-4-e2b-v4-q4_0` through `bd eval`, with the names
passed in each case: `bd eval` cases don't carry names, so this needed a
three-line local patch, built and then reverted.

| Chain | recognizer alone | after Bear |
|---|---|---|
| Nemotron, no hotwords (vocab-ryan only) | 1 / 22 | 10 / 22 |
| Nemotron + hotwords (today's chain) | 39 / 88 | 51 / 88 |
| Cohere 2B | 16 / 88 | 60 / 88 |
| Cohere Nano | 12 / 88 | 55 / 88 |
| (c) 2B + Nemotron's special words aligned in | 43 / 88 | **67 / 88** |
| (c) Nano + Nemotron's special words aligned in | 43 / 88 | 65 / 88 |

- **What Bear does with each recognizer's mistakes.** Cohere mishears a
  name as a near-spelling ("Calith", "Dravic", "Holomere"), which Bear's
  sounds-alike respelling restores. Nemotron's misses are more often real
  words ("only in import Vera", "spell right"), which Bear can't restore.
- **Hotwords measured here:** 9–10 of 22 per set (DESIGN says 12–13 on
  NICO-TOP).
- **No names put into ordinary speech.** With all 22 names listed, neither
  chain put a name into LibriSpeech's 200 clips, before or after Bear.
- **Route (c), the sidecar**, is
  `/mnt/data/cohere-eval/scripts/sidecar.py`: about 50 lines of difflib
  alignment, applied wherever Nemotron's text has a listed word.

## Words from noise and silence

| | Nemotron | Nano | 2B |
|---|---|---|---|
| ESC-50 non-speech (120 clips), clips with text | 2 | 6 | 8 |
| ESC-50 clips that pass the app's VAD (34), clips with text | 2 (2 words) | 27 (61 words) | 27 (52 words) |
| Digital silence, white noise −70/−60/−50 dB, synthetic fan, hiss, clicks (29) | 0 | 0 | 0 |
| Testers' segments where both voters heard no words (12) | 0 | "um" only | "um" only |
| Room recording, 100 segs (others talking, a video), words typed | 704 | 837 | 821 |

- **Non-speech that passes the VAD is the real risk.** Cohere's outputs are
  short ("Yeah.", "Oh.", "Ha ha ha!"), but on two clips it wrote whole
  sentences ("I would like to come to town." on laughter). So Cohere must
  not decide on its own whether anything was said.
- **Testers' telemetry has no example of words from nothing**, but only 12
  of its segments are truly speechless, and those are all "um".
- **Other people's speech:** Cohere transcribes 15–20% more of it, because
  it hears it better. The far-voice level filter, not the recognizer, has
  to keep that out.
- **"Scratch that" segments** (only 10 exist): Cohere's text is not worse
  than Nemotron's. Against the closer voter, 2B 7.1%, Nano 2.4% and
  Nemotron 4.8%: one or two words either way.

## Sentence ends at a pause

These are the 112 pairs of testers' segments split by a pause, labelled END
or CONT by a separate agent. It saw Parakeet's words with the final
punctuation removed. A system predicts END when the segment ends in `.`, `?`
or `!`.

| | real ends marked END | mid-sentence pauses marked END (false ends) |
|---|---|---|
| Nemotron live (telemetry, at the pause) | 65 / 77 | 17 / 35 |
| Cohere 2B on segment A's audio | 76 / 77 | 33 / 35 |
| Cohere Nano on segment A's audio | 77 / 77 | 32 / 35 |

- **Cohere ends every clip with a full stop**, whether or not the sentence
  has ended. As a "sentence ended?" signal it is worse than Nemotron's, so
  it gives no reason to shorten the sentence wait.
- **The wait testers actually use:** in telemetry since 2026-11-15, 1.5 s
  is the usual setting. One tester used 2.9 s (381 segments) and 2 s (458).

## Speed

Measured on this machine, a desktop Ryzen 9 9950X3D (Zen 5) with an RX 9070,
**not a laptop**, at a load average of 5–7 on 32 threads. Each run is pinned
to 8 cores. Cohere ran through transformers in fp32 (on the CPU) and bf16
(on the GPU), so these numbers are not the Rust port's. Earlier runs, taken
at load averages of 75–143, were thrown away.

| | 20 tester segs, median 2.5 s: median / max ms | longest 15, 12–19.5 s: ms for the 19.5 s clip |
|---|---|---|
| Nemotron, streaming, 8 threads (`bd file`) | 305 / 445 (RTF 0.12, from speech start) | — |
| Nano, CPU fp32 | 174 / 262 | 1,223 |
| 2B, CPU fp32 | 533 / 715 | 3,094 |
| Nano, GPU bf16 | 42 / 60 | 230 |
| 2B, GPU bf16 | 80 / 108 | 415 |

- **Does a sentence decode within the wait?** On this desktop: Nano decodes
  a sentence within 1.5 s up to about 20 s of speech. 2B fits only short
  sentences (about 9 s at 1.5 s, about 18 s at 2.9 s), and that is on a
  desktop CPU with nothing else running. In the app, Nemotron shares those
  cores.
- **Laptop speed is not measured.** No laptop (NICO-TOP, Ryzen 7 6800H) or
  Rust-port number was taken, so the speed verdict for laptops is open.

## Runtime: `cohere_transcribe_rs`

[second-state/cohere_transcribe_rs](https://github.com/second-state/cohere_transcribe_rs),
assessed by a subagent and spot-checked. Notes and scripts are in
`/mnt/data/cohere-eval/rs/`.

**Maintenance.**
- It has one author (43 commits) and a v2.0.0 release on 2026-12-07,
  commit `0322486`, which supports both Transcribe 2 models.
- crates.io still has only 0.1.1, for the March model, so it would come
  from git.

**Backends.**
- On Linux it runs only on libtorch, through `tch` 0.20 (about 175 MB of
  shared libraries to ship), on the CPU. Its only other backend is Apple
  MLX on macOS.
- It has no CUDA, ROCm, Vulkan or wgpu path; its open issue #2 is "not
  utilizing GPU".
- The thread count comes from `OMP_NUM_THREADS`.

**Quantization.** It has none: every weight is expanded to f32 at load
(`src/weights.rs:51-91`). Nano needs 3.0–3.2 GB of RSS and 2B 13.4–13.5 GB.

**Decoding.** It is greedy only, in `decode_v2` (`src/inference.rs:112`).
The argmax happens inside `TransformerDecoderV2::step`
(`src/decoder_v2.rs:338-369`), so adding biasing would mean:
- returning the logits from `step` instead;
- keeping a prefix-trie cursor per row, and adding the boost there.

The agent estimated about 100 lines. Beam search would also need the cache
reordered, which `DecodeState::retain` partly supports.

**Speed and agreement with transformers.** CPU f32, 8 threads pinned, load
average 5–7, warmed up, model load not counted:

| | RTF | median ms per clip | text identical to transformers |
|---|---|---|---|
| Nano, vocab (8) | 0.072 | 260 | 7 / 8 |
| Nano, LibriSpeech (first 40) | 0.050 | 312 | 40 / 40 |
| 2B, vocab (8) | 0.268 | 846 | 6 / 8 |
| 2B, LibriSpeech (first 40) | 0.144 | 874 | 38 / 40 |

- Scores are the same as transformers', except 2B on the 40 LibriSpeech
  clips: 1.04% against 0.81%.
- At a load average of about 99, a 3.6 s Nano clip took 46.8 s.

**Verdict.**
- **Nano:** usable through this port on the CPU, as a second pass. It needs
  libtorch and 3 GB.
- **2B:** not usable this way, with no GPU and 13.5 GB of f32.
- **Alternatives:** a GPU or quantized path would mean adding a backend to
  the port, or trying the CrispASR GGUF runtime, which was not tried here.

## Routes for special words, ranked

1. **(c) Nemotron as a sidecar, then Bear: 67 / 88.** This is the hybrid
   itself: Nemotron runs anyway. Its alignment is a few dozen lines, and the
   repeated-hotword guard stays in Nemotron.
2. **(b) Cohere, then Bear: 60 / 88** (Nano 55). Already better than today's
   chain (51 / 88) with no biasing at all.
3. **(a) Biasing in the Cohere decoder:** not measured. The port's greedy
   loop can take it: a trie cursor per row in `decode_v2`, estimated at
   about 100 lines. It is the most work, and it would
   need its own guard against repeating a name. With (c) available it isn't
   needed first.

## Not measured / caveats

- **Small special-word set.** It is 88 occurrences of 22 invented names,
  read by TTS; a real speaker may differ.
- **No human listened.** References for testers' audio come from two other
  recognizers; the sentence-end labels come from a model reading text.
- **Untried for the hybrid:** the latency of rewriting text the user has
  already seen, and how often the second pass changes words the speaker
  watched being typed.
- **Not timed:** decoding with word timestamps, which the alignment in (c)
  could use, was not timed.

Scripts: `/mnt/data/cohere-eval/scripts/` (`run_cohere.py`, `run_bd.py`,
`run_ref.py`, `score.py`, `score_tester.py`, `sidecar.py`, `farfield.py`,
`bear.sh`). Outputs for public audio: `/mnt/data/cohere-eval/out`, `bear/`.
