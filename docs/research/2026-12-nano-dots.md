# Nano typed only dots on one PC (December 2026)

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
