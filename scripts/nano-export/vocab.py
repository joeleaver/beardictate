"""Writes Nano's vocab.txt: one `id<TAB>piece` line per token, in id order,
from the model's tokenizer.json. bd_asr reads it to decode text and to
encode special words (crates/bd-asr/src/nano/vocab.rs).

    python vocab.py <model dir> <out dir>
"""
import json
import sys
from pathlib import Path


def vocab(tokenizer_json: Path) -> list[str]:
    t = json.loads(tokenizer_json.read_text(encoding="utf-8"))
    pieces = {i: p for p, i in t["model"]["vocab"].items()}
    for added in t["added_tokens"]:
        if pieces.get(added["id"], added["content"]) != added["content"]:
            sys.exit(f"token {added['id']} is both {pieces[added['id']]!r} and {added['content']!r}")
        pieces[added["id"]] = added["content"]
    if sorted(pieces) != list(range(len(pieces))):
        sys.exit("the ids aren't 0..n")
    if any("\t" in p or "\n" in p for p in pieces.values()):
        sys.exit("a piece holds a tab or a newline")
    return [pieces[i] for i in range(len(pieces))]


def write(model: Path, out: Path) -> None:
    pieces = vocab(model / "tokenizer.json")
    lines = "".join(f"{i}\t{p}\n" for i, p in enumerate(pieces))
    (out / "vocab.txt").write_text(lines, encoding="utf-8", newline="\n")
    print("vocab.txt:", len(pieces), "pieces")


def main() -> None:
    write(Path(sys.argv[1]), Path(sys.argv[2]))


if __name__ == "__main__":
    main()
