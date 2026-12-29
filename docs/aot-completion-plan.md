# AOT Completion Plan

**Goal:** drive hdlsim's AOT (ahead-of-time) path to zero interpreter fallbacks.
**Branch:** `vibe/aot-completion` (from `main` @ `cb70a8bf`, which includes PR #559).
**Status:** living document — update the checkboxes and the Progress Log as work lands.

---

## 0. The fork (decided: BOTH A and B)

The fallback is **per-design, all-or-nothing** (`crates/hdlsim/src/commands/aot.rs:96`):
one unsupported construct anywhere → whole design runs in the interpreter.

Two classes of fallback:

- **Class A — capability gaps.** Constructs that could be compiled to Rust but aren't
  yet (missing `Expr`/`Stmt` arms, signature gates, shape proofs). Plain engineering.
- **Class B — X-divergence guards.** The AOT is **2-state** (`u64`/`u128`); the interpreter
  is **4-state** (models X/Z). Guards like `read of never-written slot` prevent silent
  miscompile (X in interpreter vs 0 in AOT). Cannot be removed in a 2-state AOT.

**Decision (user, this session): pursue BOTH.**
- **Goal A** = eliminate all Class A (capability) fallbacks. Keep Class B guards.
- **Goal B** = make the AOT **4-state** so Class B guards can also be lifted, achieving
  literal zero fallbacks.

> **Scope honesty:** Goal B is a rewrite of the entire AOT codegen + runtime (every value
> becomes value+known-bits, every op X-propagates). It is a multi-session effort and needs
> a design sign-off before implementation (see Phase 5). Do NOT start Goal B codegen without
> confirming the representation with the user — it changes the AOT's performance profile
> (its main advantage) and generated-code size.

---

## Decisions (user, this session)

- **Goal B representation: `Struct { val, x_mask }`** — named struct with helper methods.
  Recorded for Phase 5. User accepted the verbosity/optimization tradeoff.
- **Phase 1 approved to start immediately.**

## Phase 1 — Measure (census). STATUS: IN PROGRESS (1.1 done)

Cannot drive fallbacks to zero without knowing their source. Today the reason is only a
WARN string; the data is collected (`funcall::reject::Cause`) but not aggregated.

- [x] 1.1 Add `--aot-census <file>` flag: append one JSON line per design run
      (`{"top":..,"aot":bool,"reason":..,"cause":..}`). Lands in `globals.rs` (flag) +
      `aot.rs` (`census_record`, `json_str`). Test: `tests/aot_census.rs`.
      **Design note:** the capability check aborts on first error, so each design
      contributes its *first blocking reason* (matches the all-or-nothing fallback model).
      Aggregated across a corpus this yields the first-reason distribution. A deeper
      "collect ALL reject sites per design" mode (convert `check_caps` from `?`-abort to
      collect-and-continue) is a follow-up — see 1.4.
- [ ] 1.2 Add a corpus census runner: script/mode that runs `--aot-census` across the
      existing corpus + user designs and aggregates the JSONL into a ranked table.
- [ ] 1.3 Commit the ranked table here as the priority queue for Phases 2–4.
- [ ] 1.4 (follow-up) Collect-all reject sites per design, so fixing reason #1 doesn't
      just reveal reason #2 invisibly. Invasive: `check_caps`/`check_stmt`/`check_expr`
      currently `?`-abort on first error.

**Deliverable:** ranked fallback-reason table. Phases 2–4 are ordered by it.

## Phase 2 — Funcall subset gaps (highest frequency in real VHDL). STATUS: NOT STARTED

Function calls are where real designs most often fall back. Ordered by expected frequency:

- [ ] 2.1 **`uplevel`** — functions reading/writing global (enclosing-architecture) signals.
      Hard gate `f.uplevel.is_empty()` at `funcall/check.rs:131`. Kernel seeds shadow cells
      at call time + forwards writes back; AOT needs the same (shadow-slot params seeded
      from `self.sig[...]`, write-back on return). *Most common real-design fallback.*
- [ ] 2.2 **`dyn_locals`** — locals whose width reads a formal (`variable x : string(1 to size)`).
      Gate at `funcall/check.rs:130`. Requires re-folding the width expr per call at the
      call site (kernel does this; AOT must emit the fold inline).
- [ ] 2.3 **Direct self-recursion** — rejected at `callee_supported` (`index == caller`).
      Mutual cycles admitted in PR #559; direct recursion needs the same provisional-admit
      + a runtime depth guard (kernel has `max_fn_calls`; AOT has none).
- [ ] 2.4 **Non-`In` modes / non-`Constant` classes** — `out`/`inout` copy-back and
      signal-class formals. Requires emitting copy-back on return.
- [ ] 2.5 **Missing `Expr` arms in function bodies**: `Prev` (`'last_value`), `Rising`/
      `Falling`, `ToString` (`'image`), `Stream`, `Hier`.
- [ ] 2.6 **Missing `Stmt` arms in function bodies**: `report` syscall, `case?`.
      (`wait`/timing in functions likely stays out.)

## Phase 3 — Process-level gaps. STATUS: NOT STARTED

- [ ] 3.1 **`ExprStmt`** — bare expression statements (common in Verilog). Small codegen arm.
- [ ] 3.2 **Dynamic assert/report messages** — non-constant message expressions.
- [ ] 3.3 **`case?`** (matching case) in process + funcall bodies.
- [ ] 3.4 **Signed-binop / mixed-width bitwise gaps**; **wide arithmetic shift**.
- [ ] 3.5 **`wait until ... on all`**; **for-loop init/step with loop control**.
- [ ] 3.6 **Long tail**: `Stream` short-top-chunk, `$const_idx` dynamic part-selects,
      force/release partial writes, delayed-assignment storage limits, signal attrs on
      unproven vectors.

## Phase 4 — Redefine "done" for the X-guards (Goal A UX). STATUS: NOT STARTED

Even after 2–3, designs reading uninitialized values still fall back — correctly. Make the
UX honest so "no surprising fallbacks" is achievable and enforceable:

- [ ] 4.1 **Split the WARN into two classes**: `AOT capability gap: <reason>` (hdlsim bug,
      fixable) vs `AOT X-guard: <reason>` (design reads X; fallback is correct). Different
      log targets so users can filter.
- [ ] 4.2 **`--aot-strict`**: turn any Class A fallback into a hard error (fail CI); Class B
      stays a warning. Makes "no capability fallbacks" enforceable per-design in CI.

## Phase 5 — Goal B: 4-state AOT (literal zero fallbacks). STATUS: DESIGN CHOSEN — not started

> Representation decided by user this session: **`Struct { val, x_mask }`**. Still the large
> one — prototype (5.2) before any rollout.

- [x] 5.1 **Design decision**: representation = `Struct { val, x_mask }` (chosen by user).
- [ ] 5.2 Prototype the representation on ONE op (e.g. `and`) + ONE guard (`read of
      never-written slot`), measure perf/code-size delta vs 2-state.
- [ ] 5.3 Decide go/no-go based on 5.2 measurements, then scope the full rollout.
- [ ] 5.4 Roll out 4-state across codegen + runtime; lift Class B guards incrementally,
      keeping the differential tests (interpreter vs AOT transcripts) green throughout.

---

## Definition of done

- **Goal A:** census shows only Class B (X-guard) reasons across corpus + user designs;
  `--aot-strict` passes on all Class-A-free designs; every fallback WARN names its class.
- **Goal B:** 4-state AOT produces byte-identical transcripts to the interpreter on the
  differential corpus, including X-reading designs; Class B guards lifted.

## Progress log

- (session start) Plan written. PR #559 already merged to main (`cb70a8bf`). Branch
  `vibe/aot-completion` created from main.
- (this session) User decided: pursue BOTH Goal A and Goal B; Goal B representation =
  `Struct { val, x_mask }`. Phase 1.1 implemented + tested (`--aot-census` flag, JSONL
  record per design, `tests/aot_census.rs`). clippy/fmt/ratchet clean; AOT funcall tests
  green. Next: Phase 1.2 corpus census runner.
