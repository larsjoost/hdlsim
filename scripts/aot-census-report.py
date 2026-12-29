#!/usr/bin/env python3
"""Aggregate an `--aot-census` JSONL file into a ranked fallback-reason table.

Reads the newline-delimited JSON written by `hdlsim --aot-census <file>` (one
record per design run: {"top":..,"aot":bool,"reason":..,"cause":..}) and prints
a Markdown table ranking the fallback reasons by frequency, so the AOT subset
work (docs/aot-completion-plan.md Phases 2-4) is ordered by measured impact
rather than guesswork.

Usage:
    scripts/aot-census-report.py <census.jsonl> [--by cause|reason] [--top N]

Grouping key: the reason (or cause) with the `(at file:line:col)` source
location and the leading `process N:` index stripped, so the same construct
rejecting in different designs groups together. Design-specific identifiers
(function/signal names) still fragment groups — smarter normalization is a
follow-up (plan Phase 1.4).
"""

import argparse
import json
import re
import sys
from collections import Counter, defaultdict

LOC_RE = re.compile(r"\s*\(at [^()]*\)\s*")
PROC_RE = re.compile(r"^process \d+:\s*")


def normalize(text: str) -> str:
    """Strip source location and process index so like constructs group."""
    if not text:
        return ""
    text = LOC_RE.sub("", text)
    text = PROC_RE.sub("", text)
    return text.strip()


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("census", help="path to the --aot-census JSONL file")
    ap.add_argument("--by", choices=["reason", "cause"], default="reason",
                    help="group by the reject reason (default) or deepest cause")
    ap.add_argument("--top", type=int, default=25, help="show top N rows")
    args = ap.parse_args()

    total = 0
    compiled = 0
    groups: Counter[str] = Counter()
    examples: dict[str, list[str]] = defaultdict(list)

    with open(args.census, encoding="utf-8") as fh:
        for lineno, line in enumerate(fh, 1):
            line = line.strip()
            if not line:
                continue
            try:
                rec = json.loads(line)
            except json.JSONDecodeError as e:
                print(f"warning: {args.census}:{lineno}: bad JSON: {e}", file=sys.stderr)
                continue
            total += 1
            if rec.get("aot"):
                compiled += 1
                continue
            key = normalize(rec.get(args.by) or rec.get("reason") or "(no reason)")
            groups[key] += 1
            top = rec.get("top", "?")
            if len(examples[key]) < 3:
                examples[key].append(top)

    fallen = total - compiled
    print(f"# AOT census report: `{args.census}`\n")
    print(f"- designs run: **{total}**")
    print(f"- compiled under AOT: **{compiled}**"
          f" ({(compiled / total * 100) if total else 0:.1f}%)")
    print(f"- fell back to interpreter: **{fallen}**"
          f" ({(fallen / total * 100) if total else 0:.1f}%)")
    print(f"- distinct fallback {args.by}s: **{len(groups)}**\n")

    if not groups:
        print("No fallbacks recorded.")
        return 0

    print(f"## Top fallback {args.by}s (by frequency)\n")
    print(f"| count | {args.by} | example designs |")
    print(f"|---:|---|---|")
    for reason, count in groups.most_common(args.top):
        ex = ", ".join(f"`{e}`" for e in examples[reason])
        # Keep table cells on one line and escape pipes.
        cell = reason.replace("|", "\\|")
        print(f"| {count} | {cell} | {ex} |")
    return 0


if __name__ == "__main__":
    sys.exit(main())
