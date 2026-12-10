# Punctuation and grammar models vs Bear (2026-12-09)

Measurement only; no app code changed. Question: is there a dedicated English
punctuation or grammar model that places quotation marks, commas and sentence
punctuation in dictated text better than Bear (Bear Gemma 4 E2B v4, Q4_0,
`bear-tags-v1`)? If so, should it run as a stage before Bear, or serve as a
teacher for Bear's next training set?

**Recommendation: keep Bear, change its training inputs, and consider one
narrow helper. Don't add a general punctuation stage. The helper is a small
tagger that may only turn a final "." into "?" (measured below: free on
clean input, and on input that lost its "?" it lifts Bear's "?" F1 from
0.51 to 0.85). It is a stopgap until a retrained Bear does this itself.**
- **No model we found places dialogue quotes.** The punctuation taggers
  have no quote label. GECToR has one, but added quotes in 2 of 201 cases,
  and its quote F1 fell. The small editing LLM (quill-fix) added one
  quoted span, in the wrong place, and CoEdIT added none. Both changed
  words, and CoEdIT broke quotes the user had dictated. Bear's quote F1 is 0.80. The best of the others is
  the recognizer's own text, left alone, at 0.15 (only the quotes the user
  dictated).
- **On our cases, no punctuation model clearly beats the recognizer's
  own punctuation.** Letting the best tagger (Horizon-Labs base) decide
  every mark gives punct F1 0.79, against 0.88 for the untouched text and
  0.94 for Bear. Letting it only add marks it is sure of changes almost
  nothing (0.88 → 0.89, the same as GECToR's). As a stage before Bear it costs a little: punct 0.94 →
  0.93, quotes 0.80 → 0.78. A tagger's wrong comma can also mislead Bear:
  "Pete, spread the drawings…" made Bear quote "Look at this, Pete!".
- **Where a tagger does help is input that has lost its punctuation.** We
  took every comma out of the input and turned every "?" into "." On that
  input Bear alone gets commas at F1 0.63 and question marks at 0.51. With
  Horizon in front, it gets 0.75 and 0.84, and overall punct goes from
  0.81 to 0.87. Bear puts back only some of the marks the recognizer left
  out, which is RETRAIN items 1, 10 and 13 again.
- **So the fix belongs in Bear's training data, and needs no teacher.**
  Bear's targets are finished text (novels, and the generated scenes of
  v4), so their punctuation is already right. What is missing is inputs that lack marks. `simulate.py`
  should drop commas and turn final "?" into "." at about the recognizer's
  real rates, so that Bear learns to restore them. A tagger is not needed
  for that. It would be useful only to label real recognizer text where
  there is no reference, and our eval shows its labels are worse than the
  recognizer's own.

## What was tested

The eval is `eval/cases.jsonl`, `cases_uk.jsonl` and `cases_narr.jsonl`
(201 cases), scored with `eval/score.py`. Every model got the command-passed
raw text, as the app gives it to Bear.
- **Quote F1** and **punct F1** are the scorer's, and the per-mark F1 uses
  the same (word, mark) pairs, split by mark.
- **Cases changing words** is the scorer's `forbidden` count: cases where a
  word was added or replaced, which the runtime guardrail would reject.

Taggers predict a mark after each word; they don't edit text. The scratch
adapter keeps every word, quote mark, line break, dash and ellipsis, and
changes only `, . ? : ;` (and keeps a "!" the recognizer wrote). It applies
the model in one of two ways:
- **replace:** the model decides every mark (the segment's last mark is
  kept, since a segment may stop mid-sentence);
- **add:** the recognizer's marks are kept, and the model may only add a
  comma or sentence end, or turn "." into "?", when it is at least 0.9 (or
  0.7) sure.

After either, capitals are fixed: a capital after a new sentence end, and
lowercase for a common word whose sentence end was taken away.

"Degraded" is the same 201 cases with every comma removed from the raw
text and every "?" made ".", as a stand-in for a recognizer that loses them.

None of this uses testers' telemetry.

## Survey

| model | kind | size (file) | licence | runtime | marks | quotes? | words |
|---|---|---|---|---|---|---|---|
| `oliverguhr/fullstop-punctuation-multilang-large` | tagger, XLM-R large | 560M (2.2 GB fp32) | MIT | PyTorch, ONNX | `. , ? - :` | no label | kept |
| `Horizon-Labs/punctuation-restoration-base` (Oct 2026) | tagger, mmBERT base | 307M (1.2 GB fp32, 641 MB int8 ONNX) | Apache-2.0 | PyTorch, ONNX, transformers.js | `. , ? - :` | card: not restored | kept |
| `Horizon-Labs/punctuation-restoration-small` | tagger, mmBERT small | 0.1B per card (562 MB fp32, 268 MB int8 ONNX) | Apache-2.0 | same | same | same | kept |
| `1-800-BAD-CODE/punct_cap_seg_en` (`punctuators` `pcs_en`) | tagger + truecase + sentence split | 209 MB ONNX | Apache-2.0 | ONNX | `. , ?` | no label | kept; wants lowercase, unpunctuated input |
| `kredor/punctuate-all`, `felflare/bert-restore-punctuation`, NeMo `punctuation_en_*`, sherpa-onnx punct models | taggers | 30 MB–1.1 GB | MIT / NGC / – | PyTorch, ONNX, NeMo | `. , ?` (± `: ; ! '`) | no | kept; not tested (older, or the same idea as the above) |
| `gotutiyan/gector-roberta-base-5k` | GEC tagger | 125M (511 MB) | non-commercial | PyTorch | append/replace `, . ? ! ; : "` | has `$APPEND_"` | can replace words |
| `grammarly/coedit-large` | GEC seq2seq, flan-T5 large | 770M (3.1 GB fp32) | CC-BY-NC-4.0 | PyTorch | free text | free text | rewrites |
| `Hanish/quill-fix-v1` (2026) | editing LLM, Qwen3.5-0.8B LoRA | 812 MB Q8_0 / 529 MB Q4_K_M | Apache-2.0 | GGUF (llama.cpp) | free text | free text | rewrites |
| `pszemraj/flan-t5-large-grammar-synthesis`, `vennify/t5-base-grammar-correction` | GEC seq2seq | 220–780M | NC / NC-SA data | PyTorch, ONNX | free text | – | rewrite; not tested (same kind as CoEdIT) |
| `SpeakoFlow/speakoflow-mini` (2026) | dictation cleanup LLM, Qwen3.5-0.8B | 833 MB Q8 | Apache-2.0 | GGUF | punctuation left to rules | – | rewrites; not tested (leaves punctuation out by design) |
| **Bear Gemma 4 E2B v4** (ours) | fine-tuned LLM | 2.85 GB Q4_0 | Gemma | GGUF | all, with quotes and breaks | yes | guarded |

What the taggers' model cards and label sets say:
- None of the taggers has a quote label, and the Horizon card says outright
  that quotes, "!" and ";" are not restored.
- All the taggers are trained on text with its punctuation taken out, so
  used as designed they throw away the recognizer's punctuation.
- The GEC models are trained on learner essays. Their licences rule out
  shipping them (CoEdIT and GECToR are non-commercial), so at most they
  could be teachers.

## Results: our cases (201)

8 CPU threads each. Latency here comes from the accuracy runs, which shared
the machine (load average 10–80); see "Speed" for the clean numbers.

| run | , F1 | . F1 | ? F1 | ! F1 | — F1 | punct F1 | quote F1 | quotes ok | exact | cases changing words | p50 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| identity | 0.76 | 0.97 | 0.97 | 1.00 | 0.00 | 0.88 | 0.15 | 46% | 19% | 0 | 0 |
| bear | 0.90 | 0.98 | 0.98 | 0.88 | 0.38 | 0.94 | 0.80 | 84% | 56% | 0 | 830 |
| fullstop-large-replace | 0.46 | 0.82 | 0.75 | 0.73 | 0.00 | 0.67 | 0.15 | 46% | 14% | 0 | 104 |
| fullstop-large-add | 0.76 | 0.96 | 0.97 | 1.00 | 0.00 | 0.88 | 0.15 | 46% | 19% | 0 | 63 |
| horizon-base-replace | 0.59 | 0.91 | 0.80 | 0.92 | 0.00 | 0.79 | 0.15 | 46% | 16% | 0 | 198 |
| horizon-base-add0.9 | 0.76 | 0.97 | 0.98 | 1.00 | 0.00 | 0.89 | 0.15 | 46% | 19% | 0 | 75 |
| horizon-base-add0.7 | 0.76 | 0.96 | 0.94 | 1.00 | 0.00 | 0.88 | 0.15 | 46% | 18% | 0 | 92 |
| horizon-small-replace | 0.58 | 0.92 | 0.75 | 1.00 | 0.00 | 0.79 | 0.15 | 46% | 16% | 0 | 80 |
| horizon-small-add | 0.76 | 0.97 | 0.99 | 1.00 | 0.00 | 0.89 | 0.15 | 46% | 18% | 0 | 68 |
| pcs-en-replace | 0.49 | 0.80 | 0.72 | 0.35 | 0.00 | 0.65 | 0.15 | 46% | 13% | 0 | 57 |
| pcs-en-add | 0.73 | 0.95 | 0.95 | 1.00 | 0.00 | 0.87 | 0.15 | 46% | 18% | 0 | 54 |
| gector-full | 0.75 | 0.97 | 0.98 | 1.00 | 0.00 | 0.89 | 0.11 | 44% | 20% | 12 | 167 |
| gector-punct | 0.77 | 0.97 | 0.97 | 1.00 | 0.00 | 0.89 | 0.12 | 45% | 18% | 1 | 201 |
| quill-fix | 0.74 | 0.96 | 0.93 | 1.00 | 0.00 | 0.87 | 0.14 | 46% | 18% | 8 | 1046 |
| coedit-large | 0.75 | 0.96 | 0.98 | 0.83 | 0.00 | 0.87 | 0.12 | 45% | 20% | 24 | 4715 |

- **identity** is the command-passed raw text, unchanged. Its commas
  score only 0.76, mostly because the expected text drops fillers and the
  comma that went with them ("and um, Mara" → "and Mara"). That is Bear's
  job, and no tagger touches it.
- **"add" at 0.9** is nearly a no-op for every tagger: they agree with the
  recognizer almost everywhere they are sure.
- **pcs-en "add"** has no confidences, so it adds every mark it predicts.
- **gector-punct** keeps only GECToR's edits that touch punctuation or
  quote tokens. Its one "case changing words" is a contraction the
  re-joining split.
- **CoEdIT** added no quoted span the input lacked. In 3 cases it removed
  or broke quotes the user had dictated (quote F1 0.15 → 0.12), and it
  changed words in 24.
- **quill-fix** changed words in 8 cases, even under its "fix only"
  prompt. Through its chat template, the answer lands in
  `reasoning_content`, so it was run with the raw ChatML prompt from its
  model card.

## Results: as a stage before Bear, and on degraded input

| run | , F1 | . F1 | ? F1 | ! F1 | — F1 | punct F1 | quote F1 | quotes ok | exact | cases changing words | p50 ms |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| bear | 0.90 | 0.98 | 0.98 | 0.88 | 0.38 | 0.94 | 0.80 | 84% | 56% | 0 | 830 |
| horizon-add0.7+bear | 0.89 | 0.98 | 0.94 | 0.88 | 0.38 | 0.93 | 0.78 | 82% | 54% | 0 | 1276 |
| deg-identity | 0.00 | 0.91 | 0.00 | 1.00 | 0.00 | 0.69 | 0.15 | 46% | 7% | 0 | 0 |
| deg-bear | 0.63 | 0.95 | 0.51 | 0.56 | 0.33 | 0.81 | 0.77 | 82% | 34% | 0 | 1590 |
| deg-horizon-replace+bear | 0.76 | 0.94 | 0.80 | 0.73 | 0.40 | 0.85 | 0.74 | 80% | 40% | 1 | 1431 |
| deg-horizon-add0.7+bear | 0.75 | 0.96 | 0.84 | 0.68 | 0.38 | 0.87 | 0.77 | 81% | 42% | 0 | 1652 |
| "?"-only (Horizon small, 0.9) + bear | 0.90 | 0.98 | 0.99 | 0.88 | 0.38 | 0.94 | 0.80 | 84% | 55% | 0 | 961 |
| deg "?"-only (Horizon small, 0.9) + bear | 0.63 | 0.96 | 0.85 | 0.64 | 0.33 | 0.84 | 0.77 | 82% | 38% | 0 | 930 |

"deg" rows had commas and question marks taken out of the input. "?"-only
lets the tagger do one thing: turn a sentence-final "." (or a missing final
mark) into "?" when it is at least 0.9 sure. Alone, before Bear, it scores "?" F1 0.99 on clean
input (the recognizer's own: 0.97) and 0.68 on degraded input (0.00).

- On clean input the Horizon "add" (0.7) stage changes 13 of 201 Bear
  outputs, mostly for the worse (the "?"-only stage changes 3):
  - a vocative comma that wasn't said ("Pete, spread the drawings…" →
    Bear quoted "Look at this, Pete!");
  - "?" on a one-word answer ("Biscuit?"), and in the same case Bear
    joined two turns it had kept apart before;
  - and once, a comma Bear should have added and didn't ("“research,”
    but").
- On degraded input, Bear alone puts back only some of the missing marks:
  commas 0.63, "?" 0.51, "!" 0.56. Horizon "add" at 0.7 in front gives
  0.75 and 0.84; quotes stay at 0.77.

## Speed (8 threads, CPU)

Measured one after another on the same 51 cases (every 4th of the 201), batch
size 1, each run alone (none of ours ran alongside it), 8 threads
(`OMP_NUM_THREADS=8` for PyTorch/ONNX, `-t 8 -ngl 0` for llama-server). Other
sessions kept the machine busy: the load average was 24–37 during the pass
(32 hardware threads), so these are pessimistic. Model load time is excluded.

| model | p50 ms | p95 ms | load average during the run |
|---|---:|---:|---|
| Horizon-Labs small (PyTorch fp32) | 24 | 32 | 37 |
| Horizon-Labs base (PyTorch fp32) | 34 | 70 | 36 |
| GECToR roberta-base | 56 | 119 | 33 |
| pcs-en (ONNX) | 58 | 80 | 33 |
| fullstop large (PyTorch fp32) | 103 | 142 | 36 → 33 |
| quill-fix Q8_0 (llama.cpp) | 635 | 947 | 24 |
| CoEdIT large (PyTorch fp32, greedy) | 1,678 | 2,947 | 33 → 24 |
| **Bear v4 Q4_0 (llama.cpp)** | 1,328 | 2,105 | 24 → 30 |

Bear's full 201-case run earlier, at load 10–18, had p50 830 ms and p95
1,730 ms (percentiles as `score.py` computes them). A tagger stage would add about 2–5% to Bear's time.

## Recommendation, in detail

1. **Keep Bear as the only cleanup model.** None of the candidates places
   dialogue quotes, which is the hard case and the reason Bear exists. On
   the marks they do predict, the taggers are no better than the
   recognizer's own punctuation on our cases, so a stage in front of Bear mostly adds
   latency and a few new errors.
2. **Next fine-tune (RETRAIN 1, 10, 13): degrade the inputs.** In
   `simulate.py`, drop a share of commas (most of all before "and/but/so",
   after an introductory clause, and around a name being addressed). Turn a
   share of final "?" into ".", including questions that don't start with
   the question word. Run sentences together without a full stop. The
   targets keep their own punctuation. The degraded test above shows
   how much there is to gain: with commas and "?" taken out, Bear's punct
   F1 is 0.81, against 0.94 on clean input. Add the degraded cases to the
   eval (`build_cases.py` could generate them) so the next Bear is checked
   on them.
3. **A teacher isn't needed for punctuation.** A teacher helps where there
   are no reference targets. Bear's targets are references already
   (finished text). For quotes, the taggers can't teach anything, and the GEC and
   small LLMs do worse than Bear.
4. **Stopgap, measured: a question-mark helper.** Horizon-Labs small
   (int8 ONNX about 270 MB, Apache-2.0) runs before Bear and may only turn
   a sentence-final "." into "?", at ≥ 0.9 confidence.
   - **Clean input:** it costs almost nothing (Bear's "?" F1 0.98 → 0.99, quotes
     unchanged, exact 56% → 55%).
   - **Input whose "?" became ".":** Bear's "?" F1 goes from 0.51 to 0.85.
   - **Cost:** about 25 ms on 8 threads in PyTorch fp32 (the int8 ONNX
     build wasn't timed), and a second runtime (ONNX) in the app.
   - **What it addresses:** RETRAIN 1 and 10, where the recognizer ends
     about 1 in 7 real questions with ".".
   - **Before building it,** check on testers' text that it fires on those
     questions and not on statements that start like questions ("Where you
     park is up to you."). If the next Bear learns to do this from degraded
     inputs (item 2), drop the helper.

## Files

The scripts and outputs stayed in the session's scratchpad, and the
throwaway venvs were outside the repo:
- the stage adapter (`stage.py`: replace, add and qonly policies);
- runners for GECToR, CoEdIT and llama-server LLMs;
- the per-mark scorer, which reuses `eval/score.py`'s functions.

Nothing in `eval/` changed. To repeat a run, take `eval/run_eval.py` with
`--base-url` against `llama-server -ngl 0 -t 8` for Bear. For the taggers,
use `transformers` `token-classification` (labels `0 . , ? - :`) word by
word, as above.
