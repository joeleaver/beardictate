# Cohere Transcribe 2 Nano as a complete chain (2026-12-10)

Measurement and prototype only; no app code changed. This follows
[2026-12-nano-decoder.md](2026-12-nano-decoder.md) (our own decoder: trie
biasing for special words, and Nano's p(sentence end)) and
[2026-12-nonspeech-gate.md](2026-12-nonspeech-gate.md) (an AudioSet tagger
as a speech/non-speech gate). Those measured the parts on clips. This
puts them together into the chain the app would run, with the app's own
pipeline around it. It then replays testers' recorded sessions through it
and through today's Nemotron chain, as continuous streams in real time.
The question: can Nano replace Nemotron, or be offered as a choice, and in
which modes?

**Verdict: offer Nano as a choice in both modes; don't replace Nemotron yet.**

> **Correction (2026-12-10).** The early sentence close measured here is
> wrong too often to ship. [2026-12-sentence-end-cues.md](2026-12-sentence-end-cues.md)
> labelled 1,352 pauses from testers' sessions and scored 1,070 of them in
> normal mode. On those, this report's rule (close at once when
> p(. ? !) ≥ 0.972) closes 172 of 462 mid-sentence thinking pauses, against
> 24 for the fixed 1.5 s sentence wait; in list mode, 9 of 29 against 2.
> Those p(end)s came from greedy decoding, without this chain's beam and
> special-words bias, so the chain's own counts will differ somewhat, but
> not by enough to close a gap of 172 against 24. Nano is
> confident at most pauses: its median p(end) is 0.90 at thinking pauses.
> So the faster full stops and tidied sentences below come from closing
> too eagerly, and are not a gain to count. Nano should keep the sentence
> wait, and use p(end) only to wait longer (4 s when p(end) is below about
> 0.5, which cut wrong closes from 24 to 17 there). The verdict stands on
> the other grounds: fewer word errors and far less CPU.

- **Words: Nano is more accurate on testers' audio.** On 1,069 utterances
  from testers' always-listening sessions, Nano's word error rate is 3.2%
  and Nemotron's 5.1%. That is scored against the 598 utterances where two
  outside reference recognizers agree. Nano makes fewer errors on 87
  utterances, Nemotron on 32; the rest tie. On 150 simulated hotkey holds
  the two tie at 2.5%.
- **Non-speech: Nano hears more, and transcribes voices right.** In the full chain,
  with the gate, Nano types on 23 utterances where Nemotron types nothing,
  and Nemotron on 2 where Nano types nothing. Both reference recognizers
  hear words in 17 of those 23. Of the 41 known segments where Nemotron
  typed nothing live, Nano types on 18 and Nemotron's replay on 11. Joe
  labelled 20 of the 41 (below). Of the 4 labelled where only Nano typed,
  2 were another voice (distant TV), which Nano transcribed accurately,
  and 2 were no speech at all; the other 3 are unlabelled. Both chains
  type the TV elsewhere. Telling the user's
  voice from a room's is the gate's job, not the recognizer's, so this
  doesn't count against Nano. The 2 non-speech ones do, and are what the
  gate should have caught. Either way, always listening with Nano needs a
  better gate, for background voices and sounds, more than Nemotron does.
- **Sentences close sooner, but too eagerly (see the correction above).**
  Nano's p(. ? !) ends 63% of utterances at once, so the sentence's full
  stop arrives a median 0.70 s after the speech, against 2.13 s for Nemotron, which waits out the 1.5 s sentence
  wait. On labelled testers' pauses, those early ends are wrong at 37% of
  thinking pauses, so this is not a gain.
- **Words don't stream.** Nano's text appears when the VAD ends the
  utterance, a median 0.66 s after the speech (p90 0.84 s). Nemotron's last
  words arrive at 0.59 s (p90 0.68 s), and its earlier words show up while
  the person is still talking. This is the one thing Nano gives up.
- **Cost: much less CPU, more RAM.** Over a 5-minute stream, Nano uses
  about a seventh of Nemotron's CPU time: 105 s against 715 s on NICO-TOP,
  and 29 s against 243 s here. Its peak memory is higher: 1.15 GB against
  0.78 GB on NICO-TOP. The download is 544 MB against 662 MB.
- **Why not replace:** words don't
  show while speaking, the early sentence close is wrong too often (see the
  correction above), and Nano capitalizes where a window restarts mid-sentence
  (below). As a choice, the user who wants live words keeps Nemotron.

## What was built

All of it is outside the repo, in `/mnt/data/cohere-eval/full/`: `rs/`
(the `nanochain` crate) and `scripts/`.

- **The chain.** `nanochain` links the app's own crates (`bd-pipeline`,
  `bd-asr`, `bd-cleanup`, `bd-models`, `bd-vocab`, `bd-core`) and builds
  the pipeline the way `bd-app` does: Silero VAD with
  `SegmenterConfig::default()`, `drop_far_voices`, live typing, and the
  1.5 s sentence wait. Cleanup is Bear Gemma v4, loaded with
  `setup::load_cleanup`, or off. Only the recognizer changes:
  - `--asr nemotron` is `setup::load_streaming_asr`, exactly as the app
    loads it.
  - `--asr nano` is `NanoAsr`, a `StreamingAsr` (about 300 lines). It runs
    Nano's int8 ONNX export through the `ort` crate, against the same
    `onnxruntime` library the sherpa-onnx build ships. Beam 4, trie bias 14
    per special word, as in the decoder report.
- **The gate.** Each utterance goes through sherpa-onnx's zipformer-small
  AudioSet tagger (`AudioTagging`, the app's sherpa-onnx crate). It passes
  when the highest of the nine speech classes reaches 0.086. That is the gate
  report's "3 lost" setting: the threshold that loses 3 of its 1,182
  real-speech clips. A rejected utterance is dropped and types nothing.
  The optional encoder head was not used.
- **Sentence ends.** When the VAD ends an utterance, `hold()` decodes the
  stream so far, forcing the words already held as a prefix. If
  p(. ? !) after the last word reaches 0.972, `hold()` returns `None`: the
  listener finishes at once instead of waiting 1.5 s. Otherwise it returns
  the text without the mark, as Nemotron does, and the listener waits.
- **A bounded window.** A held stream is decoded again whole with each new
  utterance. Unbounded, a long passage with no sentence end grew to 66 s of
  audio, and a decode took 2.9 s on NICO-TOP. Past 12 s, the words so far
  are now kept as text and the next utterance starts a fresh window. That
  brought NICO-TOP's p90 decode from 2.5 s to 0.8 s. The text was the same
  on testers' units (word error rate 3.2% either way). As built, the
  window restarts there only at a sentence end Nano is sure of (p(end) ≥
  0.5): a restart freezes the text, so one at a thinking pause kept the
  full stop Nano put there. Mid-sentence the window grows to 20 s, then
  keeps the words without that mark. The figures above are the 12 s rule's.
- **Replays.** `scripts/build_sessions.py` rebuilds continuous streams from
  telemetry. Each unit is a run of 10–20 consecutive segments of one
  session, with the gaps between them filled with room tone at the
  recorded pause lengths. The harness feeds each stream in 100 ms chunks
  on a real-time schedule, since the listener runs on wall-clock deadlines,
  and logs every event on the audio's clock. VAD utterance ids came out
  identical across the two chains on every unit, so the comparison is
  utterance by utterance.

## The data

Testers' always-listening sessions since 2026-11-15: 85 units, 104 minutes
of stream holding 58 minutes of speech in 1,074 segments.
- 39 units are built around the 41 known segments where Nemotron typed
  nothing although the segment had audio, with 10 segments of context
  either side.
- 46 units are random runs.
- Telemetry has no real hotkey holds: every tester session is always
  listening. Hotkey mode is simulated with 150 "holds" cut from the same
  units. Each is a run of consecutive segments with pauses under 1.5 s, at
  most 30 s, with room tone before and after.
- Testers' special words can't be recovered from telemetry, so the
  replays run without them. Special words were measured on clips in the
  decoder report.
- **References.** Nobody has transcribed testers' audio. As in the earlier
  reports, each utterance and hold was also run through two offline
  recognizers outside the comparison: Parakeet TDT 0.6B v3 and Granite
  Speech 5.0 2B. "Agreed refs" scores only where the two give the same
  words; "closer voter" scores everything against whichever is closer, leaving out
  items where both references are empty.
  Both references are offline models, like Nano, which may flatter Nano a
  little.

## Always listening

Replayed in real time, with cleanup off, on this machine (32 threads).
Eight replays ran at once, Nano on 3 threads, at a load average of about
10.

| | Nano | Nemotron |
|---|---|---|
| Utterances typed (of 1,069) | 1,042 | 1,021 |
| Typed where the other typed nothing | 23 | 2 |
| Word error rate, agreed refs (598 utterances, 4,116 words) | **3.2%** | 5.1% |
| Word error rate, closer voter (1,049 with a reference) | **6.3%** | 9.4% |
| Utterances with fewer errors (agreed refs) | 87 | 32 |
| Utterance ends in `.`, `?` or `!` | 909 | 685 |
| Last word on screen after the speech, median / p90 | 0.66 / 0.84 s | 0.59 / 0.68 s |
| Sentence's full stop after the speech, median / p90 | **0.70 / 2.20 s** | 2.13 / 2.40 s |

Nano's sooner full stop comes from the early close, which the correction
under the verdict rules out.

- **Neither typed** on 25 utterances. Seven more were dropped as far
  voices by one chain or both, as the app does.
- **Word disagreement** between the two, on the 1,019 utterances both
  typed: 10.0% of Nemotron's words.
- **The gate** passed 1,065 of 1,078 checks and rejected 13: 9 early
  checks and 4 at the utterance's end. It takes a median 20 ms.
- **Nano's decode** takes a median 86 ms (p90 227 ms), on a median 3.3 s
  of audio, 3 threads, with the machine shared.
- **Where only Nano typed** (23 utterances): both references hear words in
  17, one reference in 2, and neither in 4 (fillers such as "uh" don't
  count as words). Where only Nemotron typed (2): both references hear
  words in both. References also write words on non-speech, so this leans
  Nano's way without settling it.
- **The 41 known segments** (Nemotron typed nothing live):

  | In the replay | Segments |
  |---|---|
  | Both type | 11 |
  | Only Nano types | 7 |
  | Neither types | 23 |
  | Only Nemotron types | 0 |

  The replay isn't identical to the live run (different neighbours in the
  VAD, the upload's padding), so Nemotron types on 11 of them here. In the
  gate report, Nano wrote on 40 of the 41 as isolated clips and the gate
  let 37 through. In the full chain, the VAD's context and the gate bring
  that down to 18.

  **Joe's labels** on 20 of them, by what he heard: the user, another
  voice (a TV or someone in the background), or no speech.

  | In the replay | Labelled | The user | Another voice | No speech |
  |---|---|---|---|---|
  | Both type | 6 | 3 | 3 | 0 |
  | Only Nano types | 4 | 0 | 2 | 2 |
  | Neither types | 10 | 4 | 1 | 5 |

  Three of the user's four where neither types are fillers such as "um", which
  cleanup would drop anyway; the fourth is a cut-off one-word reply both chains
  miss. Where Nano typed another voice, it transcribed it accurately. Joe
  stopped there because the clips followed one pattern; the other 21 known
  segments and the 25 one-chain utterances are unlabelled.
- **Sentence ends.** Nano closed 674 utterances early (63%). Where both
  typed, Nano's text ends in a mark and Nemotron's doesn't in 235
  utterances, and the reverse in 11. Nemotron leaves those open for the
  sentence wait to close. On the decoder report's bench, at this threshold,
  Nano made 9 false ends in 34 mid-sentence pauses, against Nemotron's 16.
  On 462 labelled thinking pauses from testers' sessions it made 172,
  against 24 for the fixed sentence wait (see the correction above).

## Latency with Bear

The sooner full stops and tidied sentences here come from the early close,
which the correction under the verdict rules out. Read them as what the
early close would give, not as a gain.

Six random units (635 s of stream, 103 utterances), each chain alone with
Bear on the GPU (RX 9070, Vulkan), as the app runs it. The load average
was 2–5 for Nano's runs and 6–13 for Nemotron's, which came second while
another session started work.

| From the end of the speech, median / p90 | Nano | Nemotron |
|---|---|---|
| Last raw word on screen | 0.63 / 0.73 s | 0.58 / 0.66 s |
| Sentence's full stop | **0.66 / 2.30 s** | 2.13 / 2.37 s |
| Bear's tidied sentence replaces the raw text | **1.62 / 4.93 s** | 2.27 / 8.16 s |

- Bear itself takes a median 103 ms and 122 ms per sentence; the gap is
  the sentence wait.
- Both chains tidied 58 sentences.
- The p90s are long sentences that ran over several utterances, waiting 4 s
  after a word a sentence doesn't end on.
- The median sentence is tidied 0.65 s sooner with Nano, because Nano
  closes it without the wait.

## Hotkey mode

150 simulated holds (18.3 minutes of audio), each replayed as one session:
the hold, the audio in real time, then the release. Cleanup off.

| | Nano | Nemotron |
|---|---|---|
| Holds typed (of 150) | 144 | 142 |
| Typed where the other typed nothing | 2 | 0 |
| Word error rate, agreed refs (81 holds, 755 words) | 2.5% | 2.5% |
| Word error rate, closer voter (147 with a reference) | **7.4%** | 9.0% |
| Holds with fewer errors (agreed refs) | 8 | 5 |
| Last words after release, median / p90 / max | −0.16 / 0.15 / 0.67 s | −0.20 / 0.08 / 0.23 s |

- **Word disagreement** between the two, on the 142 holds both typed: 9.4%.
- **Latency.** Negative means the VAD had ended the last utterance before
  the key came up, 0.6 s after the speech. Nano's slowest hold is a long
  passage decoded whole at release.
- **The 11 holds over known segments:** both type in 4, Nano alone in 1,
  neither in 6.
- These holds ran before the window bound was added. Holds are at most
  30 s, so the bound changes little here.

## Cost

**This machine** (32 threads, 30 GB), each chain alone on the same
5-minute public stream described below. Cleanup off, Nano with the 12 s
window. The load average was 2.4 before Nano's run and 4.1 before
Nemotron's.

| | Nano | Nemotron |
|---|---|---|
| CPU time over 305 s of stream | **28.8 s** (0.09 of a core) | 242.6 s (0.80 of a core) |
| Peak RSS | 1,138 MB | 945 MB |

Nemotron runs on the app's default of 8 threads, and Nano on 4. Nemotron
encodes every 1.12 s chunk as it comes, speech or not. Nano encodes only
the VAD's utterances, once each when they end.

**NICO-TOP** (Ryzen 7 6800H, 32 GB, Windows): `nanochain.exe` was
cross-built here and copied over with its DLLs. Both chains ran the same
5-minute stream, 35 LibriSpeech clips with gaps of 0.7–4 s (public audio
only), with cleanup off. Nemotron used the app's default of 8 threads and
Nano 4. The runs waited until CPU load fell under 15%, but the machine's
WSL runner then picked up work, so the load during them is given too.

| | Nano, 12 s window | Nano, unbounded | Nemotron |
|---|---|---|---|
| CPU time over 305 s of stream | **105 s** | 187 s | 715 s |
| Peak working set | 1,148 MB | 1,646 MB | 781 MB |
| Decode, median / p90 / max | 361 / 794 / 1,349 ms | 493 / 2,485 / 2,856 ms | — |
| Last word on screen, median / p90 | 1.00 / 1.60 s | 1.09 / 2.60 s | 0.69 / 0.76 s |
| Sentence's full stop, median / p90 | **1.00 / 1.56 s** | 0.96 / 2.33 s | 2.25 / 2.49 s |
| Load before / average during (% CPU) | 19 / 48 | 8 / 9 | 7 / 21 |

Nano's sooner full stop here also comes from the early close (see the
correction under the verdict).

- On the laptop, Nano decodes about 4 times slower than on this desktop,
  so its words land 0.3 s later than Nemotron's rather than 0.07 s.
- Nano's peak RAM most likely follows ONNX Runtime's memory arena, which
  grows to the largest window decoded. That would explain why bounding the
  window also lowered it.
- The gate takes a median 94 ms per utterance there, 20 ms here.

**Download**

| | Nano chain | Nemotron |
|---|---|---|
| Recognizer | 515 MB (encoder 372 MB, decoder 143 MB, int8) | 662 MB of files, a 464 MB archive |
| Tagger | 27 MB (int8) | — |
| Tokenizer and vocabulary | 2 MB | included |
| Total on disk | 544 MB | 662 MB |

- Nano's files compress to about 324 MB with gzip.
- Silero (0.6 MB) and Bear (2.85 GB) are shared by both chains.

## Integration plan

What it takes to ship Nano as a recognizer choice. Nemotron stays the
default.

> **As built (2026-12-11).** The plan below shipped with these changes.
> No `nano` cargo feature: `NanoAsr` builds everywhere, Windows CI
> included. No `tokenizers`: `bd_asr` encodes special words with its own
> SentencePiece BPE over `vocab.txt` (NFKC, then the lowest-id merge),
> which matched `tokenizers` on all 20,021 words of a test list, Unicode
> and emoji included, so the model ships no `tokenizer.json`. The tagger
> comes as its two files from k2-fsa's Hugging Face repo at a pinned
> commit, not the 111 MB archive. `load_streaming_asr` takes the
> recognizer instead of a second `load_nano_asr`. Sentence ends (item 5)
> use no `Hold` enum and never close early: `hold` returns
> `Held { text, goes_on }`, and `goes_on` (p(end) below 0.5) makes the
> listener wait the longer wait. `ort` gets the onnxruntime library's
> path explicitly (beside the executable, or `ORT_DYLIB_PATH`), so
> nothing is looked up on `PATH`. Nano's per-utterance log lines reach
> telemetry under a budget of their own (`docs/telemetry.md`). `ort` is
> 2.0.0-rc.15: rc.12 deadlocked, instead of returning an error, when the
> library couldn't be loaded. The settings window's Recognition model
> page:
>
> ![The Recognition model page, with Nano in use](2026-12-nano-recognition-page.png)

1. **The setting.** `Settings` gains `recognizer: nemotron | nano`, shown
   in the settings window beside cleanup, and changing it reloads the
   engine as a cleanup change does. `engine/load.rs` picks the loader; the
   `load` telemetry event's `asr` field (hard-coded `"nemotron"` today)
   reports the choice. Each segment's `settings` gains it too, so exports
   can filter on it with `--setting`.
2. **The models.** Two new manifest entries in
   `crates/bd-models/manifest.toml`:
   - `asr-cohere-transcribe-2-nano-int8`: our ONNX export (encoder,
     decoder, `vocab.txt`, `tokenizer.json`). It is hosted on Hugging Face
     under `joeleaver`, as Bear is. Nano is Apache 2.0, so the attribution
     names Cohere and the license.
   - `tagger-zipformer-small-audioset-int8`: sherpa-onnx's
     `audio-tagging-models` release archive, taking only `model.int8.onnx`
     and `class_labels_indices.csv`.

   `models::speech()` lists the `required` models today. It must instead
   follow the setting, so first run downloads only the chosen recognizer,
   and switching offers to download the other.
3. **The recognizer.** A new `bd-asr` module, `nano.rs`, behind a `nano`
   feature, with `NanoAsr: StreamingAsr`. That keeps the app on one
   pipeline path (`Recognizer::Live`) in both modes. It brings in two new
   dependencies:
   - `ort` (load-dynamic), pointed at the `onnxruntime` library that
     sherpa-onnx already ships, so no new DLL;
   - `tokenizers`, used only to turn special words into Nano's tokens. It
     could be replaced by a small SentencePiece lookup over `vocab.txt`,
     since the trie only needs each word's pieces.

   `setup.rs` gains `load_nano_asr(store, hotwords, boost)` beside
   `load_streaming_asr`.
4. **The gate.** It sits inside `NanoAsr`, run on each utterance before it
   is decoded, not in `bd-pipeline`. It is part of what makes Nano usable
   on its own, Nemotron doesn't need it, and inside the recognizer it can
   reuse the utterance's audio and its early decode. `bd-asr` already
   depends on sherpa-onnx, which has `AudioTagging`. The threshold becomes
   a `NanoConfig` field.
5. **Sentence ends.** Nano's p(. ? !) is computed in `NanoAsr` and acted on
   through `StreamingAsr::hold`. Today a `None` from `hold` means "can't
   hold, finish now", which the listener (`stages/listen.rs`) already
   handles by finishing at once. That is exactly an early close, which
   the correction above rules out: an integration should keep the sentence
   wait for Nano too, and use p(end) only to lengthen it. What follows
   applies if a later, better-calibrated signal makes an early close safe.
   One gap:
   if an earlier stopped utterance is still waiting when `hold` returns
   `None`, the listener overwrites it. The prototype dodges this by
   reporting text early in `feed`. The real fix belongs in the trait and
   the listener:
   - `hold` returns `Hold::Wait(text)`, `Hold::Ended(text)` or
     `Hold::Unsupported`;
   - the listener finishes the waiting utterance with the ended one.

   This needs tests beside `tests_hold.rs`. `sentence_wait.rs` stays as it
   is for Nemotron and for the utterances Nano leaves open.
6. **Special words.** The words flow as they do today:
   `vocabulary.hotwords()` → `set_hotwords(words, boost)` at load, and on
   each change through `Command` → `report.control` → `asr.set_hotwords`.
   `NanoAsr::set_hotwords` tokenizes each word with Nano's tokenizer and
   rebuilds the trie. The boost slider maps to the trie's
   per-word bonus. The decoder report tuned that bonus to 14; the slider's
   range has to be mapped onto it, and that mapping isn't measured. Whether
   the "heard as" spellings help Nano at all is untested: the trie only
   needs the word itself.
7. **Windows packaging.** No new DLLs: `ort` loads the `onnxruntime.dll`
   that ships beside `sherpa-onnx-c-api.dll`. `ORT_DYLIB_PATH` is set at
   start to the copy beside the executable, so a different
   `onnxruntime.dll` on `PATH` can't be picked up. The `ort` API version
   must match the shipped runtime (`api-24` worked against 1.13.8's build),
   which is checked when the sherpa-onnx version is bumped.
   `scripts/package-windows.ps1` needs no change for the models, which are
   downloaded. The cross-build (`scripts/cross-build-windows.sh`) built
   `nanochain.exe` with the app's flags and no changes.
8. **Telemetry.** New log events from the recognizer: the gate's
   probability and decision, the early close's p_end, and decode times.
   These are what the next round of tuning needs.

**Still missing before shipping**
- **A gate for background voices.** The labelled segments show both
  chains typing distant TV, and Nano more often because it hears more. A
  level or distance check before the recognizer is the likely shape (Joe's
  note on one clip). The labelled clips are its first test cases.
- **Words while speaking.** Periodic decodes while the person talks are in
  the prototype (`--partials`) but weren't measured. Each one re-encodes
  the utterance, so on a laptop they cost CPU in proportion to how often
  they run.
- **Capitals across a window restart.** When a window restarts
  mid-sentence, Nano starts the next one with a capital. Bear fixes most of
  this when cleanup is on. Carrying the last few words as a text prompt is
  the better fix, and is untested.
- **Early sentence ends on real speech.** Since measured: wrong too often
  (see the correction above).
- **Special words on testers' own lists.** Telemetry no longer carries
  them, so this was measured only on the decoder report's clips.
- **A laptop run with Bear.** NICO-TOP was timed with cleanup off only.
- **A sherpa-onnx VAD error, in both chains.** One unit logged
  `circular-buffer.cc:Get Invalid n` twice, from the shared Silero
  segmenter. It didn't stop the replay, and it isn't specific to Nano.

## Listening kit

66 clips in the scratchpad, never in the repo, since they are testers'
own words:
- the 41 known segments where Nemotron typed nothing live;
- the 25 replay utterances where only one chain typed.

`index.html` shows each clip's audio, what each chain typed, and a
speech / not-speech / unclear choice. **Save labels** writes `labels.tsv`.
`clips.tsv` lists the same rows. Joe's labels on 20 of the known segments
are scored under "Always listening"; the rest are unlabelled.

## Reproducing

```
# build (outside the repo; the sherpa-onnx bd2 build from scripts/build-sherpa-onnx.sh)
SHERPA_ONNX_LIB_DIR=… cargo build --release --features gpu      # in /mnt/data/cohere-eval/full/rs
scripts/build_sessions.py <units> <exports…>                     # telemetry → continuous streams
scripts/build_holds.py <units> <holds> 150                       # simulated hotkey holds
run_units.sh <units> <out> nano|nemotron 4 --cleanup off --threads 3
scripts/analyze.py <units> <nano out> <nemotron out> --kit <kit>
scripts/analyze_holds.py <holds> <nano out> <nemotron out>
scripts/score_ref.py <parakeet.tsv> <granite.tsv> <hyp.json>
scripts/make_kit.py <units> <kit>
```
