# Debugging lessons from PR #290 bug-spec batch 1

Seven Questa-verified semantic divergences were fixed in one session. This
doc records what made that fast or slow, and what hdlsim should add so the
next batch is faster. Ranked by time saved per implementation cost.

## What worked well (keep)

- **`hdlsim ir --top <tb> <file>`** was the single most useful tool. Dumping
  the lowered IR immediately showed that `'H'`/`'L'`/`'W'` literals had
  collapsed to `bits: "x"` (bug 6 root cause) and that the div-by-zero
  expression was not constant-folded. No source reading needed.
- **`--trace-assign <sig>`** pinpointed the exact assign index writing each
  driver value, which exposed that the multi-driver resolution was
  last-write-wins.
- **Expected-red test fixtures** with Questa ground truth in the header made
  each bug unambiguous — no "is this actually wrong?" deliberation.

## What was slow (and the fix)

### 1. Entity-name mismatch between test and fixture `[QUICK WIN]`

Two of the seven fixtures (`tb_resweak.vhd`, `tb_waveforms.vhd`) declared an
entity name that didn't match the `--top` the test passed. The failure mode
was a generic "design unit not found" elaboration error that sent the
debugger looking at library resolution instead of the actual semantic bug.

**Fix:** a one-line check in the test harness (or a `#[test]` helper) that
parses the fixture's `entity X is` and asserts it matches the `--top`
argument. Or: name fixtures after their entity automatically.

### 2. No way to see the resolution table in action

Bug 6 had two layers: literal lowering AND `image` rendering AND multi-driver
resolution. Each layer could mask the others. A `--trace-resolve <sig>` flag
that prints each driver value and the resolved result per bit would have
isolated the layer in one run.

### 3. The `transport` keyword was parsed but silently discarded

The parser's `eat_delay_mechanism` consumed `transport`/`inertial`/`reject`
without recording them. Debugging bug 5 required reading parser source to
discover this. **Fix:** record the delay mechanism in the CST (one child
node per keyword) so the lowerer can see it, and emit a warning when a
`reject` clause is present but unsupported.

### 4. Multi-driver signals had no resolution — last-write-wins was invisible

Nothing in the IR or trace indicated a signal was multi-driven. The
`--trace-assign` output showed writes but not that they were overwriting each
other. **Fix:** `hdlsim analyze` should report "signal X has N continuous
drivers (resolved)" so the agent knows resolution applies. A
`--list-drivers <sig>` command would show each driver's source location.

### 5. Division by zero produced X with no diagnostic

The `Value::binop` returned `None` → X, silently. **Fix (done):** latch a
`math_fault` and stop with an error. Generalization: any operation that
produces X from defined inputs (overflow, divide-by-zero, out-of-range index)
should be traceable with `--trace-faults` to see which operation faulted.

## Suggested new debug surface

| Flag | What it prints | Bugs it would have caught |
|------|---------------|---------------------------|
| `--trace-resolve <sig>` | Per-bit driver values + resolved result on multi-driven signals | Bug 6 |
| `--list-drivers <sig>` | Each continuous assign driving a signal, with file:line | Bug 6 |
| `--trace-faults` | Every operation that produced X from defined inputs | Bug 7 |
| `--check-entity-names` | Warn when a fixture's entity name != --top arg | Test/fixture mismatch |
| `analyze` rule: "N drivers on resolved signal" | Static report of multi-driven signals | Bug 6 |

## Process note

The PR's suggested fix order (resolution table → waveform → div-zero →
registry → formal bounds) worked well: independent areas first, shared
subsystem last. Keep that pattern for future bug-spec batches.
