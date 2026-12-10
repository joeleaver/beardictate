# A speech/non-speech gate for Cohere Nano alone (2026-12-09)

Measurement only; no app code changed. This follows
[2026-12-nano-decoder.md](2026-12-nano-decoder.md). That report found one
thing still keeping Nano from running alone, without Nemotron: on
non-speech that gets past the app's Silero VAD, Nano writes words (25 of
34 ESC-50 clips, against 2 for Nemotron), and none of Nano's own
confidence numbers can tell those from short real speech. The question
here: is there a check, run on a VAD-passed segment or on Nano's encoder
output, that rejects that non-speech without losing real speech?

**Verdict: hotkey mode, yes; always listening, not shown.**
- **An off-the-shelf audio tagger is enough on the bench.** sherpa-onnx's
  zipformer-small AudioSet tagger (27 MB int8, about 20 ms for a 2.4 s
  segment on 8 cores) rejects 22 of the 25 clips at a cost of 3 of 1,182
  real-speech clips. That leaves Nano writing text on 3 of the 34
  VAD-passing clips, against Nemotron's 2. Accept 11 lost clips (0.9%,
  7 of them among 200 short replies) and it's 2 of 34, Nemotron's bar.
- **Adding a small head on Nano's own encoder output** gets to Nemotron's
  bar (2 of 34) at 3 lost speech clips. The head is a logistic regression
  over pooled encoder features, so it costs nothing extra at run time.
- **Hotkey mode:** viable with the tagger alone, or tagger plus head.
  The user decides when speech happens, and what's left (laughter,
  coughs, a key click) is the same order as Nemotron.
- **Always listening:** not shown. The bench is ESC-50 sounds. On testers'
  own segments where Nemotron typed nothing (41 of them, about 0.4% of
  segments with audio), Nano writes text on 40, and the gate lets 37
  through, 24 of them with real words. Nobody has listened to those 41, so
  we don't know whether they are faint speech that Nemotron missed or
  non-speech that Nano and the gate both get wrong. That has to be
  settled before always listening can run on Nano alone.
- **What doesn't work:** a stricter Silero. Its average speech probability,
  its share of voiced frames and its probability over its own speech frames
  all reject at most 2 of the 25 clips before losing real speech. Laughter
  and coughs look like voice to Silero, and those are most of the clips
  Nano writes on.

## Clips

The same clips as the earlier report, with the testers' part drawn again.

- **Non-speech.** The 34 ESC-50 clips (15 sound types, 8 clips each) that
  pass the app's VAD (Silero, threshold 0.5, 250 ms minimum speech, 600 ms
  minimum silence, 200 ms padding). Nano int8 (greedy) writes text on 25
  of them: laughter, coughs, sneezes, breathing, a crying baby, sipping,
  snoring, a vacuum cleaner and one burst of typing. The headline number is
  how many of those 25 each gate rejects. "Other non-speech" is the 86
  ESC-50 clips the VAD rejects whole, plus 29 clips of silence and
  synthetic noise (fan, hiss, clicks): 149 in all, which the VAD already
  stops.
- **Real speech** (1,182 clips, all of them clips Nano writes text on):
  500 LibriSpeech (200 clean, 200 with fan noise at +5 dB, 100 simulated
  far-field), 32 synthetic-voice clips full of special words, and 650
  testers' segments since 2026-11-15:
  - 200 **short replies** (Nemotron's text has 1–2 words besides fillers:
    "yes", "no", "okay", commands);
  - 150 **quiet** (below −50 dBFS) and 150 **distant** (−50 to −38 dBFS),
    3 words or more;
  - 150 **ordinary** (louder, 3 words or more).
  
  Real speech here means Nemotron heard words in it. Nobody listened, so a
  few of these may be non-speech Nemotron wrote words on.
- **Unlabelled.** All 41 testers' segments with audio where Nemotron typed
  nothing, and 25 where it typed only fillers ("um", "hmm").
- Tester audio: the two active testers' installs; test and deploy-check
  installs left out. It was fetched to a scratch folder, and deleted after
  the run. Figures are aggregates over both.

## Candidates

| Candidate | What it is | Size | Runs on |
|---|---|---|---|
| Silero, stricter | the app's own VAD model, already run on every frame: mean probability over the segment, share of frames above 0.5 or 0.8, mean over its own speech frames | 0.6 MB (already shipped) | ONNX Runtime |
| CED tiny / mini / small | AudioSet taggers (527 sound types), sherpa-onnx int8 builds; the gate reads p(Speech) | 6.1 / 10.5 / 22.6 MB | sherpa-onnx (ONNX Runtime) |
| zipformer small | AudioSet tagger, sherpa-onnx int8 build; the gate reads the highest of its speech types (Speech, Male / Female / Child speech, Conversation, Narration, Babbling, Whispering, Speech synthesizer) | 27.0 MB | sherpa-onnx |
| Nano-encoder head | logistic regression on Nano's int8 encoder output (mean and standard deviation over time of the value projection in decoder layers 0 and 3: 4,096 numbers) | about 50 KB (weights and feature scaling) | a dot product after the encoder |

The app already depends on the `sherpa-onnx` crate 1.13, which has an
`audio_tagging` module; its C library is the one the taggers ran on here
(through Python, sherpa-onnx 1.13.8).

**How the head was trained.** Non-speech: the other 1,880 ESC-50 clips
(none of the bench's 120), cut by the same VAD, 575 of which pass. Speech:
the real-speech clips above, each scored by a model that never saw it.
Two strict settings are reported: testers' clips held out by install (the
head never heard that tester's voice or mic), and the 15 ESC-50 sound
types of the bench left out of training (it never heard laughter, coughs
or any other sound type it's tested on). A first version that split testers'
clips at random looked much better (24 of 25 at 11 lost clips); it was
learning the testers' microphones, so those numbers are not used.

## Results

For each gate, the threshold is set so that a given number of the 1,182
real-speech clips is lost (0, 1, 3, about 0.5%, 1%, 2%). Rejected: of the 25
VAD-passing clips Nano writes text on. "Left" is how many of the 34
VAD-passing clips would still get text (Nemotron: 2).

| Gate | speech lost 0 | 1 | 3 | 6 | 11–12 | 23–24 |
|---|---|---|---|---|---|---|
| Silero mean probability | 0 | 0 | 1 | — | 6 | 12 |
| Silero share of frames > 0.5 | 0 | 1 | 1 | — | 7 | 12 |
| Silero mean over its speech frames | 0 | 2 | 2 | — | 4 | 11 |
| CED tiny p(Speech) | 2 | 4 | 12 | — | 18 | 20 |
| CED mini p(Speech) | 2 | 3 | 16 | — | 19 | 21 |
| CED small p(Speech) | 0 | 14 | 18 | — | 20 | 23 |
| **zipformer small, speech types** | 9 | 12 | **22 (3 left)** | — | **23 (2 left)** | 24 |
| Nano-encoder head, bench sound types unseen | 5 | 8 | 14 | 15 | 19 | 23 |
| Nano-encoder head, all other ESC-50 types | 10 | 11 | 18 | 20 | 23 | 23 |
| **zipformer small + head (unseen types)** | 14 | 17 | **23 (2 left)** | 24 | 24 | 24 |
| zipformer small + CED small | 2 | 19 | 21 | 23 | 23 | 24 |

Combinations add the tagger's log-odds to half the head's score.

**Which real speech is lost.** At 3 lost, zipformer small loses 2 short
replies and 1 quiet segment; at 12, 8 short replies (4% of 200), 2
distant (1.3%) and 2 quiet (1.3%). No LibriSpeech or special-word clip is
lost by any tagger before 2% overall. The lost short replies are all under 2 s,
most about 1 s, and often fragments rather than whole words; the tagger
calls two of them a groan.

**What gets through.** At 3 lost, zipformer small still passes a burst of
typing that Nano hears as "Yes." and two laughs; at 12 lost, one laugh and
the typing. Laughter is the hard case for every gate: it is voice, and
AudioSet taggers give it some speech probability.

**Unlabelled testers' segments.** At the zipformer's 3-lost threshold it
rejects 3 of the 41 segments where Nemotron typed nothing and 6 of the 25
filler-only ones. Nano writes text on 40 of the 41, so with the gate, 37
would still be typed: 13 as fillers only, 24 with words. Whether that is
right is unknown (see the verdict).

## Speed and size

Per segment, one model at a time, 8 threads pinned to 8 cores of a Ryzen 9
9950X3D. The machine was busy with other work: 1-minute load average
about 40 at start and end of each run (32 hardware threads), so these are
upper bounds. First pass over the clips dropped as warm-up.

| Model (int8) | Size | 50 clips, median 2.4 s: median / p90 ms | 10 longest LibriSpeech clips, median 25 s: median ms |
|---|---|---|---|
| CED tiny | 6.1 MB | 5.0 / 10.8 | 57 |
| CED mini | 10.5 MB | 4.6 / 9.5 | 80 |
| CED small | 22.6 MB | 9.0 / 14.8 | 76 |
| zipformer small | 27.0 MB | 20.3 / 37.1 | 249 |
| Nano-encoder head | about 50 KB | under 0.1 (a dot product) | same |
| Silero, stricter | 0 (already run) | 0 | 0 |

On 2 threads the CED models take the same time and zipformer small 25 ms
median, so the gate doesn't need many cores. For comparison, Nano itself
takes about 120 ms for a sentence (earlier report). On a long segment the
zipformer costs twice what Nano does; since non-speech segments are short,
the app could run the tagger only on short segments (or on short Nano
outputs). That was not measured.

## Not measured / caveats

- **Small sets.** 25 non-speech clips with text, from 15 ESC-50 sound
  types; one clip is 4 points. Room noise, TV, music, chair creaks and
  speech from another room are not in ESC-50's bench types.
- **"Real speech" is what Nemotron heard words in**, not a human label.
  A lost "short reply" could be a sound Nemotron wrote a word on.
- **Thresholds are set on this set's speech.** A threshold chosen here and
  shipped would need checking on new testers' audio.
- **The head is trained on 575 VAD-cut ESC-50 clips and about 1,200 speech
  clips.** With two testers, holding out by install leaves one tester's
  audio to train on each time.
- **Windows and laptops:** timing on the Linux desktop only.
- **Always listening** needs the 41 testers' segments Nemotron typed nothing
  on (and more like them) listened to and labelled.

## Files

Outside the repo, in `/mnt/data/cohere-eval/gate/`: `features.py`
(Silero, the four taggers and the encoder features per clip),
`score.py` (each gate's thresholds), `head2.py` (the head with installs
and sound types held out), `combo.py` (combinations), `timing.py`,
`prep_esc.py` (resampling ESC-50 and finding the bench's clips in it),
and the models under `models/`. Bench features are in `bench.jsonl` and
`escx.jsonl`; the testers' were deleted with their audio.
