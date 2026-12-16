# Nano typed only dots on one PC (December 2026)

> **Correction, 2026-12-15: the cause was the special words, not the int8
> kernels.** The tester's list had special words that are only marks
> (made-up examples: "-", "------", ".", ".com"), as the app's settings
> allow, each typed for a heard phrase. Nano biased its decode towards
> them too. When two of them share a token ("-" and "------", "." and
> ".com"), the trie's guard, which stopped only the word just completed
> from earning again, was beaten: after one was complete, the other
> started with the same token and earned its bonus, and so on to the
> 256-token limit: ". . . ." or "- - - -". One alone ("-") was put between
> the words said ("- I - try - it"). 0.1.27's warm-up fingerprint on the
> tester's PC matched the reference exactly, and every utterance logged
> the runaway warning, which is what pointed away from the PC.
>
> **Reproduced on Linux** with any speech recording, through `bd file
> --asr nano --cleanup off --hotword-boost 2.5 --hotwords <file>`: lines
> `.` and `.com` gave ". . . ." to the limit, `-` and `------` gave "- - - -".
> Two things hid it here: `bd file --words` refused a spelling with no
> letter or digit, so the CLI never fed Nano such words (the "not the
> special words" check below used the default list), and Nemotron, whose
> sherpa-onnx hotwords work differently, was fine with the same list.
>
> **Fixed in 0.1.28** (`bd_asr::nano`, `bias.rs` and `set_hotwords`):
> - Nano (and Nemotron) bias only special words with a letter or digit in
>   them. A spelling of marks alone is never said, only typed for its heard
>   phrase, so a bonus for its token only put it where it wasn't said.
> - Nano doesn't bias a word made only of words its vocabulary has as
>   single tokens ("can", "OK", "AI"). It writes those unaided when they're
>   said, and the whole bonus on one cheap token put them between the words
>   said too: "can", "the" and "-" all through the JFK clip at the
>   slider's default, and "OK" and "AI" at 2.5 ("AISK not what…"). Names of
>   several tokens, what the bias is for, did nothing of the sort.
> - In the trie, at most two special words in a row earn their bonus, with
>   no other word said between them (a word said has a letter or digit, so
>   a mark like "-" between two special words doesn't end the run). So no
>   two words can take turns for ever, whatever the list is, and a first
>   name and a surname still both earn; a third name straight after them
>   gets no help.
> - `bd file --words` takes the same spellings as the app's settings,
>   marks alone included.
>
> **What 0.1.27 added stays**, as it's still useful: the unsigned (uint8)
> export, which is as accurate and runs on the same integer kernels as
> Nemotron; the guard that types nothing for a decode that ran away and
> never forces one into the next decode; and the warm-up fingerprint, which
> here showed the PC computing Nano exactly as it should. The rest of this
> note is what was believed before the correction, kept as it was.

> **Second correction, 2026-12-15 (0.1.29): the run cap left loops open.**
> 0.1.28's cap stopped special words earning past two in a row, but an
> ordinary word between them reset it, as its review noted. On 0.1.28 a
> tester's special word that is a common English word (made-up example:
> "Mid", at boost 2–2.5) was put over an ordinary word and
> typed dozens of times: "Mid morning, Mid morning, Mid morning …" for
> "Good morning, good morning". Without special words Nano got it right.
> 0.1.27's runaway guard missed it: the decode ended before its
> 256-token limit, so it was typed; two others in the same session did
> reach the limit and typed nothing. The details are in the section
> "0.1.29: each special word earns once per decode" at the end.

In 0.1.26, a tester who chose Nano got nothing but ". . . . " or
"- - - - " for everything said: every decode ran to its 256-token limit
on one token and never ended. Nemotron worked on the same PC, through the
same `onnxruntime.dll`. This note is what was found, and what 0.1.27 does
about it. **The cause is not proven**: no machine at hand reproduces it.

## Where it fails and where it doesn't

| Machine | CPU | Nano |
|---|---|---|
| The tester's PC, Windows 11 | Zen 4, AVX-512 with VNNI | dots |
| NICO-TOP, Windows (`bd file`) | Ryzen 7 6800H (Zen 3+, AVX2) | works |
| Joe's dev box, Linux | Ryzen 9 9950X3D (Zen 5, AVX-512 with VNNI) | works |
| Joe's dev box, the Windows `bd.exe` under Wine 12 | the same | works |

- **The audio is fine.** The tester's own recordings (the audio after gain,
  which is what Nano is fed) decode correctly on Linux and through the
  packaged Windows `bd.exe` under Wine.
- **The right library and model are loaded.** 0.1.25 and 0.1.26 ship the
  same `onnxruntime.dll` (1.28.2, sha256 `7f66f939…`), so no stale copy
  from an update. Models are checked against their sha256 when downloaded.
- **Not the special words.** `bd file --words` with the default list
  decodes the recordings correctly.
- **Not a broken encoder output in general.** On Linux, Nano fed zeros,
  noise, NaN, silence, or audio at the wrong rate or scale gives words,
  blanks or `<unk>`, never a run of dots. A changed MXCSR rounding mode
  gives looping words, not dots.

## The int8 kernels

The 0.1.26 export had signed int8 weights (QInt8). Onnxruntime multiplies
those with its u8s8 kernels; sherpa-onnx's int8 models (Nemotron) have
unsigned weights and use the u8u8 ones. The zipformer gate Nano runs first
is also signed, and gave plausible speech scores on the tester's PC, but a
single score is a coarse check.

MLAS 1.28.2 (`onnxruntime/core/mlas/lib/platform.cpp`) picks the same
kernels on Zen 4 and Zen 5: the AVX2 dispatch with
`MlasGemmU8S8KernelAvx512Vnni` / `MlasGemvU8S8KernelAvx512Vnni` (the AVX-512
block overrides the AVX-VNNI one Zen 5 also sets). Under Wine, Zen 5 runs
exactly those kernels of the shipped DLL and decodes correctly. So the
kernels' code is not wrong in general. What is left is something about
that PC: the processor's AVX-512 VNNI instructions under load (an
undervolt is common on X3D parts), or something in its Windows. Neither
could be tested here.

## What 0.1.27 does

- **Unsigned weights.** `asr-cohere-transcribe-2-nano-uint8` is the same
  fp32 export quantized with `QuantType.QUInt8` (Hugging Face commit
  `ba0b7503`). It runs on the u8u8 kernels, as Nemotron does, which work on
  that PC. Greedy word error on LibriSpeech against the signed export:
  0.24% / 0.19% clean, 0.58% / 0.53% with fan noise at +5 dB, 0.23% / 0.23%
  far-field (200, 200 and 100 clips; at most 2 words apart in about 4,200).
- **A runaway decode types nothing** (`bd_asr::nano`, `CutOff`). A decode
  that reaches the length limit with its last 64 tokens repeating at a
  period of 8 or fewer is dropped, as though the utterance were a pause,
  and logged as a warning: `Nano's decode ran away, so nothing is typed`,
  with the repeated token's id and the period. Its tokens are never forced
  into the next decode either; in 0.1.26 each runaway became the next
  decode's 256-token prefix.
- **A fingerprint at warm-up.** `Nano warmed up` logs the mean magnitude of
  the encoder's keys and values for the warm-up tone (`heard_k`,
  `heard_v`), the tagger's speech score, and how many tokens the decode
  gave, and the first token. On a machine that runs Nano right the decode
  is one token, id 13764, and the magnitudes are near the values in
  `docs/telemetry.md` (the Windows build's `heard_v` is 1.1955 against
  Linux's 1.1759, so compare like with like); a machine that computes
  wrongly shows it before anything is said.

## If it comes back

If the tester still gets nothing from Nano in 0.1.27, telemetry shows
whether the decodes run away (the warning), and the warm-up fingerprint
shows whether the encoder computes as it should on that PC. Different
`heard_k`/`heard_v` would point at the runtime on that machine; the same
values with runaway decodes would point at the decoder.

## 0.1.29: each special word earns once per decode

Every fix so far closed one shape of loop: the same word straight after
itself (from the start), then two words taking turns (0.1.28's cap of two in a
row). Each left another open, because a word could earn again once some
condition reset. 0.1.29 bounds the total instead.

- **The rule** (`crates/bd-asr/src/nano/bias.rs`). A special word completed
  is *said*, and a word said earns nothing again in that decode. The
  words in the decode's forced prefix (the stream's words so far) count as
  said: the trie follows the prefix before the search starts. So what a
  decode can bank is at most each listed word's bonus once, whatever is
  repeated, alternated or put between. A word's path still earns as it
  goes and gives back what it earned if it's left unfinished, and a
  completed word banks at most its bonus (a longer word's first tokens can
  earn at a shorter word's rate). A test walks 300 random lists with
  random token sequences and checks that bound.
- **A word is said only where it ends as written.** Its bonus is banked
  when the next token doesn't join on to it (a token that starts a new
  word, a mark, or the end of the text); a token that does, like "▁Mid"
  "night" after "Mid" (made up), takes the whole word back. In 0.1.28 a
  short special word that starts a longer one was paid for as soon as its
  last token came, and the decoder could finish the longer word on top:
  "Mid" typed as "Midnight", "Morn" (made up) as "Mornin", round and round.
- **The run cap, the same-word guard and the letters tracking are gone**:
  the rule covers what they did. So are both cases of issue #31, which
  were about what ends a run.
- **Common words.** A word Nano has as one token in another case isn't
  biased: "Mid" is "▁M" "id", but "mid" is the single token "▁mid", which
  Nano writes unaided when it's said; biased, the bonus put "▁M" "id"
  over "Good". The vocabulary matches its spellings in any case, so "mid"
  still comes out as "Mid". A common word with no such token (made-up
  examples: "Gud", "Dun") is still biased and can still replace one
  ordinary word per decode at a high boost ("Gud morning, good morning" at
  2.5), never more.
- **A second guard** (`nano/repeat.rs`, `NanoAsr::decode_unlooped`). A
  decode with special words whose new words repeat a unit of up to 8 words
  three or more times, over at least half of them, or that was cut off at
  the limit repeating, is decoded again without the special words, and
  that one is typed if it repeats less. A speaker who did say "no, no,
  no" gets the same from both decodes and keeps the special words. It's
  logged as a warning, numbers only (`docs/telemetry.md`). It catches a
  loop the model's own likelihood keeps going after the bonus pushed it
  off course once. Normal speech runs at 3.4 word tokens a second (median),
  at most 5.8, over 216 LibriSpeech and bench clips, so a loop of dozens of
  rounds in two seconds is far from anything said. What it can't see: a
  unit longer than 8 words, a loop over less than half the new words, and
  special words strung together without repeating (below).
- **What's left: high boosts.** Each listed word earning once still lets a
  decode string several different ones together in place of what was said.
  With ten made-up names at 3 or 4, past the slider's recommended 1.5–2.5,
  "Before we start, could you check the list?" came out as four or five of
  the names. That's what the settings page already warns of above the
  band ("it starts turning ordinary words into them"), bounded now by the
  list's length instead of the 256-token limit. A word's bonus is the same
  whatever its length (boost × 7), so a short name gets it on a token or
  two; scaling it to the word is a separate tuning question.

**Why the app looped where `bd file` didn't.** `bd file` on a tester's
saved clip decodes the whole file. The app decodes what its VAD cut, a
little shorter, and holds the stream over pauses. On 0.1.28 the same
bias then either ran to the length limit, which the old guard caught and
typed nothing for, or went round a few times and stopped short of it,
and was typed whole. Two of the tester's clips joined with a pause, through
`bd file`, did the latter on 0.1.28; each alone didn't. With made-up audio
("I need a minute to think about it.", then "Then we can talk it over at
lunch.") and ten made-up names, 0.1.28 typed "Midnight a Midnight to
Midnight to Midnight about it" at 2.5 joined, and nothing at all for the
first sentence alone. The gain isn't it: the saved clips are after the
gain. The test `special_words_said_nowhere_stay_out_of_a_held_sentence`
holds and resumes a stream the way the listener does.

**Measured** with `bd file --asr nano --cleanup off`:

| | 0.1.28 | 0.1.29 |
|---|---|---|
| "Good morning, good morning, everyone." (Piper, LJ Speech voice), with "Mid", "Mud", "Gud" or "Dun" at 2, 2.5, 4 | loops dozens of times with "Mid", "Mud" and "Gud" ("Dun" loops at 2.5 on the Lessac voice's clip of the same words) | at most one word replaced, never a loop |
| The tester's clip and list | 12 repeats at 2, 2 at 2.5 | right at 2, 2.5, 3 and 4 |
| Name recall, vocab bench (88 names, 32 clips, `sets16`), boost 2 / 2.5 | 73 / 77 | 73 / 78 |
| Two made-up sentences held over a pause, ten made-up names, boost 2.5 | "Midnight a Midnight to Midnight …" | the plain text |
| The tester's two clips joined, their list, boost 2.5 | special words in place of the words said | the plain text, held or not |
| "Good morning, good morning" (Piper), "Morn", "Goo", "Eve", "Ever" or "Sai" at 2.5 | "Good Mornin…", "Goo morning, Goo morning", loops | right, except one "Goo morning" |
| Names said twice in one utterance, or across a pause (Piper) | second mention right | the same text: the decoder copies the spelling from its context |

The bench's 73 here against 0.1.28's reported 69 is the harness (the
16 kHz copies and this scorer), not the code: 0.1.28's build gives 73
too. The second guard didn't fire on any of these clips with 0.1.29 (12
list and boost runs over 13 clips, and the tester's clip at three boosts):
the trie's rule alone kept every decode from looping. The guard is tested
with a scripted engine (`nano/tests.rs`). The real-model test is
`a_common_word_as_a_special_word_never_loops` and
`special_words_said_nowhere_stay_out_of_a_held_sentence` in
`crates/bd-asr/tests/nano.rs`; on 0.1.28's code each fails.


## 0.1.30: a word's bonus grows with its tokens

0.1.29 left one thing open: every special word earned the same bonus
(boost × 7) however long it was, so a two-token name took 3.5 × boost on
each of its tokens. At the top of the slider's band that let a short name
win over a word the model was sure of, one that sounded nothing like it. On
a Windows tester's clip with their list (~60 words, 13 of them two tokens),
0.1.29 was right at 2 and wrong at 2.5, three of the list's names in place
of ordinary words; at 3, eight. No loop: each name once.

- **The rule** (`crates/bd-asr/src/nano/bias.rs`, `NanoConfig::bonus`). A
  word of n tokens is worth 2 × boost × min(n, 4), shared over its tokens.
  So no token earns more than 2 × boost, whatever the list, and a word
  earns at most 8 × boost. Each token is one step at which the beam is
  pushed off what the model heard; bounding each push is what keeps a short
  name from winning on a token or two, and counting tokens up to four
  gives a long name, which needs pushing at more steps, more of the help.
  It's the shape Nemotron's hotwords already have (sherpa-onnx scores
  boost per token), with a cap. A test walks 300 random lists and checks
  both bounds.
- **The slider** moves its recommended band from 1.5–2.5 to 2–3, and new
  installs start at 2.5 (was 2). Settings already saved keep their value.

**Measured** with `bd file --asr nano --cleanup off` on three sets:

- *recall*: names spelled right on the vocab bench (88 names, 32 clips,
  `sets16`, the harness of 0.1.29);
- *ordinary clips changed*: of 48 clips (16 ordinary sentences, three Piper
  voices), how many came out different from the same clip with no list,
  with 20 short made-up names listed (`eval/insertions/`, which also has
  how to make and score them). With 0.1.29 at 3, 184 names were typed in
  21 of them; at 3.5, 47 of the 48 changed;
- *tester*: the tester's clip and list, right or not (checked here only;
  the clip isn't in the repo).

Recall at boost 1.5 / 2 / 2.5 / 3 / 3.5 / 4 ("–": not run), then ordinary
clips changed at the same boosts, then the boosts at which the tester's clip
was right:

| Rule | Recall | Ordinary clips changed | Tester right at |
|---|---|---|---|
| 0.1.29: 7 × boost per word | 64 / 73 / 78 / 78 / 76 / 77 | 0 / 0 / 1 / 21 / 47 / 47 | 1.5, 2 |
| 7 × boost × min(n, 3) / 3 | 64 / 74 / 79 / 79 / 78 / 77 | 0 / 0 / 0 / 1 / 16 / 41 | 1.5–3.5 |
| 7 × boost × min(n, 4) / 4 | 62 / 72 / 75 / 80 / 80 / 80 | 0 / 0 / 0 / 0 / 0 / 1 | 1.5–4 |
| 7 × boost × min(n, 5) / 5 | 53 / 66 / 72 / 75 / – / – | 0 / 0 / 0 / 0 | 1.5–3 |
| 7 × boost × min(chars, 6) / 6 | 63 / 72 / 78 / 78 / – / – | 0 / 0 / 0 / 1 | 1.5, 2 |
| 7 × boost × min(chars, 8) / 8 | 59 / 71 / 75 / 78 / – / – | 0 / 0 / 0 / 0 | 1.5–2.5 |
| no bonus below 3 tokens | 60 / 70 / 75 / 75 / – / – | 0 / 0 / 0 / 1 | 1.5–3 |
| a token earns only within 4 of the model's best | 56 / 59 / 65 / 69 / – / – | 0 / 0 / 0 / 0 | 1.5–3 |
| … within 6 | 58 / 63 / 68 / 69 / – / – | 0 / 0 / 0 / 0 | 1.5–3 |
| … within 8 | 60 / 68 / 73 / 73 / – / – | 0 / 0 / 0 / 0 | 1.5–3 |
| … within 10 | 63 / 73 / 78 / 78 / – / – | 0 / 0 / 1 / 1 | 1.5–2.5 |
| min(n, 3) / 3 and within 10 | 63 / 73 / 78 / 78 / – / – | 0 / 0 / 0 / 0 | 1.5–3 |
| 2 × boost per token, at most 3 | 57 / 69 / 75 / 79 / 79 / 79 | 0 / 0 / 0 / 0 / 1 / 10 | 1.5–4 |
| **2 × boost per token, at most 4 (0.1.30)** | **68 / 74 / 80 / 80 / 80 / 80** | **0 / 0 / 0 / 0 / 1 / 25** | **1.5–3.5** |
| 2 × boost per token, at most 5 | 68 / 75 / 80 / 80 / 80 / 80 | 0 / 0 / 0 / 0 / 1 / 25 | 1.5–2.5 |
| 2.1 × boost per token, at most 4 | 70 / 74 / 80 / 80 / 80 / 80 | 0 / 0 / 0 / 0 / 6 / 35 | 1.5–3.5 |
| 2.33 × boost per token, at most 4 | 72 / 77 / 80 / 80 / 80 / 81 | 0 / 0 / 0 / 1 / 32 / 39 | 1.5–3 |

What the table says:

- **Bounding each token's push is what works.** Scaling the old total down
  for short words (the min(n, K) / K rows) helps in proportion to how low
  the per-token rate gets, and costs recall as it does: K = 4 is clean to
  4 but loses names at 2–2.5. A floor on the model's own score (the
  "within" rows) cuts help exactly where an unfamiliar name needs it, the
  model's best spelling being far from the listed one, so recall falls
  without gaining anything the per-token rows don't. Characters are a poor
  stand-in for how many steps a word is pushed at; a minimum length drops
  two-token names altogether.
- **2 × boost per token, counting four**, is the one row that beats 0.1.29's
  recall at every boost and changes no ordinary clip up to 3: a short name
  gets less than before (two tokens: 4 × boost, against 7), a name of four
  tokens or more a little more (8, against 7), and many of the bench's
  names are four tokens. A higher rate finds a few more names at 1.5–2 and
  breaks sooner; a cap of five makes no difference on the bench and lost
  the tester's clip at 3.
- **Nemotron**, unchanged, on the same sets: recall 38 / 42 / 47 at 2 / 2.5
  / 3, and no ordinary clip changed at any of them. So 2–3 is a band where
  both recognizers find more names than at 2 without touching ordinary
  words, and 2.5, the middle, is the new default. Nano's recall levels off
  at 2.5 and its first change to an ordinary clip comes at 3.5.

The real-model test is `a_short_name_doesnt_replace_an_ordinary_word` in
`crates/bd-asr/tests/nano.rs`: three of the false-insertion clips (LJ
Speech voice) with the 20 names at 2.5 and 3. On 0.1.29's code it fails
("Fenn" for "fan" at 3); 0.1.29's loop tests pass unchanged.

## 0.1.31: a word in capitals is biased capitalized

2026-12-16. On 0.1.30 a Windows tester's clip was right at 2.5 and came
out at 3, the top of the new band, as a few of their special words followed
by the rest of the sentence in capitals and misspelled. Taking words out of
their list until it still failed left four, one of them a word in capitals.
Listed as written, that word won over the sentence's first word, and from
there the decoder wrote in capitals and misspelled every word: a word in
capitals is, to Nano's language model, the start of text in capitals, and
its spelling of capitals is poor. With that word listed capitalized, or in
small letters, the clip was right at 2.5, 3 and 3.5, with the whole list as
well. Made-up names do the same: the 20 of `eval/insertions/` in capitals
turn "He parked the car behind the old barn." into "He parked PARRO HALDER
MAVIN THE OLD FENN MORNA." at 3.

- **The rule** (`vocab::biased_form`, used by `NanoAsr::set_hotwords`).
  Each word of a special word that is all capitals, with two letters or
  more, is biased capitalized: "LEFT OFF" as "Left Off", "--KEPT" as
  "--Kept". One capital ("A", "Plan B") and words with any small letter
  ("iPhone") are biased as written. The vocabulary's replacement matches
  the spelling in any case, so what's typed is still the listed capitals.
- **Capitalized, not small letters.** Biased in small letters, the same
  made-up sentences lost their first capital ("ask BRANNOCK to send…") and
  one got "asked". Capitalized, a word in capitals is biased exactly as a
  name listed capitalized is, the case the vocab bench measures: on two
  made-up sentences (Piper ryan), main with the names listed capitalized
  gives the same text, a "Report" capitalized and a "the" dropped, as this
  rule with them listed in capitals.
- **Made-up names in capitals** (four names in three sentences, Piper
  ryan and lessac, at 2.5 and 3: 16 said): 0.1.30 typed 12 right, missing
  "QUORRIN" each time ("quorum"); this rule all 16.
- **The bench and the false-insertion set** have no word in capitals, so
  `biased_form` leaves every word of theirs as it is: recall and the
  clips changed are 0.1.30's by construction.
- **Nemotron** isn't affected: the 20 names of `eval/insertions/` in
  capitals change none of the three test clips at 2.5 or 3, and the
  tester's clip is right at 3.

The real-model test is `a_name_in_capitals_doesnt_turn_a_sentence_into_capitals`
in `crates/bd-asr/tests/nano.rs`: the 20 names of `eval/insertions/` in
capitals, on two of the false-insertion clips at 2.5 and 3. On 0.1.30's
code it fails: "PARRO TARNIS FENN LEFFY MAVIN HALDER BRANE WENDLE MAVE"
for "Could you turn the fan off before you leave?".
