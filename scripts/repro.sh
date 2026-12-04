#!/usr/bin/env bash
# One-command repro capture for internal hdlsim bugs (AGENTS.md debug loop).
#
# Reruns a failing invocation three ways and collects everything into OUTDIR:
#   run.txt        the command as given (stdout+stderr), exit code in meta.txt
#   run-json.txt   same with --error-format json (machine-readable diagnostics)
#   run-trace.txt  same with RUST_BACKTRACE=1 and the --trace* switches
#   meta.txt       hdlsim version, timestamp, args, per-run exit codes
#
# Usage: scripts/repro.sh OUTDIR -- <hdlsim args...>
#   e.g. scripts/repro.sh /tmp/repro-42 -- run --top tb tb.vhd --max-time 10us
# Set HDLSIM_BIN to override the binary (default: cargo run -q -p hdlsim).
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "${1:-}" = "" ] || [ "${2:-}" != "--" ]; then
  echo "usage: $0 OUTDIR -- <hdlsim args...>" >&2
  exit 2
fi
out="$1"
shift 2
args=("$@")

if [ -n "${HDLSIM_BIN:-}" ]; then
  bin=( "$HDLSIM_BIN" )
else
  bin=( cargo run -q -p hdlsim -- )
fi

mkdir -p "$out"
meta="$out/meta.txt"
{
  echo "hdlsim repro capture"
  echo "date: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "version: $(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1) (git $(git rev-parse --short HEAD 2>/dev/null || echo unknown))"
  echo "args: ${args[*]}"
} > "$meta"

run_capture() {
  local name="$1"; shift
  local extra=("$@")
  set +e
  RUST_BACKTRACE=1 "${bin[@]}" "${args[@]}" "${extra[@]}" > "$out/$name" 2>&1
  local code=$?
  set -e
  echo "$name exit: $code" >> "$meta"
}

run_capture run.txt
run_capture run-json.txt --error-format json
run_capture run-trace.txt --trace --trace-dispatch --trace-picked --trace-calls --trace-units --trace-elab

echo "captured in $out:"
ls "$out"
