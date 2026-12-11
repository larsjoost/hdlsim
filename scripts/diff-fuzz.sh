#!/usr/bin/env bash
# Differential fuzz harness: generate random VHDL fixtures, run hdlsim and a
# reference simulator over them, and diff the normalized report transcripts.
# A diff is a semantic divergence between the two simulators.
#
# Usage:
#   scripts/diff-fuzz.sh OUTDIR --area AREA --count N [--seed S]
#       [--ref-cmd 'CMD'] [--ref-format questa|hdlsim] [--max-time 10us]
#
#   --area        fixture generator area: arith | ctrl | conv
#   --count       number of cases to generate
#   --seed        base seed (default 1); case i uses seed*100003+i, so a
#                 failing case reproduces exactly with the same --seed
#   --ref-cmd     reference simulator command; @FILE@ is replaced by the
#                 fixture path and the command runs with cwd=OUTDIR.
#                 Example (Questa): --ref-cmd 'vsim -c -do "run 10us; quit -f" tb'
#                 Without --ref-cmd the reference is hdlsim itself: a
#                 harness self-check, every case must MATCH.
#   --ref-format  how to normalize the reference transcript: questa (default,
#                 vsim -c "# ** Note: ..." lines) or hdlsim
#
# Outputs in OUTDIR:
#   cases/case_i.vhd        generated fixture
#   cases/case_i.hdlsim.txt normalized hdlsim transcript
#   cases/case_i.ref.txt    normalized reference transcript
#   cases/case_i.diff       the diff, only when the case DIFFs
#   report.txt              one line per case: MATCH | DIFF | ERR(hdlsim) | ERR(ref)
#
# Exit code: 0 when every case MATCHes, 1 otherwise.
# Set HDLSIM_BIN to override the hdlsim binary (default: cargo run -q -p hdlsim).
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
  sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'
  exit 2
}

out=""; area=""; count=""; seed=1; ref_cmd=""; ref_format="questa"; max_time="10us"
while [ $# -gt 0 ]; do
  case "$1" in
    --area) area="$2"; shift 2;;
    --count) count="$2"; shift 2;;
    --seed) seed="$2"; shift 2;;
    --ref-cmd) ref_cmd="$2"; shift 2;;
    --ref-format) ref_format="$2"; shift 2;;
    --max-time) max_time="$2"; shift 2;;
    -h|--help) usage;;
    *) if [ -z "$out" ]; then out="$1"; shift; else usage; fi;;
  esac
done
[ -n "$out" ] && [ -n "$area" ] && [ -n "$count" ] || usage

case "$area" in arith|ctrl|conv) ;; *) echo "unknown area: $area" >&2; exit 2;; esac

if [ -n "${HDLSIM_BIN:-}" ]; then
  hdlsim_bin=( "$HDLSIM_BIN" )
else
  hdlsim_bin=( cargo run -q -p hdlsim -- )
fi

cases="$out/cases"
mkdir -p "$cases"
python3 scripts/diff_fuzz_gen.py "$area" "$seed" "$cases" "$count"

# Normalize a transcript to comparable report lines: drop the simulator's
# own chatter, map severity prefixes to a common [note]/[warning]/[error]
# form, and blank out timestamps.
normalize_hdlsim() {
  sed -E \
    -e '/^hdlsim: /d' \
    -e 's/^[^ ]*\.vhd:[0-9]+: \[(note|warning|error)\] /[\1] /I' \
    -e 's/at t=[0-9]+fs/at t=T/g' \
    -e 's/t=[0-9]+fs/t=T/g'
}
normalize_questa() {
  sed -E \
    -e '/^#    Time:/d' \
    -e 's/^# \*\* (Note|Warning|Error|Fatal): ?/[\L\1] /I' \
    -e 's/at [0-9]+ (fs|ns|us|ms|ps)/at T/g' \
    -e 's/t=[0-9]+ ?[a-z]+/t=T/g'
}

report="$out/report.txt"
: > "$report"
ndiff=0
for f in "$cases"/case_*.vhd; do
  name=$(basename "$f" .vhd)
  htxt="$cases/$name.hdlsim.txt"
  rtxt="$cases/$name.ref.txt"

  set +e
  timeout 60 "${hdlsim_bin[@]}" --no-cache run --top tb --max-time "$max_time" --max-wall 30s \
    "$f" 2>&1 | normalize_hdlsim > "$htxt"
  hcode=${PIPESTATUS[0]}
  if [ -n "$ref_cmd" ]; then
    cmd=${ref_cmd//@FILE@/$f}
    ( cd "$out" && timeout 60 bash -c "$cmd" ) > "$cases/$name.ref.raw" 2>&1
    rcode=$?
    case "$ref_format" in
      questa) normalize_questa < "$cases/$name.ref.raw" > "$rtxt";;
      hdlsim)  normalize_hdlsim  < "$cases/$name.ref.raw" > "$rtxt";;
      *) echo "unknown --ref-format: $ref_format" >&2; exit 2;;
    esac
  else
    # Self-check: the reference is hdlsim itself, output must be identical.
    cp "$htxt" "$rtxt"
    rcode=$hcode
  fi
  set -e

  if [ "$hcode" -ne 0 ] && [ "$hcode" -ne 1 ]; then
    echo "$name ERR(hdlsim exit $hcode)" >> "$report"; ndiff=$((ndiff+1)); continue
  fi
  if [ -n "$ref_cmd" ] && [ "$rcode" -ne 0 ] && [ "$rcode" -ne 1 ] && [ "$rcode" -ne 124 ] && [ "$rcode" -ne 143 ]; then
    echo "$name ERR(ref exit $rcode)" >> "$report"; ndiff=$((ndiff+1)); continue
  fi
  if diff -u "$rtxt" "$htxt" > "$cases/$name.diff"; then
    echo "$name MATCH" >> "$report"
  else
    echo "$name DIFF" >> "$report"
    ndiff=$((ndiff+1))
  fi
done

echo "area=$area seed=$seed cases=$count diffs=$ndiff — report: $report"
[ "$ndiff" -eq 0 ]
