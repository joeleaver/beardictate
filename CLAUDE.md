# beardictate: notes for agents

Start with HANDOVER.md (where things stand) and DESIGN.md (what we're
building).

## Testers' telemetry

Every build sends what happens in each dictation to the telemetry server
(contract: `docs/telemetry.md`). To read it, from the repo root:

```
telemetry/pull.sh stats                                  # installs, versions, counts
telemetry/pull.sh export <out.jsonl> [--install <id>] [--since 2026-10-19] [--setting dialog=true]
telemetry/pull.sh audio <audio key from the export> <out.flac>
```

The export is a JSON line per dictated segment: what was heard, the
commands, the cleanup's before and after, what was typed, "scratch that",
and the audio's key. Each session also gets a line with `segment: null`,
holding its system, load, settings and log events; GPU and setup problems
start there. Each segment line has the `settings` it was dictated with
(from 0.1.17), and `--setting key=value` (repeatable) keeps only those:
everything said with Dialog on is `--setting dialog=true`. The read key is `~/.config/beardictate-release/telemetry-read-key`.
Never copy it into the repo, a command line or a message.

Exports hold testers' own words and recordings, so write them to your
scratchpad, never into the repo, and delete them when you're done. Install
`0badc0ffee…` (app `test`) is a deploy check, not a tester.

## CI

`.github/workflows/ci.yml` runs on every pull request and every push to `main`, and can be started by hand. It has a Windows job and a Linux job, each with clippy, the build and the tests; the Windows job also packages the build and smoke-tests the package. A run takes about 25–40 minutes.

- **Per PR and per landing:** the same full run, on both OSes. The PR's own green run is the landing gate; there's no batching.
- **Per release:** the steps in HANDOVER.md, including the checks done by hand (Windows CI builds without hotwords, for example).
- Code reaches `main` through a reviewed pull request. Publishing and HANDOVER.md commits go straight to `main`. Global rules: `~/.claude/rules/git-autonomy.md`, `batched-ci.md`.
