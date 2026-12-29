#!/usr/bin/env python3
"""Run the AOT census across the runnable AOT fixtures and aggregate the results.

Extracts (fixture_dir, file, top) triples from the `crates/hdlsim/tests/aot_*.rs`
test files — which already encode the fixture directory, file name, and top module
for every design — then runs each through `hdlsim --aot-census` and aggregates the
JSONL into a ranked fallback-reason table via `aot-census-report.py`.

The AOT path triggers on `run` (not `check`), and most of the raw corpus is
non-runnable libraries, so the runnable AOT fixtures are the meaningful census
population. Design-specific tops are taken from the test files rather than derived
from file stems (they don't always match).

Usage:
    scripts/aot-census-run.py [--dry-run] [--limit N] [--bin PATH] [--out FILE]

    --dry-run   only print the extracted (dir, file, top) triples; run nothing
    --limit N   cap the number of designs run (for a quick smoke)
    --bin PATH  hdlsim binary (default: target/debug/hdlsim)
    --out FILE  census JSONL output (default: /tmp/aot-census.jsonl)
"""

import argparse
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
TESTS = REPO / "crates/hdlsim/tests"

# (file, top) inside a tuple table entry: ("file.vhd", "top", ...)
TUPLE_RE = re.compile(r'\(\s*"([^"]+\.(?:vhd|v|vhdl|sv))"\s*,\s*"([^"]+)"')
# run_fixture("file.vhd", "top", ...) direct calls
CALL_RE = re.compile(r'run_fixture\(\s*"([^"]+\.(?:vhd|v|vhdl|sv))"\s*,\s*"([^"]+)"')
# const FIXTURE: &str = "file.vhd";  const TOP: &str = "top";
FIXTURE_RE = re.compile(r'const FIXTURE:\s*&str\s*=\s*"([^"]+)"')
TOP_RE = re.compile(r'const TOP:\s*&str\s*=\s*"([^"]+)"')
# the fixture dir this test file runs against: .join("tests/fixtures/aot_x")
DIR_RE = re.compile(r'tests/fixtures/(aot_[A-Za-z0-9_]+)')


def extract(test_file: Path):
    """Yield (fixture_dir, file, top) triples from one aot_* test file."""
    text = test_file.read_text(encoding="utf-8", errors="replace")
    dirs = DIR_RE.findall(text)
    if not dirs:
        return
    # Primary fixture dir = the most-commonly referenced one in this file.
    fixture_dir = max(set(dirs), key=dirs.count)
    pairs = []
    pairs += TUPLE_RE.findall(text)
    pairs += CALL_RE.findall(text)
    fx, tp = FIXTURE_RE.search(text), TOP_RE.search(text)
    if fx and tp:
        pairs.append((fx.group(1), tp.group(1)))
    seen = set()
    for f, t in pairs:
        if (f, t) in seen:
            continue
        seen.add((f, t))
        yield fixture_dir, f, t


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--limit", type=int, default=0, help="0 = no limit")
    ap.add_argument("--bin", default=str(REPO / "target/debug/hdlsim"))
    ap.add_argument("--out", default="/tmp/aot-census.jsonl")
    ap.add_argument("--jobs", type=int, default=8,
                    help="parallel hdlsim processes (subprocesses are I/O-bound)")
    args = ap.parse_args()

    triples = []
    for tf in sorted(TESTS.glob("aot_*.rs")):
        triples.extend(extract(tf))

    # Dedup across files, preserve order.
    seen = set()
    unique = []
    for d, f, t in triples:
        if (d, f, t) not in seen:
            seen.add((d, f, t))
            unique.append((d, f, t))
    triples = unique

    print(f"extracted {len(triples)} runnable (dir, file, top) triples", file=sys.stderr)
    if args.dry_run:
        for d, f, t in triples[: args.limit or None]:
            print(f"{d}/{f}  top={t}")
        return 0

    if args.limit:
        triples = triples[: args.limit]

    out = Path(args.out)
    if out.exists():
        out.unlink()
    bin_path = args.bin
    if not Path(bin_path).exists():
        print(f"error: hdlsim binary not found at {bin_path}", file=sys.stderr)
        return 2

    def run_one(item):
        """Run one design; return (ok, message). Writes to this worker's part file."""
        d, f, t, part = item
        fixture = TESTS / "fixtures" / d / f
        if not fixture.exists():
            return False, f"skip missing {d}/{f}"
        cmd = [
            bin_path, "--no-cache", "--no-color",
            "--aot-census", str(part),
            "run", "--top", t, "--max-wall", "20s", str(fixture),
        ]
        try:
            subprocess.run(cmd, capture_output=True, timeout=40)
            return True, ""
        except subprocess.TimeoutExpired:
            return False, f"timeout {d}/{f} (top {t})"

    # Partition across workers; each writes its own part file so concurrent
    # appends never interleave, then concatenate the parts into the output.
    jobs = max(1, args.jobs)
    chunks = [[] for _ in range(jobs)]
    for idx, (d, f, t) in enumerate(triples):
        chunks[idx % jobs].append((d, f, t))
    parts = [Path(f"{out}.part{i}") for i in range(jobs)]
    for p in parts:
        if p.exists():
            p.unlink()

    work = [
        (d, f, t, parts[i])
        for i, chunk in enumerate(chunks)
        for (d, f, t) in chunk
    ]
    ran = 0
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        for ok, msg in pool.map(run_one, work):
            if ok:
                ran += 1
            elif msg:
                print(f"  {msg}", file=sys.stderr)

    with open(out, "wb") as dst:
        for p in parts:
            if p.exists():
                dst.write(p.read_bytes())
                p.unlink()
    print(f"ran {ran}/{len(triples)} designs -> {out}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
