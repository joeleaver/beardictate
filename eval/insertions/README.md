# insertions: ordinary sentences, short made-up names listed

How often special words take the place of ordinary words. `lines.txt` is
16 ordinary sentences with no names in them; `names.words` is 20 short
made-up names, two to four of Nano's tokens each, some sounding like
everyday words ("Fenn", "Brane", "Morna"). Each sentence is read by Piper
voices, then heard with and without the list; `count.py` counts the words
the list changed. Measured on 0.1.29 and 0.1.30 in
`docs/research/2026-12-nano-dots.md` ("0.1.30").

```bash
M=/mnt/data/beardictate-dev/models
PY=/mnt/data/venvs/beardictate/bin/python
for v in ryan lessac; do mkdir -p /tmp/ins/$v; $PY -I eval/insertions/tts.py $M/vits-piper-en_US-$v-medium /tmp/ins/$v eval/insertions/lines.txt; done
# also en_US-ljspeech-medium (Piper's release), as for crates/bd-asr/tests/data
```

Then, for each clip, `bd file <wav> --asr nano --cleanup off --no-dialog -v`
without the list and with `--words eval/insertions/names.words
--hotword-boost <b>`, and write each set's texts as `<clip>\t<text>` lines
(the `asr` lines of `-v`):

```bash
python3 eval/insertions/count.py plain.tsv listed.tsv eval/insertions/names.words
# edits 0 names 0 clips 0/48
```

Three of the LJ Speech clips are `crates/bd-asr/tests/data/fan-off.wav`,
`train-late.wav` and `parked-car.wav`, which the real-model test hears.
