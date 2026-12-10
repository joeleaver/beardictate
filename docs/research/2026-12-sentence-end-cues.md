# Telling a sentence end from a thinking pause (2026-12-10)

Measurement only; no app code changed. Today the listener waits a fixed
sentence wait W after the VAD stops (1.5 s by default, W×8/3 after an
unfinished word such as "and" or "the") before it closes the sentence. A
sentence end waits that long for nothing. A thinking pause longer than the
wait gets a full stop it shouldn't have. The question: can cues outside the
speech recognizer tell the two apart well enough to vary the wait per
pause, closing real ends after about 0.6 s and waiting about 4 s on
thinking pauses? The cues tried are the voice's prosody, the sound in the
pause, simple text rules, and Cohere Nano's p(. ? !).

**Verdict: the audio cues are too weak to use; Nano's p(end) is worth
using, but only to wait longer, not to close sooner.**
- **Prosody and pause sounds barely separate the classes.** Alone, no audio
  cue reaches an AUC of 0.6 (best: energy slope over the last 300 ms,
  0.59). All of them together reach 0.58 held out by session. As a variable
  wait, they close 24 of 608 real ends sooner than 1.5 s does, for 3 more
  wrongly closed thinking pauses. Don't build them.
- **Nano's p(end) is the one strong cue** (AUC 0.75, held out 0.74 by
  session, 0.73 by install). Text rules add little to it (0.75), and
  prosody adds nothing once Nano is in.
- **Closing early is expensive even with Nano.** Without more wrong full
  stops than the fixed 1.5 s wait, the best variable wait closes only 36–39
  of 608 ends sooner (a perfect cue would close 418). All cues together
  close 93 sooner, but with 29 wrong closes against 24.
- **Waiting longer where Nano doubts works.** Keep 1.5 s, but wait 4 s when
  p(end) is below about 0.5. Held out, that cuts wrongly closed thinking
  pauses from 24 to 17 of 462 and delays 7–9 of 300 ends.
- **The Nano chain's early close (PR 23) closes 37% of thinking pauses.**
  Its rule closes at once when p(end) ≥ 0.972. On these labelled pauses
  that wrongly closes 172 of 462 thinking pauses, against 24 for the fixed
  1.5 s wait. Even p ≥ 0.999 closes 64. Nano is confident at most
  pauses: its median p(end) is 0.90 at thinking pauses and 0.996 at real
  ends.

## The set

Pauses between consecutive dictated segments of testers' sessions, from
telemetry, three installs (two Windows testers and an older Linux one; the
deploy-check and test installs left out). Each pause is the gap between
segment A (speech before it) and segment B (speech after), with A's
recording. Built by `eval/sentence_end/build_set.py`:

- the rejoin study's pick (`eval/rejoin/segments.py`, seed 7) over the main
  tester's sessions, plus 400 more pauses from that tester's other
  sessions;
- up to 600 pauses per other install, from random runs of consecutive
  segments.

That gives 1,352 pauses, 93 of them in list mode. The rejoin study's own
labels no longer exist, so every pause was labelled again by Claude
labellers from the words before and after (`eval/rejoin/label_prompt.md`):
502 mid-sentence, 670 sentence end, 180 unsure. Leaving out the unsure ones,
pauses where the speaker said a punctuation mark, and commands, the scored
set is:

| | Thinking pause (mid) | Sentence end |
|---|---:|---:|
| Normal mode | 462 | 608 |
| List mode | 29 | 48 |

**Label check.** A second labeller relabelled 240 random pauses blind. On
the 201 both were sure of, they agree on 94.5% (Cohen's κ 0.89). Most
disagreements are "end" first, "mid" second.

**How long the pauses are.** The speaker goes on at gap = pause + 0.4 s
after the VAD's speech end (the recordings carry 0.2 s of padding each
side). 144 of 462 thinking pauses run past 1.2 s, 32 past 2.1 s (where the
fixed 1.5 s wait closes them) and 7 past 4.6 s (beyond a 4 s wait). Of 608
real ends, 309 run past 2.1 s.

## The cues

All taken from what the app has when the VAD stops: A's audio and the
words heard so far. `features.py` and `asr_cues.py`.

- **Prosody** (Praat via parselmouth, on A's audio up to its speech end):
  pitch slope over the last 200, 300 and 400 ms of voicing (semitones per
  second); final pitch against the clip and against the speaker's session
  median; energy slope over the last 300 ms; final energy against the
  clip's speech; length of the last voiced stretch, alone and against the
  speaker's median ("final lengthening").
- **The pause** (the recording holds only its first 0.2 s): its level
  against the speech, and the zipformer-small AudioSet tagger's Breathing,
  Sigh, Humming, Hum, Gasp and speech scores on the last 0.5 s and 1 s.
- **Text:** the listener's unfinished-word rule, a dangling word
  (`eval/rejoin/score.py`), a filler ending the text, the number of words.
  All on the words with any trailing mark or comma stripped, since the
  listener has no mark at the pause.
- **Nemotron's mark on the last word.** A's audio replayed through the
  app's Nemotron (100 ms chunks, then `hold()`'s 0.6 s of silence, then
  `finish()`'s 0.8 s more). It never punctuated the last word, at hold or
  at finish, on any of the 1,352 pauses: Nemotron writes a mark only once
  the next words arrive. So the cue is empty.
- **Nano's p(. ? !)** after the last word (`nanod`, int8, greedy), on A
  alone and on A with the earlier utterances the app's stream would still
  hold (rebuilt from the session under the Nano chain's 12 s window; 512
  of 1,352 pauses had earlier utterances held).

## Validation

Logistic regression (L2, standardized, missing values filled with the
training median plus a missing flag). Every pause is scored by a model
that never saw its session: 10-fold grouped by session. A second pass
holds out each install in turn. The waits' thresholds are fitted inside
the training folds too, so no number below is tuned on the pauses it
scores, except the descriptive curves marked as such.

**A pause's close time.** The VAD stops 0.6 s after speech ends, then the
wait runs. A pause closes at 0.6 + wait, or when the speaker goes on,
whichever comes first. A thinking pause is wrongly closed if the deadline
comes first. An unfinished word keeps its W×8/3 in every policy.

## Each cue alone

AUC for end against mid, normal mode (0.5 is chance; below 0.5 means a
higher value points to "mid").

| Cue | AUC |
|---|---:|
| Nano p(end), A alone | 0.754 |
| Nano p(end), with held utterances | 0.748 |
| Energy slope, last 300 ms | 0.589 |
| Final lengthening (longer → mid) | 0.389 |
| Pause level against speech | 0.569 |
| Final pitch against the clip | 0.547 |
| Breathing in the last 1 s | 0.544 |
| Pitch slope, last 300 ms | 0.542 |
| Number of words | 0.536 |
| Final pitch against the speaker | 0.525 |
| Other tagger scores | 0.45–0.52 |
| Unfinished word (rule) | 0.411 |
| Dangling word or comma | 0.432 |
| Filler at the end | 0.472 |
| Nemotron's mark | 0.5 (never set) |

Restricted to pauses longer than 1.2 s, the ones a wait decides, the audio
cues stay where they are (energy slope 0.589, lengthening 0.445) and Nano
falls a little (0.71).

## The combined model

Held-out AUC, normal mode:

| Cues | By session | By install |
|---|---:|---:|
| All | 0.746 | 0.721 |
| All but Nano | 0.650 | 0.630 |
| Audio (prosody + pause) | 0.576 | 0.572 |
| Prosody | 0.585 | |
| Pause sounds | 0.535 | 0.482 |
| Text | 0.621 | 0.563 |
| Nano (held) | 0.744 | 0.728 |
| Nano + text | 0.752 | 0.715 |

In list mode (29 mid, 48 end) all cues give about 0.65 and Nano alone about
0.66; the set is too small to say more.

## As a variable wait

Three steps around the user's W: 0.6 s when the model's p(end) is high, W
in the middle, max(4 s, W) when it is low. The two thresholds are the pair
that closes the training folds' ends soonest without wrongly closing more
of their thinking pauses than the fixed W does.

**Normal mode, held out by session.** "Sooner" and "later" count real
ends (of 608) closed sooner or later than under the fixed wait; outside
the perfect cue, they all come from the 300 the fixed wait itself closes
(the rest close when the speaker goes on). A policy fitted to be "as safe
as" the fixed wait on training folds can still close more thinking pauses
on new sessions, as the last column shows:

| Policy | Ends sooner | Ends later | Wrongly closed (of 462) |
|---|---:|---:|---:|
| Fixed 1.5 s | | | 24 |
| Fixed 3 s | | | 7 |
| Perfect cue (the label), vs 1.5 s | 418 of 608 | | 24 |
| All cues, as safe as 1.5 s | 93 | 15 | 29 |
| Nano + text, as safe as 1.5 s | 39 | 2 | 24 |
| Nano, as safe as 1.5 s | 36 | 5 | 24 |
| Audio only, as safe as 1.5 s | 24 | | 27 |
| Prosody, as safe as 1.5 s | 9 | | 25 |
| All cues, as safe as 3 s | 32 | 6 | 14 |
| Nano + text, as safe as 3 s | 11 | | 10 |

Fixed 1.5 s closes its decided ends at a median 2.10 s after speech; fixed
3 s at 3.60 s. With all cues the median comes to 1.60 s, but with 5 more
wrong closes: the safety target fitted on training folds doesn't hold on
new sessions. Held out by install, it's the same picture (all cues: 91
sooner, 19 later, 30 wrong; Nano: 18 sooner, 28 wrong).

**How steep it is** (descriptive: here the threshold sees the scored
pauses). Ends closed sooner if one accepts +0 / +3 / +6 / +12 wrongly
closed thinking pauses over the 24 at 1.5 s: all cues 15 / 31 / 38 / 112;
Nano 0 / 28 / 43 / 76; prosody 2 / 23 / 41 / 67. Every extra handful of
ends closed early costs another wrong full stop.

**List mode** (by session, tiny): fixed 1.5 s wrongly closes 2 of 29.
Nano alone, as safe as 1.5 s, closes 22 of 48 ends sooner with the same 2
wrong (median 1.20 s); all cues close 16 sooner with 5 wrong.

## Waiting longer where Nano doubts

The other way to use the cue: keep the 1.5 s wait, and wait 4 s when
p(end) is low. The threshold is the highest one that delays at most 3%
(or 10%) of the training folds' decided ends. It comes out between 0.44
and 0.60 across folds; on the whole set about 15% of pauses fall under it,
31% of thinking pauses and 4% of ends (from an ad hoc query over the same
predictions, not printed by `evaluate.py`).

| Cues, delay budget | Wrongly closed (of 462) | Ends delayed (of 300) |
|---|---:|---:|
| Fixed 1.5 s | 24 | |
| Nano, 3%, by session | 17 | 9 |
| Nano, 3%, by install | 17 | 7 |
| Nano, 10% | 15–16 | about 30 |
| Nano + text, 3%, by install | 18 | 3 |
| All cues, 3%, by session | 18 | 13 |
| Text only, 3% | 21–23 | 2 |
| Audio, prosody or pause sounds | 23–24 | |

The perfect cue could save 17 of the 24 (the other 7 run past 4.6 s), so
Nano gets about 40% of what's reachable for under 3% of ends delayed by
2.5 s. In list mode there's nothing to gain: both of its wrong closes run
past 4 s.

## The Nano chain's early close

PR 23's Nano chain closes the sentence at once when p(end) with the held
utterances reaches 0.972. On these labels, normal mode:

| Close at once when p ≥ | Thinking pauses wrongly closed (of 462) | Ends closed at once (of 608) |
|---|---:|---:|
| (fixed 1.5 s, for reference) | 24 | |
| 0.972 | 172 | 442 |
| 0.99 | 136 | 368 |
| 0.999 | 64 | 138 |

List mode at 0.972: 9 of 29 thinking pauses wrongly closed, against 2.
Nano A alone gives about the same (163 / 128 / 63). Caveat: these
p(end)s are greedy without the Nano chain's beam 4, trie bias and forced
prefix, so the chain's own numbers will differ somewhat. The size of the
gap (172 against 24) won't close from that.

## Taking back a wrongly closed sentence

The brief asked to re-test taking back a wrongly closed sentence if the
audio cues proved strong. They didn't (held-out AUC 0.58), so there is no
new signal to decide a take-back with; not re-tested. The rejoin study's
findings (`eval/rejoin/FINDINGS.md`) stand.

## Recommendation

1. **Don't build the prosody or pause-sound cues.** They cost little (about
   2 ms for prosody on the last 1.2 s, 20 ms desktop / 94 ms NICO-TOP for
   the tagger) but don't separate the classes, and add nothing once Nano's
   p(end) is in.
2. **In the Nano chain, drop the early close, or raise it a lot.** As it
   stands it would type a wrong full stop at about a third of thinking
   pauses. If some early close stays, measure it on the chain's own
   decoder first; 0.999 here still wrongly closes 64 of 462.
3. **Use Nano's p(end) for patience.** Keep the user's wait, and wait
   max(4 s, W) when p(end) is below about 0.5. That's about 30% fewer
   wrong full stops for a 2.5 s delay on about 3% of sentence ends. Where
   Nano already runs (the Nano chain), the cost is nil: `hold()` already
   computes p(end). Running Nano only for this, beside Nemotron, costs a
   decode per pause (about 120 ms desktop; on NICO-TOP 361 ms median,
   794 ms p90 for a 12 s window), about 1.1 GB of RAM and a 515 MB
   download: not worth 7 fewer wrong stops in 462.
4. **Where:** `crates/bd-pipeline`'s `listen.rs`'s `Stopped` holds
   `unfinished: bool`, and `wait_after()` turns it into W or W×8/3.
   Generalize that to a per-pause wait: have `StreamingAsr::hold()` (the
   trait in `crates/bd-core/src/lib.rs`) return
   p(end) beside the text (`None` for Nemotron), store it in `Stopped`, and
   let `wait_after()` pick max(4 s, W) below the threshold. The threshold
   and the long wait belong with the other constants in
   `sentence_wait.rs`.
5. **Text cues** (unfinished word, dangling word) are already in the app
   as the unfinished-word rule; they add a little to Nano, not enough for
   new rules.

## Limits

- Labels are Claude's, from the words on either side, not the speakers'
  own; the check above puts agreement at about 95%.
- Only the first 0.2 s of each pause is recorded, so the pause-sound cues
  see little of the pause.
- Prosody's speaker medians come from the whole session, which the app
  would have to build up as it goes.
- Nemotron was replayed on A alone, without the earlier stream; that
  can't explain a mark it never writes.
- Three installs, most pauses from two testers. Holding out by install
  shows the same picture, but it's a small number of voices.

## Running it

Scripts in `eval/sentence_end/`, Python 3.12 with praat-parselmouth,
numpy, scipy, scikit-learn, soundfile and sherpa-onnx 1.13.8. Exports and
audio go in a scratch directory `$D` outside the repo.

```
S=eval/sentence_end; M=/mnt/data/beardictate-dev/models
python $S/build_set.py --data $D --main <main export> --other <export>...   # → pauses.jsonl
$S/fetch_audio.sh $D                                                        # → flac/
# label pauses.jsonl per eval/rejoin/label_prompt.md → $D/labels.jsonl ({id, label})
python $S/features.py --data $D --audio $D/flac \
    --tagger /mnt/data/cohere-eval/gate/models/sherpa-onnx-zipformer-small-audio-tagging-2024-04-15
python $S/asr_cues.py --data $D --audio $D/flac \
    --nemotron $M/asr-nemotron-speech-streaming-en-0.6b-1120ms-int8 --wav-out $D/wav/pauseA
python $S/context_wavs.py --data $D --audio $D/flac --out $D/wav/held
/mnt/data/cohere-eval/nd/run.sh int8/int8 $D/nano.jsonl $D/wav/pauseA
/mnt/data/cohere-eval/nd/run.sh int8/int8 $D/nano_held.jsonl $D/wav/held
python $S/asr_cues.py --data $D --audio $D/flac --nemotron <as above> \
    --nano $D/nano.jsonl --nano-held $D/nano_held.jsonl                     # → asr.jsonl
python -W ignore $S/evaluate.py --data $D --json $D/results.json   # has per-install counts: keep out of the repo
```

`evaluate.py` prints the AUCs and every policy table above. A few figures
came from ad hoc queries over the same files instead: the label check
(a second labelling of 240 pauses), the pause-length counts, Nano's median
p(end) per class, the patience threshold's range and shares, and the Nano
chain's early-close table (thresholds applied to `p_end_nano_held` with the
same close-time rule).
