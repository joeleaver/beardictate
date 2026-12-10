#!/usr/bin/env bash
# Fetches segment A's recording for every pause in <data>/pauses.jsonl into
# <data>/flac, named as features.py expects. Testers' audio: <data> is outside
# the repo, and is deleted when the study is done.
#   eval/sentence_end/fetch_audio.sh <data>
set -euo pipefail
data="$1"
repo="$(cd "$(dirname "$0")/../.." && pwd)"
mkdir -p "$data/flac"
python3 -c "import json,sys; print('\n'.join(sorted({json.loads(l)['a_audio'] for l in open(sys.argv[1])})))" \
    "$data/pauses.jsonl" |
    xargs -P 8 -I{} sh -c 'k="$1"; i=$(echo "$k" | cut -d/ -f2 | cut -c1-4); s=$(echo "$k" | cut -d/ -f3 | cut -c1-8);
        o="$2/flac/${i}_${s}_$(basename "$k")"; [ -s "$o" ] || "$3/telemetry/pull.sh" audio "$k" "$o" 2>/dev/null' _ {} "$data" "$repo"
ls "$data/flac" | wc -l
