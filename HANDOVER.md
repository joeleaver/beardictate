# beardictate — handover

Last updated: 2026-12-23 (0.1.33 published for Windows and Linux, site v37). Read this, then
[DESIGN.md](DESIGN.md), which is canonical for *what* we're building. This
file is *where things stand*.

## Start here (2026-12-23: 0.1.33 published for Windows and Linux, site v37)

**0.1.33 is published** (2026-12-23, site v37, from main `bc70109`, PR #40;
built from `02da397`, the same tree; 0.1.32 pruned on both). It holds the
Special words fields, the Settings rework and list mode, each below. Joe's
call: Will tests it, with no hand check first.

- **Smoke test** on NICO-TOP from the installed build: Nemotron and Nano, both
  with Bear, special word lists and names in capitals all gave the right text;
  Nano + Bear types the same as 0.1.32; uninstalled cleanly.
- **Started on its real desktop** (12 s, NVIDIA, then AMD only): stays up, no
  errors. Started over SSH (session 0, no screen), it logs `the GPU device was
  lost (Destroyed); replacing it` several times a second without end; 0.1.32
  logs nothing there. Not seen on a real desktop. rinch puts no limit on
  repeated losses (`device_loss.rs`), so look for that line in testers' logs.
- **Not tried on Windows by hand:** everything in the lists below. Linux was
  built with `scripts/package-linux.sh` and not run as the app from the
  package.

**In 0.1.33: the Special words fields** (2026-12-22). They copy,
cut, paste, select with the mouse and take dictation: rinch's `clipboard`
feature was off, and the pinned rinch had no mouse selection in text fields
and dropped text Windows types with `SendInput`, so rinch moved forward about
3,900 commits. Leaving an edited field no longer rebuilds its row, which took
the keyboard from the field just clicked (`window/words_tests.rs`).

- **Still to check by hand:** on Windows, dictate, copy, paste and select in
  every Special words field, and look over every Settings page, the bear, its
  menu and the Bear Pad. Nothing on the new rinch was tried on Windows.
- **Known:** on X11, beardictate's own paste (only when a text can't be typed)
  types "v" into its own fields: the Ctrl of the chord is lost there.

**In 0.1.33: Settings reworded and regrouped** (2026-12-22). Six
pages (DESIGN.md, "Settings window"); one Models page in place of two; the same
words in the window, menu, tooltip, Bear Pad and notifications.

- **"Commas and periods next to a closing quotation mark" now works with
  Bear,** by a rule after the model (DESIGN.md). Still to do: dictate a
  few quotations with the real Bear model, on both choices: it's only been
  tested with made-up model answers.
- **The site** went out with it: its help and download
  pages name the new pages and labels, and Settings opens `help.html#commands`,
  `help.html#word-breaks` and `download.html#alpha`. The home page still says
  "post-processing": left as it is on purpose.
- **Still to check on Windows:** look over every page, scrolled to its end, and the first-run
  card; the tray's tooltip and menu (Dialog grayed out without Tidy up); a
  shortcut another program holds (General shows the key with a note under it);
  a notification.

**In 0.1.33: list mode reworked** (2026-12-23, for Will: "still
unusable"; DESIGN.md, "List mode never starts a line"). It never starts a
line, leaves no space at the end, and gives a later sentence in an item its
capital. Its erasing and retyping came from the live words and the finished
ones reading the mode and the passage at different moments; that's settled
once an utterance now, in ordinary dictation too. The setting "Allow short
pauses within a list item" is gone (its key in a saved file is ignored).
Titles end without a space.

- **Still to check by hand on Windows** (nothing tried there, or by a
  person's voice), with Nemotron and then Nano, in Word or Google Docs
  and in Notepad: a bulleted list with Enter pressed after each item (no
  space before the next, no capital, no period, nothing erased); the same
  saying "new line"; an item of two sentences with a pause between them; a
  stop mid-item, then going on; a name first; list mode from the menu and by
  voice; a title, then Enter, then dictation; a list in the Bear Pad, with
  Tidy up on; between two items, a click on the next bullet (no space), and
  a click on the bear or a pick from its menu (a space, nothing run
  together).
- **Tried on Linux** in the real app (X11, a recorded computer voice, a
  terminal showing every key): items, "new line", Enter by hand, a title.
- **If a space comes before items after Enter there:** another program is
  taking the key press first (`bd-platform` `windows/hands.rs`).
- **After release:** Will's list sessions in telemetry, for `retyped`.

## Earlier: 0.1.32 (2026-12-17, site v36)

**0.1.32 is published** (2026-12-17, site v36, from main `65152c0`, PR #35;
0.1.31 pruned on both). Waking by the hotkey or the app now cuts the
utterance under way, as a sleep always did, so nothing said while asleep is
typed (DESIGN.md "Always listening"). Before, an utterance begun asleep was
typed whole. What's heard asleep is also marked so by the pipeline
(`Transcribed`/`Partial` `asleep`) and never recorded in telemetry, also
while the last sentence is still being finished (docs/telemetry.md).

- **The trade-off:** a first word begun before the press is lost.
- **Smoke test** on NICO-TOP from the installed build: the same text as
  0.1.31, uninstalled cleanly. The wake itself is proved by tests
  (`tests_sleep.rs`, `unasked_tests.rs`), not tried there by voice. Linux
  built with `scripts/package-linux.sh`; not run as the app here.
- **To check after release:** on 0.1.32, no first sentence after a wake with
  more audio than the time since waking, and no first words lost often.
- **Known, small:** audio captured in the tens of ms before the press can be
  taken in after it (`engine.rs`'s `select!` has no order between the two).

## Earlier: 0.1.31 (2026-12-16, site v35)

**0.1.31 is published** (2026-12-16, site v35, from main `abc10e7`, PR #34;
0.1.30 pruned on both). A Nano special word written in capitals is biased
capitalized ("FENN" as "Fenn"); the vocabulary's replacement still types
the listed capitals. Biased in capitals, it pushed the decoder into writing
capitals, misspelling the rest of the sentence: a Windows tester's clip was
right at 2.5 and garbled at 3 on 0.1.30, and 20 made-up names in capitals
garbled the false-insertion clips at 3. Details: the "0.1.31" section of
[docs/research/2026-12-nano-dots.md](docs/research/2026-12-nano-dots.md).

- **Smoke test** on NICO-TOP from the installed build: as for 0.1.30 (all
  right), plus the 20 made-up names in capitals (`kit-0.1.31\smoke\caps.words`):
  Nano at 2.5 and 3.0 typed the three false-insertion clips unchanged.
  Uninstalled cleanly. Linux built with `scripts/package-linux.sh`; not run
  as the app here.
- **To check after release:** the tester's sessions on 0.1.31 at boosts up
  to 3: no sentence in capitals, no special words in place of ordinary ones.

## Earlier: 0.1.30 (2026-12-15, site v34)

**0.1.30 is published** (2026-12-15, site v34, from main `3587cb1`, PR #33;
0.1.29 pruned on both). A Nano special word's bonus now grows with its
tokens: 2 × boost per token, counting at most four (was 7 × boost for any
word), so a short name can't win over an ordinary word on a token or two.
The slider's recommended band is 2–3 (was 1.5–2.5) and new installs start
at 2.5 (was 2; saved settings keep theirs). Name recall on the vocab bench:
74/88 at 2 (73), 80 at 2.5 (78). Of 48 ordinary clips with 20 short
made-up names listed (`eval/insertions/`), none changed up to 3 (0.1.29:
21 at 3); Nemotron none at 2–3 either. A Windows tester's clip that 0.1.29
got wrong at 2.5 is right up to 3.5. Every candidate rule and its numbers:
the "0.1.30" section of
[docs/research/2026-12-nano-dots.md](docs/research/2026-12-nano-dots.md).

- **Smoke test** on NICO-TOP from the installed build: Nemotron with Bear
  on `paused.wav --realtime --no-dialog`, and Nano with and without Bear,
  gave the full text; warm-up fingerprint as for 0.1.27. With the made-up
  common-words list (`kit-0.1.30\smoke\common.words`) Nano at 2.0, 2.5 and
  4.0 typed the "Good morning" clip (as "Gud", the list's fix-up) and the
  held pair right; 0.1.29 strung names in at 4.0. With the 20 short
  made-up names (`names.words`), Nano at 2.5 and 3.0 and Nemotron at 2.5
  typed the three false-insertion clips unchanged. Uninstalled cleanly.
  Linux built with `scripts/package-linux.sh`; not run as the app here.
- **To check after release:** the tester's sessions on 0.1.30 (their
  setting is 2.5): no special words in place of ordinary ones.

## Start here (2026-12-15: 0.1.29 published for Windows and Linux, site v33)

**0.1.29 is published** (2026-12-15, site v33, from main `ec875aa`, PR #32;
0.1.28 pruned on both). Nano no longer loops on special words of any
shape: each special word earns its bonus once per decode (words already in
the held stream's prefix count), and only where it ends as written, so a
short word that starts a longer one ("Mid" going on to "Midnight", made up)
gets nothing for it. Words Nano has as one token in any case aren't
biased. A decode with special words that still repeats is decoded again
without them. Name recall on the vocab bench: 73/88 at 2 (unchanged), 78
at 2.5 (77). The app looped where `bd file` on the saved clip didn't
because its VAD-cut, held stream made the loop stop short of the length
limit, so it was typed. Details: the "0.1.29" section at the end of
[docs/research/2026-12-nano-dots.md](docs/research/2026-12-nano-dots.md).
#31 closed.

- **Smoke test** on NICO-TOP from the installed build: Nemotron with Bear
  on `paused.wav --realtime --no-dialog` and Nano with and without Bear gave
  the full text; with a made-up list holding common words
  (`kit-0.1.29\smoke\common.words`) Nano at 2.0 and 2.5 typed the made-up
  "Good morning" clip and a held pair of sentences right (the list's own
  "Gud: good" fix-up typed "Gud"). At 4.0, past the recommended band, it
  strung several made-up names in place of words, each once, no loop.
  Uninstalled cleanly. Linux built with `scripts/package-linux.sh`; not run
  as the app here.
- **To check after release:** the tester's sessions on 0.1.29: no repeated
  special words, and how often the warning "Nano's decode went round in a
  loop with the special words" appears (it should be rare).
- **Closed in 0.1.30:** at boosts above 2.5 a decode could still put
  several different special words in place of what was said, at most once
  each, because a word's bonus was the same whatever its length (boost ×
  7). Now 2 × boost per token, counting at most four; the band is 2–3 and
  the default 2.5 (the "0.1.30" section of the research doc).

## Start here (2026-12-15: 0.1.28 published for Windows and Linux, site v32)

**0.1.28 is published** (2026-12-15, site v32, from main `cea48fe`, PR #30;
0.1.27 pruned on both). It fixes the real cause of Nano's rows of dots or
dashes: punctuation-only special words that share a token took turns
earning the special-words bonus, so the decode ran to its limit (on any PC)
and 0.1.27's guard typed nothing. Now only words with a letter or digit are
biased (both recognizers; marks still come through the fix-up list), Nano
skips words it has as single tokens (they were being inserted), and the trie
lets at most two special words in a row earn until a word with a letter is
said. Details and measurements: the correction at the top of
[docs/research/2026-12-nano-dots.md](docs/research/2026-12-nano-dots.md).
Name recall on the vocab bench is unchanged (69/88).

- **Smoke test** on NICO-TOP from the installed build: Nemotron with Bear on
  `paused.wav --realtime --no-dialog` gave the full text; Nano (store
  `D:\beardictate\nano-store-0.1.27`, model unchanged) heard `paused.wav`
  with and without Bear; with a made-up punctuation-heavy word list
  (`kit-0.1.28\marks.words`) Nano at boost 2.0 and 2.5 and Nemotron typed
  the JFK clip whole, and the log said `Nano's special words listed=2
  biased=1`. Warm-up fingerprint as for 0.1.27. Uninstalled cleanly.
  Linux built with `scripts/package-linux.sh`; not run as the app here.
- **To check after release:** the tester's sessions on 0.1.28: Nano typing
  their words with their list, and the `Nano's special words` line.
- **Open:** #31, two cases where a real word doesn't end a run of special
  words (a name gets less help; neither can loop).

## Start here (2026-12-15: 0.1.27 published for Windows and Linux, site v31)

**0.1.27 is published** (2026-12-15, site v31, from main `baf3c6a`, PR #29;
0.1.26 pruned on both). Windows packed and smoke-tested on NICO-TOP from the
installed build: Nemotron with Bear on `paused.wav --realtime --no-dialog`
gave the full text; the new Nano downloaded through `bd models download`
into a fresh store `D:\beardictate\nano-store-0.1.27` in 15 s, verified, and
`bd file --asr nano` heard it all, with and without Bear (the raw stream
types "numbers by Friday…" and takes it back, as 0.1.26 does; what's typed is
right). Its warm-up there (Zen 3+, no AVX-512): `heard_k` 1.2845, `heard_v`
1.1955, `speech` 0.0304, 1 token, 13764. Uninstalled cleanly. Linux built
with `scripts/package-linux.sh` (needs GLIBC 2.43); not run as the app here.

**0.1.27 aimed to fix Nano typing only ". . . ." or "- - - -"** for a Windows
tester, blaming MLAS's u8s8 integer kernels. **That theory was wrong**
(corrected 2026-12-15, 0.1.28): the cause was the tester's punctuation-only
special words. Words that share a token ("-" and "------") took turns earning
the special-words bonus, so the decode ran to its 256-token limit on any PC.
0.1.27's guard then typed nothing. 0.1.28 fixes the bias itself; the
correction and the evidence are at the top of
[docs/research/2026-12-nano-dots.md](docs/research/2026-12-nano-dots.md).
What 0.1.27 shipped, all kept:

- **Model:** Nano re-exported with unsigned int8 weights (`export.py`,
  `QuantType.QUInt8`; Hugging Face commit `ba0b7503`), id
  `asr-cohere-transcribe-2-nano-uint8`. The signed one stays in the manifest,
  retired, so Settings › General offers to delete it. WER is unchanged within
  0.05 points (model card).
- **Guard:** a decode that reaches its 256-token limit is a `CutOff`; if its
  last 64 tokens repeat with a period of 8 or less, nothing is typed and
  `Nano's decode ran away, so nothing is typed` is logged as a warning, with
  the period and token. A long decode that doesn't repeat is kept and logged.
- **Fingerprint:** `Nano warmed up` now logs what the encoder heard of the
  warm-up audio and the first token decoded, so a broken PC shows in the
  session's telemetry before anyone speaks (docs/telemetry.md has the values
  a healthy PC gives).
- **To check after release:** the tester's sessions on 0.1.27: their
  `Nano warmed up` line against the values in docs/telemetry.md, and any
  runaway warnings.

## Start here (2026-12-12: 0.1.26 published for Windows and Linux, site v30)

**0.1.26 is published for Windows** (2026-12-11, site v29, from main `3ffec09`;
0.1.25 Windows pruned). **Linux 0.1.26** followed on 2026-12-12 (site v30,
from main `bd22dd1`, `scripts/package-linux.sh`; 0.1.23 Linux pruned): Linux
had been left at 0.1.23 since 0.1.24, so Linux installs saw no update. Its news is Cohere Transcribe 2
Nano as a second recognizer, chosen on Settings › Recognition model (#27);
Nemotron stays the default. WHATS_NEW says what each is good at and how to
switch. Packed and smoke-tested on NICO-TOP from the installed build: Nemotron
with Bear on `paused.wav --realtime` gave the full text (with Dialog off;
`bd file` defaults to Dialog on, where Bear quotes plain sentences, the
RETRAIN item); Nano downloaded through `bd models download` (the app's
downloader) into a fresh store `D:\beardictate\nano-store-0.1.26` in 474 s,
verified, and `bd file --asr nano` heard it all, with and without Bear,
though it split "a pause. In the middle of it" at the file's long pause.
Uninstalled cleanly. The update's signature checks against the app's release
key. PR #28 also fixed Linux CI: Nano's tests open onnxruntime by path, so a
cached build needs `ORT_DYLIB_PATH` (set in ci.yml).

### 0.1.25 (2026-12-01, site v28)


**0.1.25 is published for Windows** (2026-12-01, site v28, from main `6ce8202`;
0.1.23 and 0.1.24 Windows pruned). Packed and smoke-tested on NICO-TOP (its
test installs are `a1db5116` and `38529140`, not testers). Not tried on a real
microphone first (Joe: let testers' telemetry show it). Version bumped and
WHATS_NEW written, with everything below up to "0.1.24 (`6e1affb`…" in it.

**After 0.1.24, in 0.1.25: microphone recovery** (`engine/mic_recover.rs`,
`mic_stream.rs`, `telemetry/watch.rs`; DESIGN.md "Always listening"). A lost
microphone is one episode until audio arrives, the chosen one is looked for
before the default, and telemetry says what each try delivered, the error
codes, microphones coming and going, sleep, the OS build and drivers
(docs/telemetry.md "Microphone recovery"; the server needs no change). Why a
USB microphone stops delivering isn't known: that telemetry is to settle it.
A reload frees the old models, the cleanup model on its own thread too,
before it loads the next, and goes from loading straight to listening. The
loader's thread does both (`engine/loader.rs`), as freeing them waits out the
job that model is on; quitting meanwhile waits for the freeing and loads
nothing. A cleanup model that panics on its own thread is gone until the next
load: what's dictated stays as dictated, and it says so once.
Older bugs their reviews found, fixed after (2026-12-01): a wake or sleep read
late shown about a microphone that's off (DESIGN.md "Always listening"); a
microphone and mode changed together left on the old microphone and its gain;
a microphone test's end stopping what wasn't its own, or leaving open what
didn't start; no thread for the loader (a failed load now, the old models
freed by the next one) or for a pipeline stage (the others end first); and the
cleanup model panicking with text cleaned a sentence at a time.
Speech typed unasked, and two more (2026-12-01; `engine/unasked_tests.rs`,
DESIGN.md "A microphone test types nothing"): a sentence being said asleep as
always listening is switched to the hotkey; what a microphone test still had
on its way as it ended; the old microphone's last sentence teaching the new
one's gain; and "go to sleep" read after the microphone went, or even after
it was back, not counting.
Closing Settings (hiding it) left a microphone test on, and nothing dictated
after was typed; it ends with its page now. Nor does a test's start tidy what
was typed before it into the Settings window (DESIGN.md, the same).
A test that hears nothing, and won't by itself, isn't on now (`engine/mic_test.rs`):
it was left on, and dictation after it untyped, when by the hotkey the hotkey
or a lost microphone stopped it, or it was asked for while the models loaded,
after a failed load, or with always listening's microphone off. Two quick
clicks on its button end with none. And a reload begun as "go to sleep" said
before the microphone went was still unread woke it.
Tested with a fake microphone; to check on Windows with a real one: unplug
and replug while awake, sleep the computer, and close Settings during a
microphone test, dictate, and open it again (no test has seen a real window). The 0.1.25 WHATS_NEW section
mentions it, and that `ALPHA-NOTICE.txt` now lists drivers and devices.

0.1.24 (`6e1affb`, merged as `425b6ec`) is published for Windows only (site
v27); Linux stays at 0.1.23, and Windows 0.1.23 is kept as a fallback. It has
#1, #3 (Windows build only), #4, #5, #6 and #7, and the sherpa-onnx `bd2` build. On NICO-TOP: silent
install, `bd file paused.wav --realtime` gave the same final text as 0.1.23,
and `ignore-claude.wav` and `claude-claude.wav` (boosts 2 and 2.75) were right
4 of 4, where the `bd1` library was wrong in 3; uninstalled cleanly. Not
tried on Windows: the app with a live microphone (silent mic, sleep, sentence
wait). Windows CI builds without hotwords, so this check is by hand each
release. After testers update, check telemetry for repeated names, lone names
missed at high boost (the fix's known cost), `mic_silent`/`mic_sound`,
`rejoined`, and sentences lost at sleep.

0.1.23 (`8b59bf7`) is published (site v26, 0.1.22 pruned): `dist/beardictate-0.1.23-linux-x86_64.tar.gz`
and `/mnt/data/beardictate-targets/win-dist/beardictate-0.1.23-windows-x64{-setup.exe,.zip}`,
packed on NICO-TOP, silent-installed, `bd file paused.wav --realtime`
transcribed and tidied right (Bear on the GPU), uninstalled cleanly. Not yet:
deploy the telemetry server, tell the testers (draft reply in that
session's scratchpad). After the testers update, check telemetry for
`mic_reconnecting`/`mic_back`, clipboard fallbacks and "what's new".

**After 0.1.23 (2026-11-26, in 0.1.24): a silent microphone is reopened**
(`engine/mic_silence.rs`, WHATS_NEW 0.1.24). Will's Orca USB mic sent only
digital silence after ~30 first starts of the day (`mic-silent` at 14 s;
chunks kept coming, so 0.1.23's recovery never acted). The silence ends on
the device's side (often when Windows resets it, 6 to 25 min after boot); an
early reopen or restart can stay silent. Now a stream that never sent sound
is reopened after 8 s, then 10/20/30 s and every minute, the bear amber
meanwhile (state `Reconnecting`; Windows hides his notifications). New
telemetry: `state` `mic_silent`/`mic_sound`, and the `mic` kind (format,
first-seconds level, exact zeros or not). Proved by tests only. To check
on NICO-TOP: mute the mic in Windows' sound settings with always listening
on, expect amber within ~10 s, unmute, expect it back within a minute.
After Will updates: `mic_sound`'s `silent_ms`/`reopens`, and `mic` `level`
`zeros`. `engine.rs`'s status code moved to `engine/status.rs`.

**Sleep keeps the sentence being said** (2026-11-27, in 0.1.24, tests
only; WHATS_NEW 0.1.24). Will's "one-word dictation does nothing": sleep
by hotkey overtook an utterance the VAD hadn't ended, so its text reached
the voice wake gate after it closed (26 sentences in his 0.1.23 telemetry,
the last live text 0 to 1.7 s before `asleep`, no `transcribed`). Now
sleep cuts the utterance in progress (`Segmenter::cut`, `stages/segment.rs`)
and it's typed, full stop and all, before the bear sleeps; live text is
gated at take-in (DESIGN "Always listening"). After Will updates: segments
whose last event is under 2 s before `asleep` should all have
`transcribed`. Quitting mid-sentence still loses it (the engine stops
reading the pipeline's events before it drains); a choice for Joe.

**A name in the word list typed several times** (2026-11-30, in 0.1.24;
WHATS_NEW 0.1.24). Will's "Claude Claude Claude" was the beam search, not
him: the hotword boost (per token; "Claude" is five) paid for a whole extra
word on frames where the model itself heard nothing, before and after the
real one, and a name cut short ("Claud") kept its boost at the end. Fixed
in the decoder (`scripts/sherpa-onnx-hotword-starts.patch`, build bd2): a
hotword can't start where blank (after its penalty) is the best token (NeMo's own
decoder has a rule like it), and an unfinished hotword's boost doesn't help
pick the result. Replayed on 130 of the tester's clips with "Claude" heard
live: repeats at boost 2.75 41 → 1, at 2 15 → 1 (the one left is a clip
where the name really was said several times), clips where "Claude" was
found 83 → 84 and 76 → 83. Cost, at 2.75 only: of 20 clips of the name
alone, found in 13 → 9 (9 → 9 at 2). On TTS with a known script,
too many "Claude"s in 16 of 40 → 0, invented names found (of 88)
49 → 49 (at 2: 42 → 41; at 3: 51 → 50). Stutters
("I I I", "very very") are unchanged: they don't come from the boost. The
blank penalty (1.0, from Parakeet) raises the repeats but isn't the cause,
and stays: without it 200 ordinary clips lose 62 words of 1267.

**Next idea for pauses:** fillers ("um") in the listener's UNFINISHED words,
so it waits.
**The sentence wait is a setting** (in 0.1.24, tests only; Writing ›
Pauses, `sentence_wait_secs`, 1–3 s, default 1.5), with a wait suggested
from the user's own pauses once 150 are kept (`sentence_wait.rs`,
`engine/pauses.rs`, `sentence-pauses.json` in the state dir; DESIGN
"Pauses"). Telemetry: `settings`' `sentence_wait_secs`, and `state`
`sentence_wait_suggested_secs` when the suggestion changes. To check in a
build: the slider and the suggestion line render, "Use" sets it, and after
Will updates, what he's offered and whether he takes it.
`engine.rs`'s settings code moved to `engine/apply.rs`.

From the Windows tester's notes (10-26 to 11-08) and their telemetry; all
proved by tests only, not yet in a build or by voice:
- **The microphone comes back by itself** (`engine/mic_recover.rs`). Their
  USB mic was invalidated by Windows (WASAPI 0x88890004) about daily; the
  app recorded it as off, and the hotkey and bear only raised a hidden
  notification, so it "turned itself off and refused to come back". Now:
  reopen at once, then every 2/5/10/15 s; a stream with no chunks for 6 s
  counts as lost; new `State::Reconnecting` (amber bear, tray dot, menu
  "try now"; hotkey/bear try at once). Telemetry `state`
  `mic_reconnecting`/`mic_back`. Try on NICO-TOP by unplugging a USB mic.
- **A taken hotkey is retried** (`hotkey_wiring.rs`, moved out of
  `ui.rs`): Ctrl+Space was held by another program at each day's first
  start; we tried once. Now every 5 s for a minute, then every 30 s; only a
  change to the shortcut rebinds. A taken shortcut is an
  `engine::Warning::ShortcutTaken` (the bear's "!", tray menu and tooltip,
  Settings › General); warnings are typed now (`Warning`: quiet, clipboard,
  shortcut). Checked in a nested KWin with two copies on one display: the
  second warned, then took the key 10 s after the first quit.
- **Seen in that check:** with the bear on, rootless Xwayland in the nested
  KWin segfaulted ~2 s after the bear window opened (X11 bear untried
  before). Could be Xwayland-in-nested-KWin only; try the bear on a real
  X11 session.
- `hyphen`/`dash` spoken marks, dates and years under the style guide
  (`bd-commands` `dates.rs`), spaces in special words (`<space>`,
  `bd-vocab` `spaces.rs`), no capital after a comma across utterances
  (`bd-pipeline` `sentence.rs`, `bd_vocab::is_name`). See DESIGN.md
  "Command pass". Both of the last two apply in the Bear Pad too.
- The tester never used list mode or the case modes (they ask for both);
  tell them where they are. Questions after a comma: RETRAIN.md 10.
- **Words that couldn't be typed** (`engine/inject.rs`): the modifier
  wait is 8 s, pieces left on the clipboard are gathered, and the bear's "!"
  says so (55 clipboard fallbacks in two weeks for the Windows tester, the
  notification hidden each time).
- Second Windows install (`c544…`, RTX 5070 Ti): the same microphone
  dropouts; it never had a post-processing model, so no tidying at all
  (the model is still never chosen automatically).
- Checked: the tester's special words (brackets, `@`, `!`) load as Nemotron
  hotwords fine; the 10-30 "no response after adding a word" was the app
  asleep (speech while asleep isn't in telemetry).
- **"What's new"** (`whats_new.rs`, `window/news.rs`): at the first start
  of a new version the settings window opens with a dialog of
  `crates/bd-app/WHATS_NEW.md`'s sections since the version that ran last
  (`last-version` in the state folder; an install from before it sees this
  version's; a fresh install nothing). About has a "What's new" button.
  **Releasing: write the version's `## x.y.z` section before building**;
  `package-linux.sh`, `cross-build-windows.sh` and `site/publish.sh add`
  refuse without it. 0.1.23's is written. Seen working in a nested KWin
  (no tray there, so "Got it" hiding the window again wasn't seen).
- Telemetry server: an export that failed mid-query answered 200 with no
  body (looked like "0 lines"); now 503, or a cut-off response
  (`telemetry/server.js`). Not deployed.

## Earlier open items (2026-10-19)

1. **rinch 57bc511d** (wgpu 30, Vello 0.11, winit 0.31 beta 4) was pinned
   from 08db3d8 to 0.1.32, with no `[patch.crates-io]` left. Joe checked the bear
   on KDE Wayland (2026-10-28); the Windows GUI on it is untested, so try
   it on NICO-TOP before the next release goes out.
2. **The bear's default place**: near the bottom right of the screen (Joe).
   Needs the monitor's size from rinch; not started. `pad_window.rs`
   `load_bear` is where a missing position falls back.
3. **Settings telemetry**: 0.1.17 is the first build that sends a
   "settings" event. Check one arrives (`telemetry/pull.sh export … --setting
   dialog=true` returned nothing on release day, as expected).
4. **Not tried by real voice yet**: "bear, wake up / delete / undo / send it
   / clear / start a list / end the list" (Piper can't say "bear"). The bear
   and its menu are untried on Windows and X11.
5. **In 0.1.21 (2026-10-20)**: case modes ("bear, title case /
   lowercase / all caps / normal case", or the bear's menu; `bd-pipeline`
   `case.rs`), like list mode: until switched back, not saved, not tidied,
   special words keep their spelling. Proved by pipeline tests; not yet by
   voice in the app.
5. **Released since (written 2026-10-20), testers' asks**: special-word spellings may
   hold `<new line>`/`<paragraph>` (`\n`, `\n\n`) breaks (bd-vocab
   `breaks.rs`, typed by the command pass even with break commands off);
   Writing › Spelling, American by default or British (no "leave it")
   (bd-vocab `spelling.rs`, a fixed word list; applied before the special
   words and to the tidy-up's output; British-only twins like cheque/tyre
   only ever become American). Nemotron mostly writes American, now and then British (4 of 18 in a tester's spelling test; same with greedy and beam+hotwords, so nothing of ours steers it).
6. **0.1.19 (2026-10-20)**: with automatic updates on, the app restarts
   into a waiting update after 30 minutes with nothing going on
   (`engine/idle_update.rs`; the next start stays asleep, told by a
   `quiet-start` file; a build that failed to install never triggers it).
   Settings › General: how long until it stops listening (5–60 min,
   never); Post-processing: where the tidying model runs (automatic or
   processor only). Proved by tests; the restart not yet seen happen.
7. **Also in 0.1.19**, from the Windows tester's telemetry**: other
   voices in the room aren't typed or sent (more than 15 dB below the
   user's learned level, `bd-pipeline` `voice.rs`), it goes back to sleep
   after 10 minutes unspoken to (Settings › General: 5–60 min or never), and "microphone is quiet" shows on the
   bear (amber "!"), the tray tooltip and menu and Settings › Microphone,
   not only as a notification (Windows silenced it). DESIGN.md "Always
   listening", docs/telemetry.md (`far`, `unspoken_to`). Proved by tests
   only; not yet tried by voice in the app. After release, check
   `transcribed` events with `far: true` against testers' own levels.
6. Smaller: the Post-processing model is never chosen automatically; the
   KDE portal keeps its own copy of the shortcut (documented); Nemotron
   sometimes misses a real sentence end across a pause. Command hotwords were
   tried and rejected (they made Nemotron hear commands in noise).

## Decisions already made (don't re-litigate)

- Pipeline: hotkey → cpal capture → Silero VAD → **Nemotron Speech Streaming
  0.6B English, 1120 ms** (int8, sherpa-onnx, fed live; the only recognizer
  since 2026-10-19, replacing Parakeet Unified, whose code is gone) → deterministic spoken-command pass → **cleanup LLM** with a
  word-diff **guardrail** → text injection (type, else paste).
- **The bear on screen** (Joe, 2026-10-19, replacing "no floating overlay"):
  a small glowing bear, on by default, shows the state, starts and stops
  dictating on a click and opens the tray's menu on a right-click; it is the
  Bear Pad window's other shape (DESIGN.md). The tray icon stays. Hotkey is a **toggle** by default; hold-to-talk is optional.
  Bindings are **always at least two keys**, no lone modifiers, on every OS.
  Exceptions → rate-limited OS notifications. Windows first-run has a
  "pin the bear to the taskbar" step; optional start/stop click sound.
- **Windows is first-class**; Linux (KDE Wayland is Joe's desktop) and macOS follow.
- UI toolkit is **rinch** (Joe's own, ~/dev/rinch). Hotkeys, tray and
  notifications are rinch features, built there, not worked around here.
- Models ship **separately**, downloaded on demand from a pinned, hashed
  manifest. Cleanup is a user-selectable catalog with a hardware-measured
  default (see DESIGN.md "Cleanup model choices").
- Cleanup model plan: stock Qwen3 now; fine-tuned **Qwen3 0.6B/1.7B/4B "Bear"**
  models later (Apache-2.0, so we can host them; Gemma is HF-gated).
- Conventions: files ≲500 lines, clippy-clean, correctness over expediency,
  no TODO stubs. Commit trailer:
  `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Repo state

Public: https://github.com/joeleaver/beardictate (MIT). Branch `main`.

| Crate / dir | State |
|---|---|
| `bd-core` | **Committed.** Traits `Asr`, `Cleanup`, `Injector`; `AudioSegment`, `CleanupRequest`, `InjectOutcome`, `Style`. |
| `bd-models` | **Committed.** Manifest (`manifest.toml`, pinned HF commit SHAs + sha256), store (`BD_MODELS_DIR` override), resumable verified downloader, folder import. 44 tests. Catalog Qwen3 entries use prompt template `generic-v1` (the earlier `qwen3-cleanup-v1` never existed in bd-cleanup). |
| `bd-audio` | **Committed.** cpal capture via `rtrb` lock-free ring, rubato resampling, 300 ms pre-roll, device fallback, RMS level. Recommend enabling its `pipewire` feature on Linux. |
| `bd-asr` | **Committed.** `NemotronAsr` + `Segmenter` (Silero). WER 0 on the test wav; CPU RTF ≈0.15–0.24 on a loaded box. sherpa-onnx links **shared** (see below). |
| `bd-commands` | **Committed.** Spoken-command rules + prose false-positive tests. |
| `bd-cleanup` | **Committed.** Prompts, guardrail, `LlamaCleanup` (llama-cpp-2, `vulkan` feature), `HttpCleanup`, `examples/bench_cleanup`. Output tidying also unwraps an answer echoed in `"…"` and turns straight quotes into the style's marks (`quotes.rs`). |
| `bd-platform` | **Committed.** Windows SendInput/paste/UIPI (cross-checked with `cargo xwin clippy`, **never run on real Windows** — see `crates/bd-platform/WINDOWS_TESTING.md`); Linux XTest + RemoteDesktop portal/libei (live-tested only in a nested KWin). `prepare()` triggers the Wayland permission dialog; `INJECTED_MARKER` in `dwExtraInfo` lets rinch's keyboard hook ignore our own keystrokes. |
| `eval/`, `training/` | **Committed.** ~150 original cases + UK set, `score.py`, runner, Gutenberg corpus fetch, pair generator, fine-tune recipe. |
| `bd-pipeline` | **Committed.** Threads segment → ASR → (commands, cleanup, join), `Event` stream out, `Feeder` handle in. Scratch-that drops queued/in-cleanup segments, restores quote state; `ScratchTooLate` otherwise. The caller delivers text (so hold-to-talk can queue until key-up). |
| `bd-vocab` | **Committed.** The user's names/invented words: a list (`Ysolde: Ussel, Isolde`) giving ASR hotwords plus a whole-word fix-up pass before the command pass. See `eval/vocab/README.md` for the measurements. |
| `bd-app` | **Committed.** The tray app, binary `beardictate` (rinch main 422eaa56). Tray glyph states, hotkey toggle (default Ctrl+` = `Ctrl+Backquote`). Always listening by default (DESIGN.md "Always listening"): mic stays on, "bear, wake up"/"bear, go to sleep" or the hotkey switch typing; tray menu: wake/sleep, turn microphone off/on, Settings…, quit. With it off, the hotkey starts and stops mic and dictation as before. `scripts/e2e-nested.sh <wav> <secs> voice` tests it. Settings window (sidebar: General, Microphone, Post-processing, Writing, Special words, About); the Post-processing page holds Tidy up, Dialog, "Runs on" (`tidy_device`: automatic or processor only; the 2026-10-20 Windows telemetry showed the RX 5600 XT decoding at ~15 tokens/s, so the CPU may be faster there) and the model manager (models.rs: catalog cleanup models, download with progress/cancel/resume, delete; `Command::ModelsChanged` reloads when on "auto"); special words live in settings.toml as `word_groups` (each group and word has an on/off; the old flat `special_words` list moves into a "My words" group on load; starter entry: beardictate ← bear dictate, bare dictate). Engine thread owns mic+pipeline; typing thread; settings file watched. Special words, hotword strength (slider), paragraph and quote options apply to the running pipeline at once (`Feeder::reconfigure`); only the cleanup model or models folder reloads. `beardictate --toggle`, single instance, window fallback with no tray, log at `~/.local/state/beardictate/beardictate.log` (the previous run's kept as `beardictate.log.1`; it records each heard segment's number and word count, joins, voice-wake drops and empty results, never the words). Install: `scripts/install-linux.sh`. E2E: `scripts/e2e-nested.sh <wav>`. UI checks: build with `--features debug` (rinch-debug) and drive it with the rinch MCP server, or set `RINCH_DEBUG_PORT` and speak its framed JSON protocol, inside a private X server and D-Bus. |
| `bd-cli` | **Committed.** Binary `bd`: `file`, `mic` (Enter toggles, `--inject`), `models list/download/verify/import`, `devices`, `eval` (outputs.jsonl for `score.py`). Features `vulkan`, `pipewire`. |
| `design/` | **Committed.** Design-canvas source (`.dc.html` artboards). |

Uncommitted work in the tree belongs to those subagents. If they finished
before this session ended, their output is already committed; if you find
uncommitted files under those paths, **verify then commit** (see checklist).

**Never `git commit -a` while subagents are working** — it sweeps their
half-written files into the commit. Always `git add <paths>` / `git commit -- <paths>`.

### Checklist for each finished crate before committing
```bash
export CARGO_TARGET_DIR=/mnt/data/beardictate-targets/main
export BD_MODELS_DIR=/mnt/data/beardictate-dev/models
cargo test -p <crate>
cargo clippy -p <crate> --all-targets -- -D warnings
wc -l crates/<crate>/src/**/*.rs   # nothing far over 500
```
bd-platform's Windows half: `cargo xwin check -p bd-platform --target x86_64-pc-windows-msvc`
(and clippy for that target). Its live tests may only run inside a nested
`Xvfb` display, **never on Joe's live desktop.** eval/training: `pytest eval/tests`
in the venv `/mnt/data/venvs/beardictate`.

If a crate is half-done with no agent running, re-brief a new agent with
the crate's section of DESIGN.md plus "only touch this crate, own
CARGO_TARGET_DIR under /mnt/data/beardictate-targets/, don't commit, report
API + tests".

## Next steps (in order)

**Redesign of how words reach the page** (Joe, 2026-10-19; DESIGN.md
"Where words go", "5. Cleanup LLM"). Testers said classic mode took so long
they wondered if it worked, and cleanup quoted lines that weren't dialog.
- Done: the four modes became `destination` (app/pad) + `tidy`; Nemotron
  1120 ms for everything (catalog entry, required at first run; the 560 ms
  and Parakeet entries stay, not required); cleanup warmed up at load; the
  sentence hold is 1.5 s, longer only while the next utterance is being
  spoken (6 s cap); raw text when cleanup is 4 s behind; cleanup context
  only from the last 90 s, 600 chars; a new passage after 60 s of silence
  or when another app has the focus (`bd_platform::FocusProbe`; not on
  Wayland); "bear, clear" closes a voice-opened quote. `bd file --realtime`
  feeds audio at speaking pace and `-v` shows each text's wait.
- Done (3): with tidy on in your app, words are typed as spoken and each
  sentence is tidied in place on the cleanup thread (DESIGN.md "Tidying in
  place"); guards: still all there, within 15 s, same app (not on Wayland),
  at most 400 characters back; text that didn't land starts a new passage.
- Done (4): voice edits in your app, "bear, change/delete/undo" on what
  was typed in the last 60 s (DESIGN.md "Voice edits in your app").
  Checked with tests and `bd file --stream` on Piper TTS spelled "Bear.";
  not yet by voice in the app.
- Done (5): Parakeet removed (`ParakeetAsr`, `setup::load_asr`, `bd`'s
  non-streaming path; `--stream` is still accepted, hidden). The tests read
  `test_wavs/en.wav` at the root of `BD_MODELS_DIR` and transcribe with
  Nemotron. The manifest marks Parakeet Unified, Parakeet v3 int8 and
  Nemotron 560 ms `retired`: never downloaded, and the General page offers
  "Delete them" while any is on disk (careful on Joe's machine: the dev
  models folder still holds them for the eval scripts). CI: the Windows job
  builds with Ninja and the MSVC environment (the Visual Studio generator
  never built llama.cpp's Vulkan shader tool, so CI had never passed) and
  runs Nemotron greedily on the stock library; a new Linux job builds our
  sherpa-onnx (cached) and runs clippy, the tests and `bd` with hotwords.
- Done (6): punctuation at pauses. A full stop was added at every pause,
  mid-sentence too; now Nemotron's stream is held over a pause and the next
  words decide (DESIGN.md "Pauses", `stages/listen.rs`). Checked with
  `bd file --realtime` on Piper TTS with paused sentences; not yet by
  voice in the app.
- Done (7): spoken punctuation in the app ("comma", "period", "question
  mark", "exclamation point"…; Writing › Punctuation, on by default). It was
  only a `bd` flag, so testers' marks were typed as words. A mark said alone
  after a pause joins the utterance before it (`stages/listen.rs`), so the
  sentence is tidied once with it; `compose::join` lets a mark replace the
  one the recognizer put there. Checked with `bd file` on Piper TTS.
- Done (8): Dialog split from Tidy (Joe, 2026-10-19): a peer of Tidy up on
  General and in the tray, off by default. Off, `keep_dictated_quotes`
  (bd-cleanup guardrail) takes out quote marks the model added and no
  paragraph starts per speaker; Bear, trained on novels, quoted every short
  line. `bd --no-dialog`. Retraining Bear with a dialog tag is the lasting
  fix. "Cleanup" is "Post-processing" everywhere in the app (the site's
  help page still says cleanup).
- Done (9): the bear on screen (DESIGN.md), on by default: state glow,
  click to dictate, drag, right-click for the tray's menu. Settings words made
  consistent: dictating, wake up/go to sleep, Tidy up, Dialog,
  Post-processing (the model and its page, whose own Off/On is gone: an old
  `cleanup = "off"` becomes `tidy = false`), Bear Pad, the bear's menu. The
  bear and the pad are one window (the pad's process); Tidy up and Dialog are
  on the Post-processing page. Tried in a nested KWin (bear, pad with the bear
  in its title, close back to the bear, menu, click); dragging the bear by
  hand not yet re-tried after it went haywire with its own drag start, and
  not yet on Windows or X11.
- Done (10): numbers and lists (Joe, 2026-10-19; testers asked). Numbers
  stay as said; "numeral …" gives digits (25, 21st, 4:30 p.m., 3.5); a
  Writing setting writes them as a style guide does (`bd-commands`
  `numbers.rs`). List mode ("bear, start a list" / "bear, end the list", or
  the bear's menu): items with no capital and no recognizer's full stop,
  not tidied (`stages/list.rs`; reworked 2026-12-23); never saved. The
  site's help page has a "What you can say" guide, linked from Writing.
  Piper can't say "bear" well enough for Nemotron to hear it, so the list
  commands are proved by a pipeline test, not by audio.
- rinch: the bear's drag and its see-through background are rinch#1597
  (layer-shell drag waits for the frame; GPU alpha mode), merged.
- Upgrading installs download Nemotron 1120 ms (464 MB archive) through the
  first-run card at the next start. Not yet tried in the app itself: only
  the pipeline tests and `bd file --stream` here and on NICO-TOP.

1. ~~Land the four in-flight pieces~~ (done).
2. ~~**bd-core tweaks**~~ (done) suggested by the ASR agent, worth taking:
   `AudioSegment.start_sample: u64` (alignment/gap detection) and
   `Asr::transcribe(&self)` (sherpa recognizer is stateless per call).
   From the platform agent: add a default `Injector::prepare()` (Wayland
   portal approval through the trait object); `InjectOutcome::Pasted`
   should carry `restored: bool` (restore can be off/skipped/failed); and
   **hold-to-talk**: injection waits for modifiers to be released, so with a
   held hotkey the pipeline must queue injection until key-up (or hold
   bindings must avoid modifiers). Check what the cleanup agent asked for too.
3. ~~**Pipeline + `bd` CLI**~~ (done, see "Running it" below) (`crates/bd-cli`, binary `bd`): a pipeline module
   (threads + crossbeam channels: segmenter → ASR → commands → cleanup →
   sink, cleaning sentence N while N+1 is spoken; context buffer of our own
   last ~2 paragraphs). Subcommands: `bd file <wav>`, `bd mic` (Enter to
   toggle in the terminal; stdout sink, optionally `--inject`), `bd models
   list|download|verify`, `bd eval` (writes outputs.jsonl for
   `eval/score.py`). Consider putting the pipeline in its own `bd-pipeline`
   crate so the rinch app reuses it.
4. Re-run the eval baselines on an **idle** machine (everything measured so
   far was under load avg 17–34).
5. Fine-tune Bear models per `training/README.md` (rent a GPU; Joe has the
   JarvisLabs skill). They must beat Gemma 4 12B on the eval to ship.
6. ~~rinch app~~ first version done (`bd-app`). Next for it: Joe's first run on
   KDE Wayland (shortcut + remote-input portals untested), a settings window
   (rebind hotkey, mic, models), first-run flow (DESIGN.md "UI"), rinch
   notifications (#1535) instead of notify-rust, Windows build/test.

## Running it (Joe's machine)

```bash
export CARGO_TARGET_DIR=/mnt/data/beardictate-targets/main BD_MODELS_DIR=/mnt/data/beardictate-dev/models
cargo build --release -p bd-cli --features vulkan,pipewire
B=$CARGO_TARGET_DIR/release/bd
$B models list                      # Qwen3 1.7B and 4B are imported (hard links to /mnt/data/models)
$B file some.wav -v                 # text on stdout, per-segment timings on stderr
$B mic                              # Enter to start/stop; add --inject to type into the focused window
$B eval --cases eval/cases.jsonl --out /tmp/x && python eval/score.py eval/cases.jsonl /tmp/x/outputs.jsonl
```

- Default cleanup is the largest installed catalog model (Qwen3 4B here);
  `--cleanup off|ID|file.gguf` or `--cleanup-url`.
- **sherpa-onnx is linked shared**, not static: static onnxruntime and
  llama.cpp each bring `std::regex` template instances built by different
  GCCs, and one binary with both aborted in `free()` while loading the VAD.
  sherpa's build script copies `libsherpa-onnx-c-api.so` and
  `libonnxruntime.so` (DLLs on Windows) next to the binary; `bd-cli/build.rs`
  sets rpath `$ORIGIN`. **Packaging must ship those libraries with the app.**
- **Releases link our own sherpa-onnx build** (2026-10-18): v1.13.8 plus
  upstream PR #3895 (`scripts/sherpa-onnx-3895.patch`, its `sherpa-onnx/csrc`
  part only), which adds `modified_beam_search`, and so hotwords, to the
  streaming NeMo transducer (Nemotron). Stock 1.13.8 rejects it with
  "Unsupported decoding method". The C API is untouched: the same 173
  `SherpaOnnx*` exports, the same onnxruntime 1.28.2 bytes, the same imports
  (Windows: static CRT, like upstream's shared-MT build). Master is not
  usable: it added a trailing field to `SherpaOnnxOfflineRecognizerConfig`,
  which the 1.13.8 crate would misread. Ours on top since bd2:
  `scripts/sherpa-onnx-hotword-starts.patch` (above).
  - `scripts/build-sherpa-onnx.sh linux|windows` clones v1.13.8, applies the
    patches and builds just the shared libraries into
    `$CARGO_TARGET_DIR/sherpa-onnx/v1.13.8-bd2-<linux-x64|win-x64>/lib`,
    laid out like the crate's prebuilt download, and prints that folder.
    It skips the build when the folder exists, and a failed build resumes.
    Linux builds in upstream's release container
    (`quay.io/pypa/manylinux2014_x86_64`, gcc 10, glibc 2.17), so it needs
    docker. Windows uses cargo-xwin's clang-cl toolchain
    (it needs ninja and LLVM, like the cross-build). Each takes a few minutes.
    Bump `build_id` in the script when a patch or the options change.
  - The app and `bd` turn Nemotron's beam search on only with the
    `nemotron-hotwords` feature: the stock library exits the process when
    asked for it, so it can't be tried and fallen back from. The three
    scripts below always build with it.
  - `install-linux.sh`, `package-linux.sh` and `cross-build-windows.sh` run
    it, export `SHERPA_ONNX_LIB_DIR`, and copy the sherpa-onnx and
    onnxruntime libraries from that folder, not from `target/release`.
    (A later plain `cargo build` re-runs sherpa-onnx-sys's build script,
    which puts the stock libraries back in `target/release`.)
  - A plain `cargo build`, CI and the native `package-windows.ps1` build
    still use the stock 1.13.8 download. Nemotron decodes greedily there,
    and beam search fails. To develop Nemotron hotwords:
    `export SHERPA_ONNX_LIB_DIR="$(scripts/build-sherpa-onnx.sh linux)"`.
  - Checked 2026-10-18. Parakeet Unified `bd file --cleanup off` gave
    byte-identical text with our libraries and with stock, with and
    without `--words`, on 18 clips on Linux and 5 on NICO-TOP. Nemotron 1120 ms
    int8 with `modified_beam_search` and hotwords decoded on both
    ("Berdictate" became "beardictate").
  - Drop all of this when a sherpa-onnx release includes #3895 and the
    crate is updated to it (carry hotword-starts over unless it has that fix:
    `crates/bd-asr/tests/hotwords.rs` tells). Check that release's C API structs against the
    crate first.
- `--words FILE` turns on hotwords (`NemotronConfig::hotword_boost`, beam
  search, per-stream word list) and the fix-up list. Not yet in the cleanup
  prompt: the guardrail already stops the model changing those words.
- Qwen3 1.7B mostly echoes its input (keeps fillers). 4B cleans fine.
- With cleanup **off**, delivery is immediate, so "scratch that" is always
  too late (`ScratchTooLate`). By design, per DESIGN.md; revisit if it bites.
- `bd mic` was only checked to open the device and quit; not yet dictated
  live, and `--inject` not tried on the live desktop.
- `bd devices` (bd-audio `list_input_devices`) also lists outputs/sinks under
  PipeWire. Worth fixing in bd-audio.
- Test audio: Piper TTS works through the venv's `sherpa_onnx`
  (`vits-piper-en_US-ryan-medium` in the dev models dir).

## The app on Joe's machine

Installed 2026-10-14 night under `~/.local` (`scripts/install-linux.sh`), not
autostarted; `~/.config/beardictate/settings.toml` has
`models_dir = "/mnt/data/beardictate-dev/models"`. First launch on KDE
Wayland should ask twice: approve the global shortcut, and allow remote
input (kept in `~/.local/share/beardictate/portal-token`). Reinstall after
changes: `CARGO_TARGET_DIR=... scripts/install-linux.sh`.

- Tested only in a nested KWin on a rootless Xwayland (X11 hotkey, XTest
  typing), via `scripts/e2e-nested.sh`. XTEST from X clients does not reach
  the Xwayland that a nested KWin starts; use a separate `Xwayland :99
  -rootless`, and send a throwaway key (F24) first.
- Mic opens only while dictating (`keep_mic_open = true` to keep pre-roll).
- Changing cleanup/paragraphs/quotes/words reloads all models (~2–5 s).
- After 60 s idle, the next dictation is a new passage (no context).

## External dependencies

- **rinch** (joeleaver/rinch), being worked by Joe's "Rinch" Desktop session:
  - [#1521](https://github.com/joeleaver/rinch/issues/1521) global hotkeys — **priority**
  - [#1520](https://github.com/joeleaver/rinch/issues/1520) tray runtime icon/tooltip/menu, checkable items, bindable left-click, tray-only app — **priority**
  - [#1522](https://github.com/joeleaver/rinch/issues/1522) OS notifications (until then, `notify-rust` behind a small trait)
  - [#1519](https://github.com/joeleaver/rinch/issues/1519) non-activating windows — general rinch feature, **not** on our path
  Status (rinch session, 2026-10-14 evening): **#1527** (tray) in its fix
  round, merges once green, ETA hours; **#1531** (macOS
  `ActivationPolicy::Accessory`, `TrayIconBuilder::with_id`) merges right
  after it. **#1530** (hotkeys) still in adversarial review, no ETA. API as
  below, unchanged. To build early: git deps on `branch = "fix-1520"` /
  `"fix-1521"` pinned by `rev`, copy rinch's `[patch.crates-io]`
  (wgpu/winit forks); the two branches don't contain each other, so both at
  once means waiting for main. #1526 and #1522 not started. Earlier report:
  **#1530** (hotkeys: `rinch::hotkey::register`, feature `global-hotkeys`;
  press/release on main thread, rebind, `Conflict` error, sided/modifier-only
  keys like RightCtrl, `HotkeyCapture`, `Binding::SystemChosen` for the
  Wayland portal) and **#1527** (tray: non-blocking `set_icon`/`set_tooltip`/
  `set_menu`, `MenuItem::checkbox/radio` bound to a Signal, `on_activate`,
  `WindowProps::visible=false` for tray-only). Follow-ups #1528 (macOS
  no-Dock activation policy), #1529 (per-app ksni tray id).
  Gotchas for the app:
  - **Ship a real `.desktop` file on Linux.** The KDE GlobalShortcuts
    portal needs one for an unsandboxed app (rinch writes a NoDisplay stub
    if missing, but ours should be proper).
  - **rinch#1526:** `system-tray` + `file-dialogs` together panic on Linux
    when a file dialog opens. "Import model folder…" needs a file dialog:
    don't enable both until #1526 is fixed (or pick the folder another way).
  - macOS: chord hotkeys need no permission; modifier-only ones need Input
    Monitoring (first-run onboarding step).
  The Rinch session said it would message the beardictate session as each
  lands; check `gh issue view <n> -R joeleaver/rinch` rather than relying on that.

## Website and publishing installers (beardictate.jkbase.app)

The site is live as jkbase project `beardictate`: a static site with landing,
download and help pages, source in this repo's `site/` (deployed with the
`jkbase` CLI; `../jkbase` is only the hosting platform, not where the site
lives). It hosts only the installers; the app downloads models
from the pinned URLs in `crates/bd-models/manifest.toml`. Deploys use Joe's
`~/.jkbase` credentials. **Ask Joe before every deploy.**

Publish a build (the download list is data, `public/downloads/releases.json`):

    cd site
    ./publish.sh add windows 0.1.0 <path/to/beardictate-0.1.0-windows-x64-setup.exe>
    ./publish.sh add windows 0.1.0 <path/to/beardictate-0.1.0-windows-x64.zip>
    ./publish.sh check     # every listed file present, size + SHA-256 match
    ./publish.sh deploy    # check, then `jkbase deploy`

Then commit `site/public/downloads/releases.json`. The binaries are gitignored, so
the checkout you publish from holds the only copy; `deploy` refuses if a
listed file is missing or its hash differs. Platforms: windows, linux, macos;
the button label follows the extension (override with `--kind "…"`).
`prune <platform> <n>` keeps the newest n versions, `remove <file>` drops
one. A page-only change is the same `./publish.sh deploy`. The project was
created with `jkbase project create beardictate`. Details: that folder's
README.md.

**Released:** 0.1.22, published 2026-10-22 (site v25; 0.1.21 pruned), from main `a549c6f`, from a Windows tester's telemetry: special words take `\r`, `\r\n`, `<enter>`, `<return>`, `<br>` as line breaks (they had typed "A:\r B:"); a tidied piece sent before its sentence ended keeps its last mark ("…life," had come back "…life." with more to come); listed words keep their capitals after cleanup; new users' beardictate also hears "fair dictate", "er dictate"; telemetry `retyped` for the app's own take-backs, so `scratch` is only "scratch that"/undo. Windows packed and smoke-tested on NICO-TOP. **Build machine:** `ninja` and unversioned `llvm-lib` were gone after a package reinstall; the build ran with `/usr/lib/llvm-21/bin` on PATH and a pip-package ninja, and llama.cpp's cached CMake configure had to be repointed (`CMAKE_MAKE_PROGRAM`) or removed. Fixed for good the same day without root (sudo is blocked in agent sessions): `~/.local/bin` holds a real `ninja` (Kitware's 1.13, copied from a pip wheel) and links to `/usr/lib/llvm-21/bin`'s `llvm-lib`, `llvm-dlltool`, `llvm-readobj`, `llvm-ar`, `llvm-rc`, `llvm-mt`, `llvm-ranlib`; the cached CMake configures point at that ninja; `cross-build-windows.sh` falls back to the newest `/usr/lib/llvm-*/bin` and names a missing tool before building. `sudo apt install ninja-build llvm` would also do, and is harmless alongside. Tell the Windows tester about Dialog (they asked for quotes; it's off for them) and that "er dictate" goes in their own beardictate word.
- **Released:** 0.1.21, published 2026-10-20 (site v24; 0.1.20 pruned), from main `9c019d2`: case modes; Writing › Spelling from VarCon (`crates/bd-vocab/data`); telemetry records panics (and a last run that never quit), caps repeated log messages, and keeps llama.cpp's buffer-size and graph-split lines. A Windows tester's RX 5600 XT decodes Bear at 83 ms/token against 38 on its Ryzen 7800X3D (Vulkan, AMD's driver, no int dot): worth a Q8_0 Bear trial on that card.
- **Released:** 0.1.20, published 2026-10-20 (site v23; 0.1.19 pruned), built from main `0c8da86`: a pick in the bear's menu no longer also clicks the bear (it had toggled dictation and seemed to switch the microphone off); a special word's own last mark replaces the recognizer's ("A: B:." had become "A: B:—"); Writing › Spelling (American or British); `<new line>`/`<paragraph>` in special words; Settings reopens on its last section. Case modes (`c2d088c`) came after and aren't in it. NICO-TOP's D: refused new files for a while that afternoon ("A device which does not exist was specified"); Joe fixed it.
- **Released:** 0.1.19, published 2026-10-20 (site v22; 0.1.18 pruned), from main `8f86514`: other voices in the room aren't typed or sent; back to sleep when unspoken to (Settings › General, 10 min default); the quiet-mic warning stays visible; where the tidying model runs (Post-processing); telemetry `typed` outcome, `load`, `update` events and log budgets; the updater checks by the wall clock and restarts into a waiting update after 30 minutes idle. Windows packed and smoke-tested on NICO-TOP as for 0.1.18. Testers on 0.1.13–0.1.18 still need one restart to reach it.
- **Released:** 0.1.18, published 2026-10-20 (site v21; 0.1.17 pruned), from main `d7a7d84`: rinch pinned to rinch#1597's merge a3de4b99 (the bear's drag and see-through glow). Windows packed and smoke-tested on NICO-TOP over SSH (install, `bd file paused.wav` with `BD_MODELS_DIR=D:\beardictate\sherpa-bd\store`, which has Nemotron 1120 ms and Bear; `cli-models` has no Nemotron; uninstall). Joe's rules for that machine: scratch on D: only, compile here, never touch WSL or the oxidegen runner's tasks.
- 0.1.17 (2026-10-19, site v20, main `c49a607`): the app sends its settings at start and on each change, so `pull.sh export --setting dialog=true` (telemetry server v3) finds dictation by mode; data from before 0.1.17 has none.
- Windows: `beardictate-0.1.21-windows-x64-setup.exe` and a `.zip`, cross-built here (`scripts/cross-build-windows.sh`) and packed with Inno Setup on NICO-TOP; unsigned; cleanup on the GPU through Vulkan (backends loaded at run time, CPU fallback), ships the VC++ runtime app-local.
- Linux: `beardictate-0.1.21-linux-x86_64.tar.gz` from `scripts/package-linux.sh`; needs glibc 2.43+.
- Telemetry server: jkbase project `beardictate-telemetry` (v3, 2026-10-19: read endpoints, settings filter), https://beardictate-telemetry.jkbase.app, code in `telemetry/` (README: deploy, `export.js`, stats). Secrets `ALPHA_KEY` (also `~/.config/beardictate-release/telemetry-key`, which the build scripts compile in) and `S3_ACCESS_KEY`/`S3_SECRET_KEY` (object-store key JKBA5E4618E888AAAFE6, bucket `telemetry`). The install `0badc0ffee…` (app `test`) is the deploy check.
- Updates: installed copies (the Windows installer, Linux install.sh) check `downloads/releases.json` every 6 h, download the newest build for their platform (Windows `Installer`, Linux `Archive`), check its SHA-256 and Ed25519 signature, and install at the next start or from "Restart to update" (`crates/bd-app/src/update.rs`). `publish.sh add` signs with `~/.config/beardictate-release/update-signing.pem` (made 2026-10-18; **back it up**: without it no installed copy accepts an update). A build updates only to builds of its channel: `stable` unless built with `BD_UPDATE_CHANNEL` (then publish with `--channel NAME`; the page hides those). Tested 2026-10-18 on Linux (nested KWin) and NICO-TOP; versions before 0.1.8 have no updater, so testers install 0.1.8 by hand once.
- New release: bump `version` in Cargo.toml, `scripts/package-linux.sh`, ask the Windows session to build the same commit, `site/publish.sh add …`, `prune <platform> 1`, deploy (Joe's OK), commit `releases.json`.
- The binaries live in `site/public/downloads/` (gitignored) and `/mnt/data/beardictate-targets/win-dist/`.

## Telemetry (testers' logs)

The server is live, and every build from 0.1.9 sends telemetry (see
"Telemetry server" above; contract: `docs/telemetry.md`). Any agent reads it
with `telemetry/pull.sh stats | export <out.jsonl> [--install <id>]
[--since <date>] | audio <key> <out.flac>`, which uses the read key in
`~/.config/beardictate-release/telemetry-read-key` (server secret
`READ_KEY`, made 2026-10-19; the app's key can only send). Write exports
outside the repo: they hold testers' words. Skip the install `0badc0ffee…`
(the deploy check). A tester's own log
(`~/.local/state/beardictate/beardictate.log` on Linux) has segment numbers,
timings and joins, but never the words. `beardictate.log.1` beside it is the
run before's, or the part before of this run (a log is at most 5 MB, or 10
while it can't be kept as the `.1`).

## Where things live (outside the repo)

- Models (dev): `/mnt/data/beardictate-dev/models/` —
  `asr-nemotron-speech-streaming-en-0.6b-1120ms-int8/` (hard links to the
  bake-off's copy), `test_wavs/en.wav` (which the tests read; copied from the
  Parakeet v3 release), `vad-silero/silero_vad.onnx`. The ASR
  comparison of 2026-10-15 also left v3 int8/fp32, v2 int8/fp16 and Nemotron
  streaming exports under `asr-*`.
- Corpus / training data: `/mnt/data/beardictate-dev/corpus/` etc.
- Build dirs: `/mnt/data/beardictate-targets/<name>/` (root disk is ~93% full —
  keep big things on /mnt/data).
- Stock GGUFs for benchmarking: `/mnt/data/models/{Qwen3-1.7B,Qwen3-4B,Qwen3-8B,gemma-4-12B}/`.
  llama-server: `/mnt/data/llama.cpp/build/bin/llama-server`.
- Python venv: `/mnt/data/venvs/beardictate`.

## Design canvas

Claude Design canvas: https://claude.ai/artifact/So5EqTegtNMQeDsByTWQBt — owned
by the claude.ai account the first session ran under; invisible to other
accounts. Source is in `design/canvas/` regardless. If the Design artifact
type isn't available in a session, the account's Settings › Capabilities →
"Artifacts" is off/greyed (needs "Code execution and file creation" on, or
an org admin: Organization settings › Capabilities / Artifacts).

## Known numbers (all on a heavily loaded box — indicative only)

- Stock cleanup models: only **Gemma 4 12B** handled unmarked dialog (≈5 s GPU);
  Qwen3 1.7B/4B/8B fast but miss dialog inference.
- Parakeet Unified int8 CPU: RTF ≈0.07–0.1 on Joe's segments (v3 int8 was ≈0.15–0.24 on a loaded box).
