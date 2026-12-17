# Alpha telemetry: what the app sends, and how

Alpha builds (cargo feature `alpha`) record what happens in each dictation and
send it to the telemetry server on jkbase, for debugging testers' problems and
for training the next cleanup model. Builds without the feature send nothing.
Joe, 2026-10-18: everything on for alpha (stated at install), audio included,
an anonymous id per install. Joe, 2026-10-19: every build is an alpha build
for now, the site's included; the release scripts build with `alpha` and the
key in `~/.config/beardictate-release/telemetry-key`. What users are told:
`packaging/ALPHA-NOTICE.txt` (the installer's first page, the tarball, the
download page).

Only what's said while dictating (listening, or finishing the last
sentences) is recorded: `transcribed`, `partial`, `commanded` and the audio
are dropped while always listening is asleep, so nothing said near the
microphone then leaves the computer (`telemetry::set_dictating`). Up to
0.1.31 a sentence still being said, or waiting to go on, when the hotkey woke
it was recorded whole, the part said asleep too; and so was what was said
just after it was sent to sleep, while the last sentence was being finished.

Nor is someone else's voice while awake (from 0.1.19): a sentence more than
15 dB quieter than the user's own speech (`bd-pipeline` `voice.rs`) is sent
as a `transcribed` event with `far: true`, an empty `text` and no audio, and
its live text (`partial`) is held back. Awake, the app goes back to sleep
after 10 minutes with nothing said to it, or the `sleep_after_mins` setting
(0: never) (a `state` event, `unspoken_to`, with `minutes`).
An alpha tester's room (other people, a video) was recorded for an hour and
a half on 2026-10-20 before this.

This file is the contract between the app (`crates/bd-app/src/telemetry/`)
and the server (`telemetry/`). Change both together; bump `v` when an event's
meaning changes.

## Transport

Base URL: `https://beardictate-telemetry.jkbase.app` (compiled in; `BD_TELEMETRY_URL`
overrides it for testing).

Every request carries `Authorization: Bearer <key>`, the shared alpha key
compiled into alpha builds (`BD_TELEMETRY_KEY` at build time; the server
holds it as the secret `ALPHA_KEY`). It only keeps out strangers and stray
scripts; it's in every alpha binary.

| Request | Body | Answers |
|---|---|---|
| `POST /v1/events` | gzip (`Content-Encoding: gzip`) NDJSON, one event per line, at most 4 MiB compressed, 20 MiB uncompressed | `200 {"accepted": n}` |
| `PUT /v1/audio/<install>/<session>/<segment>.flac` | FLAC, 16 kHz mono 16-bit, at most 4 MiB | `200 {"stored": true}` |
| `GET /v1/health` | | `200 ok` |

Errors: `401` (key), `413` (too big), `429` with `Retry-After` (too many
requests from this install: the server allows 60 requests a minute per
install), `400` (unreadable), `5xx` (retry later). The app retries `429` and
`5xx` with backoff, and drops a batch the server answers `400` or `413`.

## Events

One JSON object per line:

```json
{"v":1,"install":"7f…","session":"a1…","seq":17,"ts":"2026-10-18T16:02:11.482Z",
 "app":"0.1.8-alpha","os":"linux","kind":"transcribed","segment":4,"data":{…}}
```

- `install`: random UUID made at first start, kept in the state folder.
- `session`: random UUID per app run.
- `seq`: per session, from 0; with `session`, unique.
- `segment`: the pipeline's segment id, when the event is about one.
- `data`: the kind's fields, below. Times are milliseconds (`*_ms`), sizes
  bytes unless named otherwise.

| `kind` | When | `data` |
|---|---|---|
| `system` | start | `os_version`, `arch`, `cpu`, `cores`, `ram_mb`, `features` (`["vulkan-dl","nemotron-hotwords"]`…), `gpus`: `[{name, description, backend, free_mb, total_mb}]` as llama.cpp lists them; after 0.1.24 `os_build` (Windows: `26100.2033 (24H2)`; Linux: the kernel's version, which is also its audio and USB drivers') and `drivers` (Windows: the drivers of the audio and USB devices present, `[{class, service, provider, version, date, devices}]`, `class` `audio` or `usb`, `devices` how many it serves; Linux: null). No device names, hardware ids or serial numbers |
| `settings` | start, and each change (list mode by voice too) | the settings file, as saved (word lists included), plus `list_mode`; since 8cff5bb `destination` (`app`/`pad`) and `tidy` (bool) instead of `mode`; from 0.1.24 `sentence_wait_secs` (the listener's wait before ending a sentence, 1–3 s, default 1.5); from 0.1.26 `recognizer` (`nemotron` or `nano`, the speech recognizer chosen on the Recognition model page; absent before, which means `nemotron`). **Not sent before 0.1.17** (the contract said so; the app didn't) |
| `load` | models loaded or failed (at start, and each reload) | `destination`, `tidy`, `asr` (`nemotron`; from 0.1.26 `nano` too: the recognizer the settings chose, also when it failed to load), `cleanup` (name, or null with tidy off), `template`, `gpu_layers`, `n_layer`, `n_ctx`, `threads` (null for a server or no cleanup), `load_ms`, `error` (null when it loaded). **Not sent before 0.1.19** |
| `log` | a warning or error, and llama.cpp's and the loaders' other messages while a model loads | `level`, `target`, `message`. At most 200 warnings and errors a session, and 100 of the loaders' other messages, counted apart (before 0.1.19, 200 of both together, which a model load used up). llama.cpp's line per layer and per tensor is left out from 0.1.19: `load` has `gpu_layers`. From 0.1.21 the same message (numbers aside) is recorded three times, then at its 10th, 100th, 1000th… time with ` (seen N times)`. From 0.1.26, with Nano: its info lines (target `bd_asr::nano`), up to 400 a session, counted apart and each one kept: `Nano's gate` per utterance (`speech`, the tagger's speech probability; `passed`, against the 0.086 threshold; `audio_s`, `ms`) and `Nano decoded` per utterance it heard as speech (`audio_s` of the window decoded, `prefix` tokens forced, `p_end` how sure it was the sentence ended, `ms`), plus `Nano starts a new window` and the load lines. From 0.1.27, `Nano warmed up` (at load) has a fingerprint of how the machine runs Nano: `heard_k`, `heard_v`, the mean magnitude of the encoder's keys and values for the warm-up tone (they vary a little with the onnxruntime build and the processor: 1.2845 and 1.1955 from the Windows build, on a Zen 3+ PC and under Wine on Zen 5; 1.2848 and 1.1759 on Linux), `speech`, the gate's score for it (0.0285 on Linux and under Wine, 0.0304 on the Zen 3+ PC), and `tokens` and `first`, what the decode gave (1 token, id 13764, on every machine that runs Nano right; anything else is the clearest sign of one that doesn't); and two warnings: `Nano's decode ran away, so nothing is typed` when a decode reaches its 256-token limit repeating the same few tokens (`period` of the repeat, `token` the last one's id, `new` tokens, `prefix`, `audio_s`), and `Nano's decode reached its length limit` when one reaches it without repeating (its text is typed). In 0.1.26–0.1.27 the runaways came from special words that are only marks, not from the PC (docs/research/2026-12-nano-dots.md). From 0.1.28, `Nano's special words` when the list is set: `listed`, how many it was given, and `biased`, how many it biases (not those that are only marks, nor those made only of words its vocabulary has whole) (from 0.1.29, whole in any case). From 0.1.29, a warning `Nano's decode went round in a loop with the special words, so it was decoded without them` when a decode with special words was cut off repeating (`ran_away`) or repeats a unit of its new words three or more times over at least half of them: `unit` (words), `rounds`, `words` for that decode, `plain_rounds`, `plain_words` for the one without special words, `kept_plain` whether that one was typed, and `audio_s`, `prefix`, `new` (tokens). Numbers only, never words |
| `state` | dictation starts, stops, wakes, sleeps; list mode switched by voice | `state` (`listening`, `idle`, `asleep`, `cleaning`…; `unspoken_to` with `minutes` when it goes to sleep or stops by itself, from 0.1.19; `mic_reconnecting` with `why` (`lost`, `stalled`, `open_failed`; `silent` from 0.1.24: a reopen of a silent microphone failed) when the microphone went away while always listening, and `mic_back` with `why`, `tries`, `away_ms` when it's back, from 0.1.23 (see [Microphone recovery](#microphone-recovery)); `mic_silent` with `device` when an open stream has sent only digital silence (below -100 dBFS) for 8 s, and `mic_sound` with `reopens`, `silent_ms` when sound came after that, from 0.1.24; `sentence_wait_suggested_secs` (null below 150 pauses) with `pauses` when the sentence wait suggested from the user's own pauses changes, from 0.1.24), or `list_mode` (bool, from 0.1.13) |
| `mic` | microphone opened, and its level over its first 8 s (from 0.1.24; not again for a reopen while it's silent or lost), and closed (after 0.1.24) | `device`, `event`, `detail`: `opened` with the device's own format (`"48000 Hz, 1 ch, F32"`); `level` with `{peak_dbfs, zeros}` (`zeros`: every sample was exactly 0). After 0.1.24, `opened` has `fell_back` (the chosen microphone was missing: this is the default input), and `closed` (the app closed the stream: turned off, reopened while silent, another chosen) has the stream's fields, [below](#microphone-recovery) |
| `device` | a microphone came, went or became the default, as the system reports it (after 0.1.24) | `event`: Windows `added`, `removed` (its endpoint), `active`, `disabled`, `not_present`, `unplugged` (its new state), `default`, `no_default`; Linux `added`/`removed` (an ALSA capture node). `device`: its name when it's the chosen microphone or one the app opened, or tried to, this run, otherwise null; always null on Linux. The system's ids are never sent. At most 300 a session |
| `power` | the computer slept or woke (after 0.1.24) | `event`: Windows `suspend`, `resume`, `resume_by_user` (after `resume`, when a person woke it); Linux `resume` with `asleep_ms`. At most 300 a session |
| `partial` | the streaming recognizer's text so far | `text`, `since_speech_ms` |
| `transcribed` | a segment finished | `text`, `audio_ms`, `level_dbfs`, `gain`, `pause_ms`, `asr_ms` (from the utterance's start; from 0.1.11 it includes the wait to hear whether the sentence went on), `recognizer` (`nemotron`, or from 0.1.26 `nano`: the one the pipeline that heard it was loaded with; `parakeet` only from 0.1.9 and earlier, before 8cff5bb), `audio` (true when its FLAC is sent), `far` (from 0.1.19: someone else's voice, so `text` is empty and no audio). From 0.1.24 a sentence still being said when always listening goes to sleep is finished, and recorded, before the `asleep` state |
| `commanded` | after the vocabulary and command pass | `heard`, `vocabulary` (text after special-word fixes), `commanded`, `actions` (`["new_paragraph", "open_quote", …]`), `pad_command` |
| `cleaned` | the cleanup model ran (a sentence, or a pad paragraph) | `segments`, `context`, `raw`, `names`, `model_output`, `final`, `verdict` (`accepted`/`repaired`/`fell_back`), `reason`, `respelled` `[[heard, word]]`, `removed`, `prompt_tokens`, `reused_tokens`, `generated_tokens`, `prefill_ms`, `decode_ms`, `total_ms`, `pad` (bool) |
| `typed` | text sent to the focused app, once it's typed (or wasn't) | `text`, `take_back` (characters taken back before it), `backend` (`windows`/`x11`/`wayland`), `outcome` (`typed`/`pasted`/`clipboard`/`failed`; `test` in a microphone test, which types nothing: `text` is then as it was heard, before commands and cleanup, after 0.1.24), `restored` (pasted: the clipboard put back), `reason` (clipboard/failed: why), `inject_ms`, `live` (typed while spoken: your app with tidy off), `pad` (the Bear Pad's text, sent; `segment` null). **Before 0.1.19 only `text`, `take_back` and `live`**, recorded before typing |
| `scratch` | "scratch that" / pad undo | `what` (`queued`/`erased`/`too_late`/`pad`), `text`. **Before 0.1.22 `erased` also stood for `retyped`**, so most of them weren't the speaker's |
| `retyped` | the app took back its own text to type it again (from 0.1.22): live words the recognizer changed, a tidied sentence swapped in, a spoken mark replacing the recognizer's | `erased` (what was taken back; the `typed` after it says what replaced it) |
| `rejoined` | in a list, words said after a short pause kept on the same item (from 0.1.24; setting `list_join_pauses`, on by default) | `onto` (the segment whose item it goes on) |
| `pad` | a pad action | `action` (`send`/`clear`/`undo`/`change`/`delete`), `words`, `found`, `sent_chars` |
| `error` | a pipeline stage failed; from 0.1.21 also a crash | `stage`, `message`. `stage: "panic"`: a panic on any thread, with `thread`, `location` and `backtrace` (first 6000 characters), sent at once. `stage: "previous_run"`: at start, the last run on this computer ended without quitting (a crash in native code, a kill, the computer going off), with that run's `session` |
| `update` | at start, and each check for a newer build (from 0.1.19) | `event`: `start` with `auto`, `can_update` (this copy installs updates itself), `channel`, `note` (how the last update went: "Updated to …", "Couldn't install …"), `staged` (a downloaded version waiting), `staged_failed`; or `check` with `result` (`up_to_date`/`ready`/`manual`/`failed`), `version`, `error`; or `idle_restart` (restarting itself into a waiting update after 30 minutes idle) |

`scratch` and a `pad` undo right after a segment are the strongest signs a
segment came out wrong; keep them next to it.

### Microphone recovery

After 0.1.24. An *episode* is from the microphone going while always
listening until audio comes again (`engine/mic_recover.rs`). Its events, all
`state`, carry `episode` (1, 2… in the session):

- `mic_reconnecting`, once, at its start: `why`, and the fields of the
  stream that went (`open_failed`: of the one that didn't open). `code` is
  the failure's when it didn't open (`open_failed`, `silent`), otherwise the
  stream's.
- `mic_reopen`, for each try, when it's over: `try` (from 1), `result`
  (`failed`: didn't open; `stalled`: no audio for 6 s; `lost`: the system took
  it away before any; `replaced`: the app tried again or chose another;
  `off`: turned off; `back`), the stream's fields when a device was
  found to open, whether or not it opened (a busy device doesn't), and
  `error` and `code` when it didn't open or start. Only the first 20 tries,
  every 20th, and those that came out (result, code and device) as none had before.
- `mic_back`, once, when its first audio arrives: `why`, `tries`,
  `away_ms` (from the loss), and the stream's fields but `chunks`. None
  when the microphone was turned off instead. **Up to 0.1.24 it was sent
  when the microphone opened, audio or not**, so one dead microphone sent
  many.

A stream's fields: `device` (the one actually opened), `fell_back`,
`chunks` (received since it was opened), `first_chunk_ms` (from opening;
null: none came), `stream_ms` (from opening to now; when it didn't open, from
starting to, so how long that took), `code` (the last error
it reported, or null). A code is the system's own number (`0x88890004` is
Windows' `AUDCLNT_E_DEVICE_INVALIDATED`) or, without one, the kind of error
(`StreamInvalidated`, `DeviceNotFound`). Of the microphones' names, only
those already sent by `mic` and `settings`, and that of a default input that
didn't open, are in these.

The server and export take any `kind` and fields, so these need neither
changed, and older apps' events stay as they were.

## On the tester's computer

Events are appended to `telemetry/events-<n>.ndjson` in the state folder and
audio to `telemetry/audio/<session>-<segment>.flac`. The uploader sends
what's there every minute, and deletes each file once the server has it.
Caps: 20 MB of events and 200 MB of audio waiting; past them the oldest
audio goes first, then the oldest events. Nothing else is kept. The folder
is deleted when telemetry is off (a release build) and by the Windows
uninstaller.

## On the server

`telemetry/` in this repo: a dependency-free Node server (`server.js`), the
jkbase project `beardictate-telemetry`. Its README has the deploy steps.

- Events: RhypeDB, type `Event` (`telemetry/schema.rhype`): the envelope
  fields as indexed columns, `data` as `Json`, and the event's words (`final`,
  `text`, `heard`, `message` or `raw`, the first there) copied to `text` for
  full-text search. Lines that aren't events are skipped and counted
  (`{"accepted": n, "rejected": m}`); a batch with none is `400`.
- A retried batch can be stored twice; `(session, seq)` is unique, and the
  export drops repeats.
- Audio: the project's object store (bucket `telemetry`, secrets
  `S3_ACCESS_KEY`/`S3_SECRET_KEY`), `audio/<install>/<session>/<segment>.flac`,
  with an `Audio` row per clip (size, time). A clip sent again replaces the
  first. The server keeps audio under a budget (8 GiB by default,
  `AUDIO_BUDGET_GB`) by deleting the oldest clips and their rows; events are
  kept. Without the store's secrets, audio is answered `503` and stays queued
  on the tester's computer.
- `Install` rows count each install's events and audio as they arrive.
- `GET /v1/stats` (with the key): the installs, most recent first, and the
  audio stored against the budget.
- `telemetry/export.js` dumps everything as JSONL, one line per segment with
  its events in order and its audio key, plus one line per session for the
  events about no segment (`system`, `load`, `settings`, `log`).

Each segment's line also carries `settings`: the session's last `settings`
event before it, word lists left out (null before 0.1.17). `GET
/v1/export?setting=dialog=true` (repeatable; `pull.sh export --setting
dialog=true`) keeps only the segments dictated with those settings, and
their sessions' own lines; values compare as text, so any settings key
works (`tidy=false`, `destination=pad`, `list_mode=true`).
