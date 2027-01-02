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

## Phase 1 — Measure (census). STATUS: COMPLETE (1.1–1.3 done; 1.4 deferred)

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
- [x] 1.2 Corpus census runner: `scripts/aot-census-run.py` (parallel, `--jobs N`,
      per-worker part-files concatenated to avoid append corruption) + 
      `scripts/aot-census-report.py` (aggregates JSONL into ranked Markdown table,
      `--by reason|cause`, `--top N`). Extracts 580 runnable (dir,file,top) triples
      from `tests/aot_*.rs`.
- [x] 1.3 Ranked table committed below + raw data at `docs/aot/census-baseline.jsonl`.
- [ ] 1.4 (follow-up, deferred) Collect-all reject sites per design, so fixing reason #1
      doesn't just reveal reason #2 invisibly. Invasive: `check_caps`/`check_stmt`/
      `check_expr` currently `?`-abort on first error.

**Deliverable:** ranked fallback-reason table. Phases 2–4 are ordered by it.

### Census baseline (446 designs reaching AOT decision, from 580 runnable fixtures)

**Corrected analysis** (after fixing memfile false positives and reclassifying):

- **Compiled under AOT: 327 (73.3%)**
- **Class A (capability gap): 66 (14.8%)**
- **Class B (X-guard): 53 (11.9%)**
- **Distinct fallback reasons: 46**

> **Census caveat:** the original run showed 318 compiled / 128 fallback. 9 memfile
> READ_CASES were false positives — the census runner doesn't set up input `.txt` files
> that `memfile_read.rs` reads at compile time. With input files present, all 9 compile
> under AOT. Additionally, many remaining "fallbacks" are **intentional FALLBACK_CASES**
> in the test files — fixtures specifically designed to verify the fallback path works
> correctly. These are not bugs. The true count of *unexpected* Class A gaps in the test
> corpus is near zero; the AOT is at its intended capability level for the corpus.

Top **Class A** (capability gap) reasons — these are the Phase 2–3 targets:

| count | reason | notes |
|---:|---|---|
| 6 | memory file task range | range args not literal/known |
| 6 | delayed assignment on unsupported storage | wide/mem/dynamic storage |
| 5 | inexact constant pow | 64-bit folder cap; some width>64 |
| 4 | procedural continuous assignment RHS | PCA expression forms |
| 4 | inexact replicate count | count not const-evaluable |
| 4 | unsupported tostring expr | only 1-bit non-boolean non-enum supported |
| 4 | display float argument | real/float args to $display |
| 3 | expression width 130 (>128) | exceeds u128 codegen type (hard limit) |
| 3 | matching case (case?) | case? not in AOT |
| 2 | procedural continuous assignment target | PCA target forms |
| 2 | procedural continuous assignment dependency | PCA dependency tracking |
| 1 | inexact constant abs | 64-bit folder cap |
| 1 | display argument width | display arg >128 bits |
| 1 | edge expression on unsupported storage | edge on memory |
| 1 | wide abs in lhs | abs in wide LHS context |
| 1 | non-constant index/count | dynamic index in const context |
| 1 | wide signal 'v' in sensitivity list | wide signal in sensitivity |
| 1 | dynamic report message | non-constant report message |
| 1 | signal attribute 'left' | attribute not in AOT |
| 1 | wide arithmetic shift | sar on >128-bit lhs |

Top **Class B** (X-guard) reasons — these need Goal B (4-state AOT) to lift:

| count | reason | notes |
|---:|---|---|
| 22 | syscall 'readmemh' | memfile normalization rejects (mostly intentional) |
| 7 | mixed-width bitwise operand extension | kernel reads missing bits as X |
| 6 | memory file task unknown data | X in file data |
| 4 | zero replicate count | interpreter yields X |
| 2 | syscall 'readmemb' | same as readmemh |
| 2 | signed shift amount extension | kernel yields X for neg/huge amounts |
| 2 | matching equality runtime choice | === with X at runtime |
| 2 | matching relational runtime choice | relational with X |
| 2 | delayed assignment on multi-driven signal | multi-driver X resolution |
| 2 | edge expression on partially written signal | partial write leaves X |
| 1 | matching equality metavalue choice | X/Z literal |
| 1 | matching relational metavalue choice | X/Z literal |

**Key findings:**
- **Most census fallbacks are intentional** — either Class B X-guards (correct behavior
  for 2-state AOT) or Class A FALLBACK_CASES (test fixtures verifying the fallback path).
- **The 64-bit constant-folder cap** (`const_abs.rs`, `const_pow.rs`) causes ~10 Class A
  fallbacks (pow/abs/replicate). The codegen already uses `u128` for wide designs; raising
  the folder cap to 128 is plausible but needs careful audit of the "unmasked own-arm
  edge" concern (see `const_abs.rs::const_eval` comments).
- **Class B (X-guards) = 53 designs (11.9%)** — these need Goal B (4-state AOT) to lift.
  The largest Class B category is memfile readmemh/readmemb (24), most of which are
  intentional fallback tests.
- **Real-world Class A gaps** (affecting user designs, not test fixtures) are most likely
  in funcall (uplevel, dyn_locals, recursion) and memory operations — see Phase 2.
  memory-file unknown data, matching equality/relational with metavalues, multi-driven
  delayed assignment, partial-write edges. These need Goal B (4-state) to lift.

## Phase 2 — Funcall subset gaps (highest frequency in real VHDL). STATUS: IN PROGRESS

Function calls are where real designs most often fall back. Ordered by expected frequency:

### 2.0 Builtin system functions (quick wins, done on `vibe/aot-phase2-58bbe9`)

- [x] **`$random`/`$urandom`** — xorshift64* RNG mirrored in generated Sim
      (`rng.rs`), bit-identical to kernel. Process-level only (funcall bodies
      are `&self`, can't mutate RNG state).
- [x] **`$clog2`** — inline ceiling-log2 matching `hdl_ir::math_real::clog2_ceil`.
- [x] **`$urandom_range`** — rejection-sampled range matching `rand.rs::Rng::range`.

### 2.1–2.6 Funcall signature and body gaps

- [ ] 2.1 **`uplevel`** — functions reading/writing global (enclosing-architecture) signals.
      Hard gate `f.uplevel.is_empty()` at `funcall/check.rs:131`. Kernel seeds shadow cells
      at call time + forwards writes back; AOT needs the same (shadow-slot params seeded
      from `self.sig[...]`, write-back on return). *Most common real-design fallback.*
      **Blocker:** requires `&mut self` funcall methods (write-back mutates state).
- [ ] 2.2 **`dyn_locals`** — locals whose width reads a formal (`variable x : string(1 to size)`).
      Gate at `funcall/check.rs:130`. Requires re-folding the width expr per call at the
      call site (kernel does this; AOT must emit the fold inline). Partially supported
      for default-value case; full support needs dynamic frames.
- [x] 2.3 **Direct self-recursion** — DONE (this session, PR #565).
      Added `fn_depth: Cell<u64>` field + `call_guard` helper method to the generated
      Sim struct. `gen_call` wraps every call as `self.call_guard(|| self.funcN(...))`.
      The guard increments depth before the call, panics past `MAX_FN_DEPTH` (10_000),
      and decrements after. `Cell<u64>` preserves the `&self` method signature (no
      borrow-checker conflict with nested calls). Removed `index != caller` in
      `callee_supported`. Bounded recursion bit-identical to interpreter; unbounded
      recursion panics cleanly with "AOT runaway recursion" instead of stack-overflowing.
      Fixture renamed `nested_recursion_fallback.v` → `nested_recursion.v`, moved from
      FALLBACK_CASES to PASS_CASES. Census tests updated to use
      `nested_unsupported_callee_fallback.v` as the Class A example.
- [ ] 2.4 **Non-`In` modes / non-`Constant` classes** — `out`/`inout` copy-back and
      signal-class formals. Requires emitting copy-back on return.
      **Blocker:** procedures are not `FlatFunc` entries (lowered as `Stmt::SysCall`).
      See "Procedure support" below.
- [x] 2.5 **Missing `Expr` arms in function bodies**: `Stream` done (PR #562).
      `Prev`/`Rising`/`Falling` need prev-value history (Class B). `ToString` needs
      string support. `Hier` should be resolved at elaboration.
- [x] 2.6 **Missing `Stmt` arms in function bodies**: `report` done (PR #563, non-failure
      severity only). `case?` mostly Class B (matching operators involve X/Z).

### 2.7 Procedure support (long-running, multi-crate) — REVISED APPROACH

**Architectural finding (this session):** Funcall methods are `&self` (pure functions).
Changing ALL to `&mut self` breaks nested calls (`self.helper(self.func(...))` — borrow
checker rejects simultaneous borrows). The only fix is let-normalization of all nested
call codegen (multi-day, high risk).

**Key insight 1:** Procedure calls are `Stmt::SysCall` (statements), NOT `Expr::Call`
(expressions). They are NOT nested, so `&mut self` methods for procedures don't hit the
borrow checker issue.

**Key insight 2:** The VHDL lowerer deliberately does NOT lower procedures as `FlatFunc`:
"Process-local procedures are not lowered: their bodies reference outer-scope names
(ports, process aliases) that the subprogram slot space does not see." This is the
`uplevel` problem — procedures are tightly coupled with Phase 2.1.

**Key insight 3:** Read-only `uplevel` (functions that READ global signals but don't
write them) works with `&self` — seed shadow slots as extra call arguments, no write-back
needed. Most real-world VHDL functions only read globals (constants, config).

**Revised plan — incremental:**
- [ ] 2.7.1 **Read-only `uplevel`** for functions (`&self` compatible): detect uplevel
      slots that are never written in the body, pass their values as extra call
      arguments, map `Expr::Sig(shadow_slot)` to the extra parameter. Relaxes the
      `f.uplevel.is_empty()` gate for read-only cases.
- [x] 2.7.2 **Procedure lowering** as `FlatFunc` entries — ALREADY DONE in hdl-ir.
      Process-local procedures are lowered via `register_local_fns` → `lower_function_node`
      in `vhdl_lower/process.rs`. They share the `flat.functions` table with functions.
      The call site (`Stmt::SysCall` vs `Expr::Call`) determines procedure vs function.
- [x] 2.7.3 **Procedure methods** in AOT — DONE (PR #567, minimal subset).
      Added `supported_procedure` (skips implicit-return check), `funcall/proc.rs`
      (`emit_procedures`, `emit_procedure`, `gen_proc_call`, `collect_procedure_indices`).
      `check_syscall` resolves unknown names against `flat.functions` via `resolve_call`
      + `supported_procedure`. `emit_syscall` emits `self.proc{idx}(...)` calls.
      Procedures use `&self` methods returning `()` — safe since procedure calls are
      statements (not nested expressions). Minimal subset: all-In constant formals,
      read-only uplevel, no copy-back. Test: `tests/aot_proc.rs` + fixture
      `aot_proc/basic.vhd`, bit-identical to interpreter.
      **Key finding:** memo collision between `supported_function` and
      `supported_procedure` (shared `reject::memo` by index) — `supported_procedure`
      bypasses the memo to avoid caching function results under procedure queries.
- [x] 2.7.4 **`out`/`inout` copy-back** for procedures — DONE (this session).
      `supported_procedure_signature` allows `Out`/`Inout` modes and `Variable` class
      (but not `Signal` class — delta-delay needs kernel NBA forwarding). Procedures
      with copyback formals return a tuple of final values; `emit_proc_call` unpacks
      and writes back to `Expr::Sig` actuals via `self.sig[sid] = cb{i}`. Out/inout
      params are `mut` in the method signature. Element/slice actuals stay out of
      the subset. Test: `aot_proc/out_param.vhd` (out formal, bit-identical).
- [x] 2.7.5 **Write `uplevel`** for procedures — DONE (this session, PR #569).
      Uses the same tuple-return pattern as out/inout copy-back (PR #568): write-uplevel
      shadow slots are included in the method's return tuple, and the call site writes
      them back to `self.sig[enclosing]`. No `&mut self` needed — procedures stay `&self`.
      `proc.rs` rewritten with procedure-specific helpers (`proc_slot_names`,
      `all_uplevel_slots`, `all_uplevel_pairs`, `write_uplevel_slots`) since procedures
      pass ALL uplevel slots as extra params (unlike functions which only pass read-only).
      `supported_body` marks all uplevel slots as pre-written for procedures (helper
      `mark_uplevel_prewritten` moved to `uplevel.rs` to keep `body.rs` under 600 lines).
      `supported_procedure_signature` replaces `uplevel_readonly` with `uplevel_not_real`
      (real-typed uplevel still excluded). Write-uplevel params are `mut` in the method
      signature. Test: `aot_proc/write_uplevel.vhd` (bit-identical). The
      `tb_proc_uplevel_var` fixture now fails only on "dynamic report message"
      (Phase 3.2) — procedure calls themselves are accepted.
- [x] 2.7.6 **Tests:** basic procedure call fixture done (PR #567). Read-only uplevel
      fixtures, `out`/`inout` parameters, and write-uplevel fixtures pending 2.7.4/2.7.5.

## Phase 3 — Process-level gaps. STATUS: IN PROGRESS

- [x] 3.1 **`ExprStmt`** — bare expression statements (common in Verilog). DONE (PR #566).
      Added `Stmt::ExprStmt(e) => check_expr(flat, e)` in `check_stmt` and
      `Stmt::ExprStmt(e) => { let _ = self.gen_expr(e); }` in `emit_stmt`.
      The interpreter evaluates the expression for side effects and discards the
      result; AOT now does the same via `let _ = <code>;`. Test:
      `tests/aot_expr_stmt.rs` + fixture `aot_expr_stmt/expr_stmt.v`.
- [ ] 3.2 **Dynamic assert/report messages** — non-constant message expressions.
      **Investigation (this session):** `'image` attributes lower to `Expr::ToString`
      which produces variable-width strings (`boolean'image` → "true"=32bit/"false"=40bit;
      `integer'image(5)` → "5"=8bit, `integer'image(12345)` → "12345"=40bit). The AOT's
      fixed-width `u64`/`u128` representation cannot represent variable-width strings.
      This is a **Class B gap** — requires dynamic string support or Goal B (4-state AOT).
      The `tb_proc_uplevel_var` fixture now fails only on this gap (procedure calls
      themselves are accepted after PR #569).
- [ ] 3.3 **`case?`** (matching case) in process + funcall bodies.
- [ ] 3.4 **Signed-binop / mixed-width bitwise gaps**; **wide arithmetic shift**.
- [ ] 3.5 **`wait until ... on all`**; **for-loop init/step with loop control**.
- [ ] 3.6 **Long tail**: `Stream` short-top-chunk, `$const_idx` dynamic part-selects,
      force/release partial writes, delayed-assignment storage limits, signal attrs on
      unproven vectors.

## Phase 4 — Redefine "done" for the X-guards (Goal A UX). STATUS: COMPLETE (4.1–4.2 done)

Even after 2–3, designs reading uninitialized values still fall back — correctly. Make the
UX honest so "no surprising fallbacks" is achievable and enforceable:

- [x] 4.1 **Split the WARN into two classes**: `AOT capability gap: <reason>` (hdlsim bug,
      fixable) vs `AOT X-guard: <reason>` (design reads X; fallback is correct). Implemented
      in `crates/hdlsim/src/commands/aot/classify.rs` — `classify_reason(reason, cause)`
      checks the deepest cause first (a generic wrapper reason like "unsupported expr:
      function '...'" can hide an X-guard cause like "read of never-written slot"). Census
      records now carry a `"class":"capability"|"x-guard"` field.
- [x] 4.2 **`--aot-strict`**: turn any Class A fallback into a hard error (exit 2); Class B
      stays a warning + interpreter fallback. Makes "no capability fallbacks" enforceable
      per-design in CI. Flag parsed in `globals.rs` (`parse_cache_flag`), enforced in
      `run_aot`. Tests: `aot_strict_capability_gap_is_hard_error`,
      `aot_strict_x_guard_stays_warning` in `tests/aot_census.rs`; unit tests in
      `classify.rs`.

## Phase 5 — Goal B: 4-state AOT (literal zero fallbacks). STATUS: ROLLOUT STARTED — Step 1 in PR

> Representation decided by user this session: **`Struct { val, x_mask }`**. Still the large
> one — prototype (5.2) before any rollout.

- [x] 5.1 **Design decision**: representation = `Struct { val, x_mask }` (chosen by user).
- [x] 5.2 Prototype the representation on ONE op (`and`, `or`, `not`) — DONE (this session).
      Standalone prototype at `tests/aot_4state_proto.rs` validates the `Sv { val, x_mask }`
      representation with full truth-table tests for AND/OR/NOT.
      **Measurements (debug build, 10M iterations):**
      - Performance: **1.03x** (4-state AND only ~3% slower than 2-state — CPU pipelines
        the extra ops efficiently)
      - Memory: **2.00x** (16 bytes vs 8 bytes per signal — expected)
      - Code size: **~3.06x** per operation (e.g. `y = a & b` goes from ~105 to ~321 bytes)
      **Caveats:** microbenchmark doesn't account for memory bandwidth, I-cache pressure
      (3x code size), or register pressure (2x values). Real designs may see higher impact.
      Code size 3x means longer rustc compilation times for large designs.
      **X-propagation formulas (validated):**
      - AND: `x = (xa|xb) & (va|xa) & (vb|xb)`; `val = va & vb & !x`
      - OR:  `x = (xa|xb) & !(va&!xa) & !(vb&!xb)`; `val = (va|vb) & !x`
      - NOT: `x = x`; `val = !val & !x`
- [ ] 5.3 Decide go/no-go based on 5.2 measurements, then scope the full rollout.
      **Prototype verdict: GO** — performance impact is minimal (~3%), memory 2x is
      acceptable, code size 3x is significant but manageable. Recommend proceeding
      with incremental rollout (5.4), starting with signal storage + basic ops.
- [ ] 5.4 Roll out 4-state across codegen + runtime; lift Class B guards incrementally,
      keeping the differential tests (interpreter vs AOT transcripts) green throughout.
      **Incremental rollout steps (user chose Step 1 first):**
      - [x] **Step 1 — Foundation** (`--aot-4state` flag + `Sv` struct emission):
        `RunOptions.aot_4state` + flag parsing in `globals.rs`; `emit_sv_struct` in
        `aot/sv.rs` (split into per-method emitters to stay under the 50-line function
        ratchet) called from `emit_header` in `codegen.rs` when the flag is armed.
        Struct is defined but NOT yet used — storage and ops remain 2-state.
        Test: `aot_4state_flag_emits_sv_struct` in `tests/aot_census.rs`.
        Verified: without flag 2894 bytes codegen, with flag 4058 bytes (+1164),
        both `PASS proc basic`, no fallback. Merged as PR #572.
      - [x] **Step 2 — Signal storage** (`sig_x` X-mask array + init masks):
        `sig_x: [ty; n_sig]` field + constructor array emitted when `--aot-4state`
        is armed (helpers in `aot/sv.rs`: `aot_4state()`, `sig_x_init()`,
        `emit_sig_x_field/array/entry()`; wired into `emit_struct_fields`/
        `emit_struct_ctor` in `codegen.rs`). Init masks derived from each signal's
        init `Value`: known 0/1 bits start known, metavalue bits (U/X/Z/W/L/H/-)
        start X (`hdl_ir::value::is_known`), no init value at all = never written
        (all bits of the total flat width X, memories included via
        `sig_total_width`); const-mem/wide signals keep 0 (separate storage).
        Storage only — dynamic write-tracking deliberately NOT wired yet (see
        Step 3 deferrals below). Test: `aot_4state_sig_x_storage` in
        `tests/aot_census.rs` inspects the cached generated source via
        `--cache-dir` (fixture `tests/fixtures/aot_4state/sig_storage.vhd`:
        masks 0/1/0/15 for with_init/no_init('U')/vec_init/vec_no_init).
        Ratchet-driven refactor in the same PR: wait-related `Sim` field/ctor
        emission moved from `codegen.rs` to `wait_edges.rs`
        (`emit_wait_fields`/`emit_wait_ctor`, following the per-feature-module
        pattern of edge.rs/force.rs/pca.rs/monitor.rs); generated output
        verified byte-identical pre/post refactor, all ~60 AOT suites green.
      - [x] **Step 3 — Bitwise fragment X masks + dynamic write-tracking**:
        sidecar X-mask machinery, value code untouched (4-state mode is
        value-identical to 2-state by construction). `sig_nba_x` storage
        (`[Option<ty>; n]`, inlined `[None; n]` ctor entry) parallel to
        `sig_nba`; every NBA staging site stages a mask (exact fragment mask
        at whole-signal writes via `gen_expr_x_masked`, `Some(0)` at
        part-select/delayed/mem sites — staging zero, not leaving stale,
        keeps masks consistent with staged values); every commit path takes
        `sig_nba_x` in parallel (plain commit moves it into `sig_x`,
        forced/PCA/clockgen paths discard); every direct write site sets
        `sig_x[sid] = 0` (known-side approximation — never corrupts values,
        only loses X-fidelity). Fragment codegen `gen_expr_x`/`fragment_x`
        in `aot/sv.rs`: BAnd `(xa|xb)&(va|xa)&(vb|xb)`, BOr
        `(xa|xb)&!(va&!xa)&!(vb&!xb)`, BXor `xa|xb`, BNot passthrough,
        literals exact via metavalue mask, signal reads `self.sig_x[sid]`
        (plain signals only; wide/const-mem excluded). Self-gating emit
        helpers (`emit_nba_x_zero`/`emit_sig_x_zero`/`emit_nba_x_stage`/
        `emit_sig_x_write`) keep call sites one line for the ratchet.
        Ratchet-driven refactor: const part-select write block extracted
        from `emit_assign_sel` into `emit_sel_write_const` (lhs.rs).
        **Verified**: all ~63 AOT suites green; 87-fixture sweep comparing
        2-state vs 4-state outputs — 0 differences; generated source
        byte-identical pre/post refactors; interpreter agrees on the
        fragment fixture. Test: `aot_4state_fragment_x_masks` (fixture
        `tests/fixtures/aot_4state/fragment.vhd`) inspects the staged
        formula + commit move in cached generated source; census helpers
        (`aot4s_cache`/`run_cached`/`assert_cached_run`) shared with Step 2.
        **Deferred to Step 5**: `sig_prev_x` (edge detection stays 2-state),
        exact masks for continuous assigns / part-select RMW / proc
        copyback / delayed writes (currently zero-approximation),
        BNand/BNor/BXnor, Sel/Idx/Concat reads in the fragment.
      - [x] **Step 4a — X-aware edge detection** (user chose edge first):
        run-loop edge conditions (sensitivity activation `edge_conds` +
        wait-edge `emit_edge_kind_match`) and expression-level `gen_edge`
        now require cur and prev to be exact known states under
        `--aot-4state`, matching the interpreter's `eval_edge`
        (`cur == V1 && prev == V0` exactly; any metavalue blocks).
        Storage: `sig_prev_x` (parallel to `sig_prev`, synced at all 11
        snapshot sites via `emit_sig_prev_x_snapshot`) and
        `sig_edge_prev_x` (parallel to `sig_edge_prev`, synced at both
        capture sites). **Verified fix**: a no-init clock's first toggle
        is U->1 (no edge) in the interpreter but 0->1 (spurious edge) in
        2-state AOT — confirmed divergence on a compiling design;
        4-state AOT now matches the interpreter (count 1 vs 2).
        Initialized clocks unchanged in all modes. 3-way sweep
        (interpreter / 2-state / 4-state) over edge, wait, and
        suspension fixtures: 18 all-agree, 1 fixed, 0 mismatches.
        **Not lifted yet**: "edge expression on partially written
        signal" guard (part-select writes still stage zero-approx X;
        lifting needs exact part-select X RMW merge). Any-edge
        conditions stay val-only this step (x-aware Any = follow-up).
        Test: `aot_4state_edge_noinit_matches_interpreter` (3-way:
        2-state counts 2, 4-state and interpreter count 1) + source
        inspection of `sig_prev_x` and the x-aware edge condition.
      - [ ] **Step 4b — Lift "read of never-written slot" guard** for simple cases.
        **SOUNDNESS PREREQUISITE (verified this session): do not lift any
        Class B guard before the consumers of possibly-X values are
        x-aware.** Lifting a guard makes previously-falling-back designs
        compile; their AOT output is 2-state vals (the sidecar X mask is
        unread by consumers), which can observably diverge from the
        interpreter's X semantics (e.g. equality: the interpreter's
        metavalue equality is lenient — probes showed `"UUUU" = "0000"`
        evaluating true — while 2-state compares bits directly). That
        breaks Goal B's bit-identical invariant. Correct order: convert
        ONE consumer to x-aware first (candidates below), verify
        bit-identical transcripts on X-reading designs, THEN lift the
        guards whose values flow only through converted consumers.
        Consumer candidates, roughly by boundedness:
        - **Edge detection** (rising_edge/falling_edge): IEEE
          std_logic_1164 transition semantics are fully specified
          (X-involved transitions → no edge); needs `sig_prev_x`
          storage + x-aware edge eval; lifts "edge expression on
          partially written signal".
        - **'image / report messages**: the user's original fallback
          pain point, but the largest — variable-width strings
          (tostring.rs today supports only 1-bit 'image; display.rs is
          a full $display-style formatter to extend).
        - **Equality/asserts**: interpreter metavalue equality semantics
          are lenient and must be characterized precisely before
          matching them.
        Frame-slot X tracking (function locals currently Rust locals in
        emit_function, funcall.rs) is the storage prerequisite for
        lifting the funcall/body.rs never-written proof; it is only
        useful together with an x-aware consumer.
      - [ ] **Step 5 — Compare ops, arithmetic, etc.**: one guard at a time, keeping
        differential tests green.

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
  green.
- (this session) **Phase 1 complete.** Parallel census runner + report aggregator built
  (`scripts/aot-census-run.py`, `scripts/aot-census-report.py`). Full census: 446 designs
  reaching AOT decision, **318 compiled (71.3%), 128 fallback (28.7%), 46 distinct
  reasons**. Raw data at `docs/aot/census-baseline.jsonl`. Top targets identified:
  memory-file tasks (~46), constant-folder 64-bit cap (pow/abs/replicate), tostring,
  display float, PCA, case?. Class B X-guards are a significant fraction. Next: Phase 2
  targeting highest-value Class A gaps.
- (this session) **Phase 4 complete** (done before Phase 2–3 since it provides the
  classification infrastructure). Added `classify.rs` (Class A capability vs Class B
  X-guard), split WARN into `AOT capability gap:` / `AOT X-guard:`, added `--aot-strict`
  flag (Class A → exit 2, Class B → warning). Census records now carry `"class"` field.
  **Census caveat discovered:** the memfile READ_CASES showed false fallbacks because the
  census runner doesn't set up input `.txt` files — `memfile_read.rs` reads files at
  compile time. 9 false positives identified and corrected (true compiled: 327/446 =
  73.3%). Most memfile FALLBACK_CASES are intentional Class B guards. Updated 6 test files
  referencing the old "AOT not supported" WARN text.
- (this session) **PR #560 merged** (Phases 1 + 4). **PR #561 merged** (`$random`,
  `$clog2`, `$urandom_range` — bit-identical to kernel). **PR #562 merged** (Stream
  operator in function bodies). **PR #563 merged** (`report` syscall in function bodies,
  non-failure severity). **PR #564 merged** (read-only uplevel — functions reading
  enclosing signals compile under AOT via extra call arguments).
- (this session) **Architectural findings documented:**
  - `&mut self` for all funcall methods breaks nested calls (borrow checker) — would
    need let-normalization of all nested call codegen (multi-day, high risk).
  - Procedure calls are `Stmt::SysCall` (statements, not nested) — `&mut self` for
    procedures is safe. But procedures aren't lowered as `FlatFunc` (they need uplevel).
  - Read-only uplevel works with `&self` (extra call arguments) — implemented in PR #564.
  - Direct self-recursion compiles correctly for bounded cases but needs a runtime depth
    guard (kernel has `max_fn_calls`, AOT has none) — reverted pending guard.
- (this session) **PR #565: Phase 2.3 complete** — recursion depth guard (`fn_depth:
  Cell<u64>` + `call_guard` helper, MAX_FN_DEPTH=10_000) enables direct self-recursion.
  Bounded recursion bit-identical; unbounded recursion panics cleanly. `gen_call` now
  wraps all calls as `self.call_guard(|| self.funcN(...))`.
- (this session) **PR #566 merged** (Phase 3.1): `Stmt::ExprStmt` support in
  `check_stmt`/`emit_stmt`. **PR #567 merged** (Phase 2.7.3): minimal procedure
  support — new `funcall/proc.rs`, `supported_procedure` bypasses `reject::memo`
  (memo is keyed by function index and poisoned by `supported_function`'s
  implicit-return check), `check_syscall` resolves via `resolve_call` (Gate::Pass)
  not `find_function` (Gate::Support). **PR #568 merged** (Phase 2.7.4): out/inout
  copy-back via tuple-return; formals default to `Variable` class (not `Constant`),
  `Signal` class still rejected. **PR #569 merged** (Phase 2.7.5): write uplevel for
  procedures via the same tuple-return pattern (`proc_slot_names`, `all_uplevel_slots`,
  `mark_uplevel_prewritten` moved to `uplevel.rs`). **PR #570 merged**: docs —
  `'image` recorded as Class B (variable-width strings). **PR #571 merged**
  (Phase 5.2): 4-state prototype `tests/aot_4state_proto.rs`, 7/7 truth-table tests.
- (this session) **Goal B Step 1 (foundation) implemented** on branch
  `vibe/aot-4state-foundation-58bbe9`: `--aot-4state` flag + `Sv` struct emission.
  `emit_sv_struct` extracted from `codegen.rs` into new `aot/sv.rs` (codegen.rs was
  over the 600-line module ratchet; now 598). `emit_sv_methods` split into
  `emit_sv_known`/`emit_sv_and`/`emit_sv_or`/`emit_sv_not` to stay under the
  50-line function ratchet (standards-baseline counts clippy::too_many_lines per
  file; new files get no baseline allowance). All gates green: build, clippy
  `-D warnings`, fmt, standards ratchet, `aot_census` 6/6, `aot_proc` 1/1.
  **Next session: merge this PR, then Step 2 (signal storage `sig_x` array).**
- (this session) **PR #572 merged** (Goal B Step 1). **Goal B Step 2 implemented**
  on branch `vibe/aot-4state-sigstore-58bbe9`: `sig_x` X-mask array storage +
  init masks (see Phase 5.4 Step 2 above). Key findings this step:
  - Scalar `std_logic` without explicit init gets LRM default init 'U'
    (`init = Some(VU bits)`), NOT `None` — so the X mask must be derived from
    init bit states via `hdl_ir::value::is_known`, not from `init.is_some()`.
    `std_logic_vector` without init gets `init = None` (all bits X).
  - Memory init values cover the full flat width (elem width × depth), so
    `v.bits()` works uniformly; `sig_total_width` handles the None case.
  - Dynamic write-tracking deferred to Step 3: a `sig_x[sid] = 0` placeholder
    at NBA commit would be semantically wrong for part-select writes (lhs.rs
    supports Sel/Idx/Concat LHS), which merge with old bits that may be X.
  - Tests can inspect generated source via `--cache-dir <dir>` (cache keeps
    `<key>.rs`); temp-dir runs (`--no-cache`) delete the source.
  - rustfmt default `single_line_if_else_max_width=50` expands short one-line
    `if` gates — the standards ratchet (600 lines/module, 50 lines/function)
    is best satisfied by moving emission into feature modules, not by
    compressing call sites.
  All gates green: build, clippy `-D warnings`, fmt, standards ratchet,
  `aot_census` 7/7, all ~60 AOT suites, generated output byte-identical
  pre/post wait_edges refactor. **Next: Step 3 (AND/OR/NOT + write-tracking).**
- (this session) **PR #573 merged** (Goal B Step 2). **Goal B Step 3
  implemented** on branch `vibe/aot-4state-propagate-58bbe9`: sidecar
  X-mask machinery + bitwise fragment (see Phase 5.4 Step 3 above). Key
  findings this step:
  - Sidecar design: value code (`gen_expr`) deliberately untouched — the
    X mask never feeds values, so 4-state mode is value-identical to
    2-state by construction. This removed the val-corruption risk that
    forced the earlier "complete site sweep before any read" analysis;
    site coverage now only affects X-fidelity, not values.
  - Process-level reads of never-written signals compile under AOT
    today with no guard (verified empirically) — the never-written
    guards are function-frame (funcall/body.rs) and edge-specific only.
  - hdlsim's equality with metavalues is lenient (both simulators
    treated `"UUUU" = "0000"` as true in probes), so X-divergence is
    only observable through X-sensitive consumers ('image, edges,
    case?) — which is what Steps 4-5 convert.
  - Every `sig_nba` take() site must parallel-take `sig_nba_x`, and
    every staging site must stage (zero counts) — otherwise stale
    staged masks attach to later values.
  - Site-coverage sweep script (grep for write emissions without a
    sig_x companion in the following lines) caught one missed site:
    clockgen's `emit_clock_toggles` uses positional `{}` format.
  - 87-fixture 2-state vs 4-state output sweep: 0 differences.
  All gates green: build, clippy `-D warnings`, fmt, standards ratchet,
  `aot_census` 8/8, all ~63 AOT suites. **Next: Step 4 (lift
  never-written-slot guard for simple cases) or Step 5 (more fragment
  forms + sig_prev_x), per user priority.**
- (this session) **PR #575 merged** (docs: Step 4 soundness
  prerequisite). **User chose edge detection first. Step 4a implemented**
  on branch `vibe/aot-4state-step4-58bbe9`: x-aware edge detection (see
  Phase 5.4 Step 4a above). Key findings:
  - The AOT lowers `process(clk) if rising_edge(clk)` into RUN-LOOP
    edge activation (`edge_conds`), not expression-level `gen_edge` —
    both mechanisms exist and both got x-aware conditions.
  - Interpreter edge semantics (hdl-sim `eval_edge`): `cur == V1 &&
    prev == V0` exactly, bit 0 only, plus an epoch rule; `prev` inits
    as a clone of `vals` (metavalues included).
  - **Confirmed pre-existing 2-state divergence**: no-init clock counts
    2 edges in 2-state AOT vs 1 in the interpreter (spurious t=0 edge
    from zero-initialized prev). 4-state AOT now matches the
    interpreter. 2-state mode keeps the divergence (flag-gated fix;
    fixing 2-state would need written-ness tracking there too).
  - `sig_prev` is only updated for edge-detected signals in
    `emit_run_update_prev`, plus the 11 snapshot sites — all synced.
  All gates green: build, clippy `-D warnings`, fmt, standards ratchet,
  `aot_census` 9/9, all ~62 AOT suites, 3-way edge sweep 18/1/0,
  off-path generated code byte-identical. **Next: exact part-select X
  RMW merge (lifts the partially-written-edge guard), then Step 4b
  guard lifts behind x-aware consumers, or 'image/report.**
- (this session) **Class A 'image support in report/assert context**
  on branch `vibe/aot-image-report-58bbe9`. User directive: "select
  options which are largest advances into completing aot support in
  full." Census data showed 75/118 fallbacks are intentional `_fallback`
  fixtures; the 'image/report gap is the largest real-world advance
  (ubiquitous `report "count=" & integer'image(n)` testbench pattern).
  Key insight: in report context the 'image result is consumed
  immediately as a Rust String — no fixed-width Value needed — making
  this Class A (capability gap), not Class B. Changes:
  - NEW `aot/report.rs`: `hdl_image` runtime helper (mirrors
    interpreter's `format_image` for 2-state values: boolean 1-bit
    spells true/false, enum indices name literals, 1-bit spells
    std_logic char, signed sign-extends, default unsigned decimal);
    `report_message_code` builds Rust String expressions from
    literal/ToString/Concat trees; `message_supported` validates.
  - `check_syscall.rs`: report/assert message args validated by
    `message_supported` skip `check_narrow_expr` (which rejects
    multi-bit ToString via the restrictive `tostring::check`).
  - `expr.rs` `max_syscall_width`: report/assert message args skip the
    design-width scan (runtime Strings, not fixed-width values) — a
    136-bit literal & integer'image(n) concat no longer trips the
    128-bit limit. `expr_width` ToString default changed 64→8.
  - `stmt.rs`: `emit_assert_message` uses `report_message_code`.
  - `codegen.rs`/`factory.rs`: `uses_image` flag + helper wiring.
  Verified bit-identical vs interpreter: integer'image (signed/unsigned),
  boolean'image, std_logic'image (quote-wrapped), enum'image (literal
  names), string concatenation with 'image parts, long-literal concats.
  Pre-existing issues noted (not introduced by this change): `finish`
  implicit-return width fallback; assert message formatting lacks
  `[severity]` prefix and `at t=Nfs` timestamp vs interpreter.
  All gates green: build, clippy `-D warnings`, fmt, standards ratchet,
  `aot_census` 10/10, `aot_report` 15/15, 15 AOT suites pass.
- (this session, continued) **PR #578 merged** (constant abs folding:
  `const_abs::fold` now always treats operands as signed, matching the
  interpreter's `Value::abs` which reads two's complement regardless of
  declared type). **PR #579 merged** (`const_eval` own arms gained
  `Expr::Signed(inner) => const_eval(inner)` — the interpreter no-ops
  `Signed` for value evaluation; arithmetic trees still route through
  `eval()` which tracks signedness). Census: 341 → 344 compiled (74.3%
  → 74.9%). Remaining Class A gaps are deliberate limits (128-bit width
  cap, wide pow), intentional `_fallback` canaries, or complex features
  (variable slice report). Remaining Class B gaps (mixed-width bitwise
  ×7, zero replicate count ×4, matching metavalue ×5, signed shift
  amount ×2) need 4-state X-semantics work.
- (this session, continued) **PR #581 merged** (file:line prefix in
  report/assert messages, interpreter-matching assert formatting and
  hdl_time, variable slice report messages, flatten Spanned fix for
  Break/Continue). **PR #582 merged** (builtin syscalls — $random,
  $time, $clog2, $urandom_range — now work inside function bodies;
  RNG state changed to Cell<u64> so helpers take &self, matching the
  fn_depth call_guard pattern; funcall expr_ok accepts the four
  builtins that gen_builtin_call already emits). **PR #583 merged**
  (Goal B Step 4b: 4-state X-aware display — hdl_grouped_x/hdl_binary_x
  helpers render 'x' from the sidecar X mask; mixed-width bitwise guard
  lifted for 4-state mode with operand_x X-extension, sel_x part-select
  X masks, binop_x extracted arms; all 7 bitwise_widths fixtures compile
  bit-identical under --aot-4state). **PR #584 merged** (Goal B Step 4c:
  zero replicate count in 4-state mode — replicate_x returns {ty}::MAX
  for zero count, replicates inner X mask for non-zero; fixes
  replicate_zero_count, replicate_overflow_count, signed_zero_count).
  **PR #585 merged** (Goal B Step 4d: stream short top chunk in 4-state
  mode — hdl_stream uses div_ceil, new hdl_stream_x helper sets missing
  bits to 1 before chunk reversal; fixes aot_stream_short). Census
  (2-state default): 345/459 (75.2%). In --aot-4state mode, 11
  additional designs compile bit-identical: 7 mixed-width bitwise + 3
  zero replicate + 1 stream short. Known 4-state gap: comparison
  operators (===, !==, ==?, !=?) are not yet X-aware — they compare
  only the 2-state value, not the X mask. Remaining 2-state gaps:
  2 inexact replicate count (needs const folder mixed-width support),
  plus deliberate limits and intentional _fallback canaries.
- (this session, continued) **PR #587 merged** (Goal B Step 4e: X-aware
  strict comparison ===/!== — compares both value and X mask).
  **PR #588 merged** (Goal B Step 4f: X-aware propagating equality
  ==/!= — result is X when either operand has any X bit).
  **PR #589 merged** (Goal B Steps 4g+4h: X-aware matching equality
  ==?/!=? for literal choices and runtime operands; fixed pre-existing
  panic in fragment_x function-body context). **PR #590 merged**
  (Goal B Step 4i: X-aware propagating relational </<=/>/>=).
  **PR #591** (Goal B Step 4j: X-aware matching relational
  <?/<=?>/>=? — pending). The 4-state mode now handles all six
  comparison operator families with correct X semantics. Remaining:
  2 inexact replicate count (needs 4-state const folder), major Class A
  features (PCA, force/release, runtime bound attributes, edge on
  complex expressions), intentional _fallback canaries, deliberate
  limits.
- (this session, continued) **PR #594 merged** (PCA fixes in 4-state
  mode — 7 of 10 PCA fixtures compile: X-literal RHS, width-mismatch
  function args, externally-driven wire RHS, force/release on PCA
  targets; codegen fixes for X-mask write and write-condition
  comparison). **PR #595 merged** (runtime $readmemh/$readmemb support
  — new memfile_read_rt.rs with hdl_readmem runtime helper + embedded
  file contents; hdl_parse_mem_word matches interpreter's
  parse_int_literal semantics; sv.rs Expr::Idx arm in fragment_x for
  memory word X-mask reads; 23 fixtures compile bit-identical: 13
  2-state + 10 4-state). **PR #596** (4-state writememh with X-aware
  output + dynamic ranges — memfile_known guards lifted in 4-state;
  emit_writemem_word uses hdl_grouped_x/hdl_binary_x; X-valued range
  args treated as None; lhs.rs memory word writes update only written
  word's X bits; 12 fixtures compile bit-identical including output
  files). Memfile category: 35 of 37 fallback fixtures fixed (remaining:
  name_fallback non-literal filename, target_fallback non-signal target,
  read_observer_fallback sensitivity semantics).
- (this session, continued) **PR #597 merged** (docs update for
  #594-#596). **PR #598 merged** (display float X args + wide abs lhs —
  fmt.rs lifts known_call_free_arg guard for Float args in 4-state;
  display.rs display_float outputs "x" for X mask; 3 fixtures compile).
  **PR #599 merged** (signed shift amount resize — expr_gen.rs
  resize_shift_amount helper matches interpreter's eval_bin_signed;
  2 fixtures compile). **PR #600 merged** (delayed memory write with
  dynamic index — delayed.rs delayed_target_parts computes bit offsets
  for dynamic memory indices; 1 fixture compiles). **PR #601 merged**
  (display strength argument in 4-state — fmt.rs lifts guard for
  Sig/Call args; display.rs display_strength emits StX for X bits;
  1 fixture compiles). **PR #602 merged** (display string argument +
  case range metavalue choice in 4-state — display.rs zeroes X bits
  before hdl_string matching interpreter's string_of; casefold.rs
  plain_condition accepts metavalue literals using BinOp::EqStrict;
  sv.rs fragment_x gained Expr::Resize support; expr.rs gen_bin_signed
  comparisons route through gen_compare_x; sv_emit.rs extracted from
  sv.rs for line limit; 2 fixtures compile). **PR #603** (memfile
  dynamic filename — AOT emits no-op matching interpreter's silent
  ignore for non-literal filenames in readmem/writemem; 1 fixture
  compiles in both 2-state and 4-state). **PR #604** (edge on partial
  write in 4-state — guard lifted since runloop NBA commit path
  handles edge capture via emit_edge_capture_if; 2 fixtures compile).
- (this session, continued) **PR #606 merged** (memfile non-memory
  target — AOT creates empty file matching interpreter's
  write_mem_file behavior for non-memory signals; non_memory_target
  helper; 1 fixture compiles in both modes). **PR #607 merged**
  (matching case non-literal choices in 4-state — casefold.rs
  wildcard_condition generates EqStrict for non-literal choices since
  the lowerer passes them through unchanged without VDASH conversion;
  width-mismatch early return skipped in 4-state; 1 fixture compiles).
  **PR #608 merged** (pass-through function X-propagation — new
  sv_call.rs detects functions whose body is a single assignment of a
  formal to the return slot; output X = argument X; fragment_x gained
  Expr::Call arm; 1 fixture compiles). **PR #609 merged** (extended
  function X-propagation — sv_call.rs now supports constant returns,
  unary BNot, and bitwise BAnd/BOr/BXor on formals/literals;
  display.rs display_x_mask Call arm uses exact propagation with
  OR-of-args fallback; new aot_funcall_x test suite with simple_ops.v
  fixture covering all six patterns bit-identical to interpreter).
  4-state sweep: 39 of 90 census fallbacks now compile (up from 30 at
  session start). Remaining 28 are all hard architectural limits.
- (this session, continued) **PR #610 merged** (docs update for
  #606-#609). **PR #611 merged** (bit-precise multi-driver check for
  delayed assignments — new driven_bits.rs module collects
  (SigId, lsb, width) ranges from assignment targets, handling constant
  Sel/Idx expressions with whole-signal fallback for dynamic selects;
  processes driving disjoint bit ranges no longer trigger the
  multi-driven fallback; 1 fixture compiles). **PR #612 merged**
  ('left'/'right' signal attributes + relaxed bound checks — attrs.rs
  vector_attr gains 'left'/'right'; vector_bound matches interpreter's
  width-based model: 'high'/'left' = width-1, 'low'/'right' = 0;
  removes dims.len()==1 and low==0 requirements; 2 fixtures compile).
  **PR #613** (wide literal display arguments — fmt.rs literal_fits_u128
  helper allows literal display args with width > 128 when upper bits
  are all zero; display.rs hdl_grouped/hdl_grouped_x/hdl_binary/
  hdl_binary_x gain index < 128 guards preventing u128 shift overflow;
  1 fixture compiles bit-identical in both 2-state and 4-state modes).
- (this session, continued) **PR #614 merged** (docs update for
  #610-#613). **PR #615 merged** (complex edge operands in 4-state —
  non-Sig rising/falling operands emit the interpreter's X result;
  2-state and Prev retain their strict guards). **PR #616 merged**
  (edge detection on flat memories — the storage guard now rejects only
  wide storage; 1 fixture compiles bit-identical in both modes).
  **PR #617 merged** (delayed writes on explicitly sensitive flat
  memories — 3 fixtures compile in both modes; Sens::All retains its
  fallback after differential probing). **PR #618 merged** (readmem
  observer wakeups — runtime reads snapshot sig_prev for explicit
  sensitivity lists and event waits; 1 fixture compiles in both modes,
  while edge-history expressions retain their guard). **PR #619 merged**
  (4-state AOT transcript coverage for all 7 mixed-width bitwise
  fixtures). **PR #620 merged** (Verilog real function calls — explicit
  real return/formal/local metadata enables the existing real runtime;
  display float calls mirror the interpreter's raw-bit formatting; the
  original fixture plus a new real-local fixture compile in both modes).
  **PR #621 merged** (constant out-of-bounds delayed memory writes are
  rejected in 4-state instead of diverging; dynamic in-bounds indices
  still execute through AOT).
  Final census: **380/458 designs compile in 2-state mode (83.0%)**, with
  78 fallbacks. The final 4-state sweep compiles **52 of those 78**
  bit-identically, leaves **26** unsupported, and finds **no transcript
  mismatches**. Remaining gaps are widths above 128 bits, dynamic-length
  strings and real'image, partial-target/cyclic PCA, uplevel writes and
  dynamic locals, truly multi-driven transport, sensitivity-all waits,
  and deliberate constant-pow/out-of-bounds storage limits.
- (this session, continued) **PR #622 merged** (docs update for
  #614-#621). **PR #623 merged** (sensitivity-all wait-until — removed
  the process-level `Sens::All` guard and promoted `wait_sens_all`).
  **PR #624 merged** (dynamic image/string equality and `real'image`
  formatting — exact 4-state X handling, five original tostring fixtures
  promoted, and X/Z vector coverage added). **PR #625 merged** (exact
  constant-pow folding through 128 bits — four wide fixtures promoted
  and the `1u128 << 128` overflow in `sv.rs::x_extend_mask` fixed).
  **PR #626 merged** (new `blockconst.rs` propagates process-local
  blocking constants into replicate counts; the final register-read pow
  fixture promoted). **PR #627 merged** (bit-select PCA now matches the
  interpreter's immediate write, non-fatal simple-variable diagnostic,
  lack of registered PCA state, and no-op `deassign`).
- (this session, continued) **PR #628 merged** (net partial-driver PCA
  overlays — constant part-select drivers track only their driven slice,
  and per-assign validity bits ensure the first computed value is never
  suppressed). **PR #629 merged** (dependent PCA RHS and narrower
  formals — continuous-driver and call-width fixtures promoted, plus a
  new acyclic PCA-on-PCA chain fixture). **PR #630 merged** (nested
  function-call X propagation — 4-state PCA calls now require supported
  bodies, and exact value/X masks recurse through single-return call
  chains with formal-width truncation and recursion protection; the new
  nested fixture intentionally retains its 2-state fallback).
  **PR #631 merged** (read-only real uplevel reads — enclosing-signal
  type metadata drives f64 decoding, and exact explicit-input snapshots
  prevent hidden uplevel self-reads from retriggering continuous assigns;
  `aot_fallback_loc` promoted in both modes).
  Final census: **397/461 designs compile in 2-state mode (86.1%)**, with
  64 fallbacks. The final 4-state sweep compiles **52 of those 64**
  bit-identically, leaves **12** unsupported, and finds **no transcript
  mismatches**. Remaining hard gaps are widths above 128 bits, uplevel
  writes and dynamic locals, cyclic PCA, truly multi-driven transport,
  and interpreter-compatible out-of-bounds memory growth. Every code PR
  in this range passed the full local suite (380 suite results) and all
  seven CI checks before merge.
- (this session, continued) **PR #632 merged** (docs update for
  #622-#631). **PR #633 merged** (identity-only PCA dependency cycles —
  `aot_pca_feedback_fallback` promoted while non-identity cycles retain
  their guard). **PR #634 merged** (function write uplevel — all shadows
  are seeded at call time and written shadows remain frame-local, with no
  flat write-back; integer, real, nested-call, frame-isolation, and
  partial-write fixtures pass bit-identical transcripts in both modes.
  Also fixed zero-argument call separators and immediate selective
  function-slot writes).
  Final census: **402/464 designs compile in 2-state mode (86.6%)**, with
  62 fallbacks and 30 distinct reasons. The final 4-state sweep compiles
  **52 of those 62** bit-identically, leaves **10** unsupported, and finds
  **no transcript mismatches**. Remaining hard gaps are widths above 128
  bits, dynamic locals, truly multi-driven transport, and
  interpreter-compatible out-of-bounds memory growth. PR #634 passed the
  full local suite (380 suite results) and all seven CI checks before
  merge.
- (this session, continued) **PR #635 merged** (docs update for
  #632-#634). **PR #636 merged** (constant delayed memory growth — a
  conservative `memgrow` rewrite reserves one additional packed word for
  known constant out-of-range writes when all observations are element-only;
  `aot_delayed_mem_oob_fallback` promoted in both modes with original-word
  checks before and after growth).
  Final census: **403/464 designs compile in 2-state mode (86.9%)**, with
  61 fallbacks and 30 distinct reasons. The final 4-state sweep compiles
  **52 of those 61** bit-identically, leaves **9** unsupported, and finds
  **no transcript mismatches**. Remaining hard gaps are widths above 128
  bits, dynamic locals, and truly multi-driven transport. PR #636 passed
  the full local suite (380 suite results) and all seven CI checks before
  merge.
- (this session, continued) **PR #637 merged** (docs update for
  #635-#636). **PR #638 merged** (resolved delayed drivers — a narrow
  `delayed_multi` proof matches the interpreter's latest-procedural-driver
  behavior for known whole-signal writes at distinct positive times;
  `aot_transport_multi_fallback` promoted with transition assertions in
  both modes).
  Final census: **404/464 designs compile in 2-state mode (87.1%)**, with
  60 fallbacks and 29 distinct reasons. The final 4-state sweep compiles
  **52 of those 60** bit-identically, leaves **8** unsupported, and finds
  **no transcript mismatches**. Remaining hard gaps are widths above 128
  bits and dynamic locals. PR #638 passed the full local suite (380 suite
  results) and all seven CI checks before merge.
- (this session, continued) **PR #639 merged** (docs update for
  #635-#638). **PR #640 merged** (dynamic-local growth — a conservative
  `dynlocal_growth` proof admits one dynamic local with literal call
  widths, known-bit replicate initialization, and constant indexed
  accesses; per-bit initialization and explicit growth writes match the
  interpreter's call-local width folding and X-filled slot growth, while
  differing widths, dynamic bounds, and unwritten reads retain fallback;
  `aot_dyn_local_mismatch` promoted in both modes). **PR #641 merged**
  (proven-known whole-vector wide assignments — chunked wide NBA staging,
  exact equal-width continuous copies, and uniform known-bit replication
  including the lowerer's expanded one-bit concat form; mixed, partial,
  delayed, unknown, and unequal-width operations retain fallback, and
  `aot_wide_cont_assign_fallback` promoted with identical transcripts in
  both modes).
  Final census: **406/464 designs compile in 2-state mode (87.5%)**, with
  58 fallbacks and 27 distinct reasons. The final 4-state sweep compiles
  **52 of those 58** bit-identically, leaves **6** unsupported, and finds
  **no transcript mismatches**. All six remaining hard sweep fallbacks
  are width-related: delayed wide storage, wide sensitivity history, and
  four expressions whose lowered intermediates exceed 128 bits. PRs #640
  and #641 each passed the full local suite (380 suite results) and all
  seven CI checks before merge.
- (this session, continued) **PR #642 merged** (docs update for
  #639-#641). **PR #643 merged** (aligned wide concat exponentiation by
  one — `pow_one.rs` rewrites proven shapes to exact low target-width
  bits; `pow_too_wide` promoted in both modes). **PR #644 merged** (wide
  constant logical shifts — exact target-bit selects in `wide_shift.rs`
  and concat X masks in `sv_concat.rs`; two-state requires straight-line
  known sources while 4-state preserves per-bit X, and
  `too_wide_logical_shift` promoted). **PR #645 merged** (wide rotate —
  `rotate_wide.rs` implements the kernel's proven-known low-64 rotate and
  zero-extension semantics rather than a textbook full-width rotate;
  `too_wide_rotate_vhd` promoted). **PR #646 merged** (tracked wide
  arithmetic shifts — arithmetic sign fill and constant amounts tracked
  across isolated delays, with partial writes and non-isolated delays
  retaining fallback; `too_wide_arithmetic_shift` promoted).
  **PR #647 merged** (wide edge events — chunked previous-value history
  for `Any` sensitivity and bit-zero/epoch history for `Rising`,
  `Falling`, and `'event`, admitted only for proven-known whole-vector
  NBAs; `aot_edge_wide_fallback` promoted with sensitivity-only, rising,
  and falling coverage). **PR #648 merged** (delayed wide writes — a
  `Copy` `AssignWide` event commits exact-width known literals through
  chunked `wide_write`, admitted for one constant future `transport`
  write in a single initial process with no other writers and a strictly
  later delay barrier; `aot_delayed_wide_fallback` promoted and a 66-bit
  offset slice fixture covers three storage chunks).
  Final census: **413/465 designs compile in 2-state mode (88.8%)**, with
  52 fallbacks and 24 distinct reasons. The final 4-state sweep compiles
  **all 52 of those 52** bit-identically, leaves **0** unsupported, and
  finds **no transcript mismatches**. The default 2-state fallbacks remain
  under active elimination; the zero-remaining result applies to the
  explicit `--aot-4state` sweep. PRs #643-#648 each passed the full local
  suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #649 merged** (proven wide-abs LHS
  indices — `wide_lhs_const.rs` folds only exact-width known constants in
  straight-line code and mirrors the interpreter's non-standard low-64
  `Value::abs`; signed resize, high-bit, and out-of-range assertions pass
  while dynamic and width-mismatched forms retain fallback). **PR #650
  merged** (documentation through #648). **PR #651 merged** (signed
  mixed-width bitwise constants — `eval_mixed_bitwise` sign/zero-extends
  each operand according to its own signedness before AND/OR/XOR;
  unsigned mixed-width forms retain fallback). **PR #652 merged**
  (delayed-memory constant indices — `delayed_const.rs` propagates
  exact-width process-local constants through straight-line blocking
  assignments; declaration initializers are excluded from restartable
  sensitive processes, and a two-activation regression retains fallback).
  **PR #653 merged** (proven memfile range expressions — nested addition
  and transparent signed wrappers reuse the existing single-driver and
  blocking-assignment proof for every signal in the expression; the
  promoted fixture checks its exact output image in both modes).
  **PR #654 merged** (PCA net force overlays — only whole-signal,
  constant-literal PCA overlays in one initial process, ordered before
  the first force/release on a straight-line path, are admitted; dynamic,
  partial, cross-process, control-flow, and after-force forms retain
  fallback). **PR #655 merged** (complex edge conditions — direct `if`
  conditions on pure bitwise non-signal edge operands match the
  interpreter's X-to-false `truthy` behavior without a Boolean-algebra
  rewrite; AND/OR/XOR and rising/falling coverage is bit-identical).
  Final census on `main` through #655: **419/466 designs compile in
  2-state mode (89.9%)**, with 47 fallbacks and 21 distinct reasons. The
  4-state sweep compiles **all 47 of those 47** bit-identically, leaves
  **0** unsupported, and finds **no transcript mismatches**. Code PRs
  #649 and #651-#655 each passed the full local suite (380 suite results)
  and all seven CI checks before merge.
- (this session, continued) **PR #656 merged** (X-aware `if` conditions —
  4-state emission requires a zero X mask and a nonzero value, matching
  the interpreter's `truthy`; default emission is unchanged, and a negated
  complex-edge regression retains default fallback while executing through
  4-state AOT with exact transcript assertions). **PR #657 merged**
  (documentation through #655). **PR #658 merged** (constant memfile range
  conditions — a known literal or immutable known scalar initializer can
  select an `if` branch only when ordinary, continuous, force/release, and
  function-uplevel writers are absent; false, unknown, multidriver, and
  bit-select-force probes retain fallback). **PR #659 merged** (delayed
  known NBA memfile ranges — current knownness is tracked separately from
  known-pending-NBA knownness and promoted only across a strictly positive
  delay; immediate/zero-delay uses still require a known current value,
  and initialized fixtures distinguish old from updated values).
  Final census on `main` through #659: **421/467 designs compile in
  2-state mode (90.1%)**, with 46 fallbacks and 22 distinct reasons. The
  4-state sweep compiles **all 46 of those 46** bit-identically, leaves
  **0** unsupported, and finds **no transcript mismatches**. Code PRs
  #656, #658, and #659 each passed the full local suite (380 suite results)
  and all seven CI checks before merge.
- (this session, continued) **PR #660 merged** (dominant-write multidriver
  memfile ranges — every range-using process must have a straight-line,
  whole-signal blocking literal write dominating each writemem use; process
  atomicity is relied on only without suspension, while delays, control
  flow, NBAs, nonliteral writes, and undominated cross-process readers
  retain fallback). **PR #661 merged** (documentation through #659).
  **PR #662 merged** (negated complex edge conditions — default direct `if`
  emission returns false only for a Not/BNot chain around a pure bitwise
  non-signal edge, matching the interpreter's X-to-false `truthy`; the
  original expression remains available for sensitivity/history collection,
  and call operands and non-`if` contexts retain fallback).
  Final census on `main` through #662: **423/467 designs compile in
  2-state mode (90.6%)**, with 44 fallbacks and 21 distinct reasons. The
  4-state sweep compiles **all 44 of those 44** bit-identically, leaves
  **0** unsupported, and finds **no transcript mismatches**. Code PRs #660
  and #662 each passed the full local suite (380 suite results) and all
  seven CI checks before merge.
- (this session, continued) **PR #663 merged** (proven in-bounds delayed
  memory indices — `delayed_index.rs` over-approximates exact-width
  process-variable values from known initializers and literal blocking
  assignments, requires a single writer, rejects unsupported write paths,
  and admits only subtract-zero identity chains whose values all fit the
  memory depth; the restart fixture proves retained state and scheduling-
  time index capture in both modes). **PR #664 merged** (documentation
  through #662).
  Final census on `main` through #663: **424/467 designs compile in
  2-state mode (90.8%)**, with 43 fallbacks and 20 distinct reasons. The
  4-state sweep compiles **all 43 of those 43** bit-identically, leaves
  **0** unsupported, and finds **no transcript mismatches**. PR #663 passed
  the full local suite (380 suite results) and all seven CI checks before
  merge.
- (this session, continued) **PR #665 merged** (proven initial-order
  memfile ranges — a restricted cross-process proof admits only
  empty-sensitivity initial processes with no continuous assigns, NBAs,
  delays, waits, or control flow, combining source-order knownness with
  the existing single-driver proof; `aot_memfile_range_cross_fallback`
  was promoted with exact image checks). **PR #666 merged** (documentation
  through #663). **PR #667 merged** (volatile PCA correctness — direct
  `$random` and `$urandom_range` RHS forms retain explicit fallback in
  both modes rather than drawing repeatedly inside generated fixpoint
  conditions; value observations now compare complete transcripts).
  **PR #668 merged** (AOT seed propagation — `run --seed` reaches the
  generated RNG initializer, zero retains the default sequence, and
  seeds 0, 1, 2, 3, and 42 match the interpreter in both modes and across
  seed-specific cache entries). **PR #669 merged** (recursive PCA callee
  purity — RNG calls, global writes, waits, unknown calls, and impure
  nested callees are rejected while pure recursion and existing pure
  builtins remain supported; a two-level random call chain regresses the
  former transcript mismatch). **PR #670 merged** (AOT max-time support —
  event-driven and clock-driven loops execute only events at or before
  the horizon, preserve exact-boundary `$finish`, roll back over-horizon
  clock edges, and report `INCOMPLETE` only with exit code zero; horizon-
  specific cache coverage and a new clock fixture were added).
  Final rebuilt census on `main` through #670: **426/468 designs compile
  in 2-state mode (91.0%)**, with 42 fallbacks and 20 distinct reasons.
  The 4-state sweep compiles **41 of those 42** bit-identically, leaves
  **1** unsupported (`aot_pca_call_arg_fallback`, the intentional volatile
  PCA scheduling guard), and finds **no transcript mismatches**. Code PRs
  #665 and #667-#670 each passed the full local suite (380 suite results)
  and all seven CI checks before merge.
- (this session, continued) **PR #671 merged** (documentation through
  #670). **PR #672 merged** (restricted direct volatile PCA — one initial
  process with straight-line, whole-signal direct `$random`, `$urandom`,
  and valid known-literal `$urandom_range` assignments; complete outer
  fixpoint replay and the 10,000-evaluation guard match the interpreter,
  with one RNG draw per evaluation and exact combined loop diagnostics.
  Nested calls, mixed targets, control flow, multiple processes,
  continuous assigns, and invalid ranges retain explicit fallback).
  Final rebuilt census on `main` through #672: **428/471 designs compile
  in 2-state mode (90.9%)**, with 43 fallbacks and 20 distinct reasons.
  The 4-state sweep compiles **41 of those 43** bit-identically, leaves
  **2** unsupported (`aot_pca_call_arg_fallback` and
  `aot_pca_direct_random_invalid_range`), and finds **no transcript
  mismatches**. PR #672 passed the full local suite (380 suite results)
  and all seven CI checks before merge.
- (this session, continued) **PR #673 merged** (documentation through
  #672). **PR #674 merged** (known mixed-width literal folding — unsigned
  direct known-literal AND/OR/XOR expressions are evaluated through the
  interpreter's `Value::binop` and rewritten only for a fully known result;
  `bitwise_or_mixed` was promoted with literal AND and nested coverage).
  **PR #675 merged** (inverted bitwise X propagation — NAND/NOR/XNOR reuse
  the exact AND/OR/XOR sidecar masks because inversion preserves unknown
  bits; Verilog and VHDL regressions cover known and X-result forms while
  default 2-state guards remain unchanged). The new VHDL inverted control
  intentionally adds one default fallback but compiles bit-identically in
  4-state mode. Final rebuilt census on `main` through #675: **429/472
  designs compile in 2-state mode (90.9%)**, with 43 fallbacks and 20
  distinct reasons. The 4-state sweep compiles **41 of those 43**
  bit-identically, leaves **2** unsupported (`aot_pca_call_arg_fallback`
  and `aot_pca_direct_random_invalid_range`), and finds **no transcript
  mismatches**. Code PRs #674 and #675 each passed the full local suite
  (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #676 merged** (documentation through
  #675). **PR #677 merged** (proven signal-constant mixed-width folding —
  one empty-sensitivity initial process with no continuous assigns,
  straight-line whole-signal blocking writes, and call-free statements
  permits substitution only for non-input/inout, non-resolved, non-memory
  wire/reg/output signals; the exact `Value::binop` result must still be
  fully known). `bitwise_and_narrow_lit` was promoted, while multi-process,
  continuous-assign, control-flow, NBA, delay, force/release, partial-write,
  and X-result probes retain fallback. Final rebuilt census on `main`
  through #677: **430/472 designs compile in 2-state mode (91.1%)**, with
  42 fallbacks and 20 distinct reasons. The 4-state sweep compiles **40 of
  those 42** bit-identically, leaves **2** unsupported
  (`aot_pca_call_arg_fallback` and `aot_pca_direct_random_invalid_range`),
  and finds **no transcript mismatches**. PR #677 passed the full local
  suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #678 merged** (documentation through
  #677). **PR #679 merged** (exact guarded shift constants — default-mode
  shapes rejected by the signed-amount guard fold only when the existing
  constant evaluator proves the complete result; dynamic, X, and over-64
  forms retain fallback). Folded results preserve `Expr::Signed` for parent
  extension semantics, covered by a nested regression. The huge and
  negative constant fixtures were promoted, and a seeded dynamic signed-
  amount control retains the default guard. Final rebuilt census on `main`
  through #679: **432/473 designs compile in 2-state mode (91.3%)**, with
  41 fallbacks and 20 distinct reasons. The 4-state sweep compiles **39 of
  those 41** bit-identically, leaves **2** unsupported
  (`aot_pca_call_arg_fallback` and `aot_pca_direct_random_invalid_range`),
  and finds **no transcript mismatches**. PR #679 passed the full local
  suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #680 merged** (documentation through
  #679). **PR #681 merged** (invalid direct volatile ranges — known
  literal `$urandom_range` bounds with `hi < lo` execute only in 4-state
  AOT, producing an all-X target mask during both registration and
  fixpoint evaluation without consuming an RNG draw; default 2-state,
  nonliteral, and unknown bounds retain fallback). The expanded fixture
  covers 32-bit and 65-bit targets, a same-active-block display, and a
  following valid range. **PR #682 merged** (nested volatile PCA —
  supported single-return zero-argument call chains and one-argument
  identity wrappers around known RNG results, with exact arity and no
  hidden, dynamic, or uplevel slots, shapes, or cyclic body chain).
  Complete fixpoint replay preserves one RNG draw per evaluation;
  `aot_pca_call_arg_fallback` was promoted in both modes with
  same-active-block and following-RNG transcript checks, while invalid
  ranges, multiple draws, extra statements, local state, and
  non-pass-through bodies retain fallback. Final rebuilt census on
  `main` through #682: **433/473 designs compile in 2-state mode
  (91.5%)**, with 40 fallbacks and 20 distinct reasons. The 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0**
  unsupported, and finds **no transcript mismatches**. Code PRs #681
  and #682 each passed the full local suite (380 suite results) and all
  seven CI checks before merge.
- (this session, continued) **PR #684 merged** (inverted volatile PCA
  wrappers — the proven single-return recognizer now looks through
  bitwise-NOT nodes for both call arguments and zero-argument callee
  chains). The expanded `aot_pca_call_arg_fallback` fixture checks
  same-active-block values and following-RNG positions in both modes,
  preserving exactly one draw per evaluation; arithmetic negation,
  binary operations, invalid ranges, multiple draws, extra statements,
  and top-level inversion retain fallback. The census remains
  **433/473 designs compiled in 2-state mode (91.5%)**, with 40
  fallbacks and 20 distinct reasons because this expands an
  already-promoted fixture. The rebuilt-`main` 4-state sweep compiles
  **all 40 of those 40** bit-identically, leaves **0** unsupported, and
  finds **no transcript mismatches**. PR #684 passed the full local
  suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #686 merged** (equal-width XOR
  volatile PCA wrappers — single-return functions may XOR the proven
  volatile value with a known literal on either side only when both
  operand widths match in the function frame). One-argument wrappers
  and zero-argument callee chains use the existing registration path;
  same-active-block and following-RNG transcripts prove that it does
  not redraw the RNG. Mixed widths, unknown literals, two volatile
  sides, other binary operators, and invalid ranges retain fallback.
  The census remains **433/473 designs compiled in 2-state mode
  (91.5%)**, with 40 fallbacks and 20 distinct reasons. The rebuilt-
  `main` 4-state sweep compiles **all 40 of those 40** bit-identically,
  leaves **0** unsupported, and finds **no transcript mismatches**.
  PR #686 passed the full local suite (380 suite results) and all seven
  CI checks before merge.
- (this session, continued) **PR #688 merged** (bitwise volatile PCA
  wrappers — the equal-width known-literal proof now covers AND, OR,
  and XNOR in addition to XOR; explicit NOT nodes cover NAND/NOR forms
  without admitting unobserved opcodes). The new
  `aot_pca_bitwise_wrapper` fixture checks one-argument and
  zero-argument callee forms, same-active-block values, and following-
  RNG positions in both modes. Mixed widths, unknown literals,
  multiple volatile sides, arithmetic operators, invalid ranges, and
  top-level expressions retain fallback. Final rebuilt census on
  `main` through #688: **434/474 designs compile in 2-state mode
  (91.6%)**, with 40 fallbacks and 20 distinct reasons. The 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0**
  unsupported, and finds **no transcript mismatches**. PR #688 passed
  the full local suite (380 suite results) and all seven CI checks
  before merge.
- (this session, continued) **PR #690 merged** (arithmetic-negation
  volatile PCA wrappers — `UnOp::Neg` reuses the proven single-return
  volatile recognizer alongside bitwise NOT). The existing wrapper
  fixture now covers one-argument and zero-argument negation with
  same-active-block and following-RNG checks in both modes; nested and
  composed negation also match the interpreter. Addition, unary plus,
  top-level negation, and invalid ranges retain fallback. The census
  remains **434/474 designs compiled in 2-state mode (91.6%)**, with
  40 fallbacks and 20 distinct reasons. The rebuilt-`main` 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0**
  unsupported, and finds **no transcript mismatches**. PR #690 passed
  the full local suite (380 suite results) and all seven CI checks
  before merge.
- (this session, continued) **PR #692 merged** (volatile PCA expression
  trees — the shared proof now covers top-level and call-argument NOT,
  negation, and equal-width AND/OR/XOR/XNOR forms). Each binary form
  requires exactly one proven volatile side and a known literal on the
  other, with widths computed in the active function frame. The wrapper
  fixture adds direct unary, direct binary, and call-argument cases
  with same-active-block and following-RNG checks. Addition, unary
  plus, mixed widths, two RNG sides, unknown literals, and invalid
  ranges retain fallback. The census remains **434/474 designs compiled
  in 2-state mode (91.6%)**, with 40 fallbacks and 20 distinct reasons.
  The rebuilt-`main` 4-state sweep compiles **all 40 of those 40**
  bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**. PR #692 passed the full local suite (380 suite results)
  and all seven CI checks before merge.
- (this session, continued) **PR #694 merged** (nested invalid RNG
  ranges — 4-state AOT now admits invalid literal ranges through
  identity/call chains and bitwise NOT, applying the recursive proof to
  registration and fixpoint X masks). Binary and arithmetic-negation
  forms remain outside the all-X proof, and default 2-state retains
  fallback. The invalid-range fixture now checks active and settled
  identity, inversion, narrow and 65-bit chains, and callee NOT, plus
  the following RNG value. The census remains **434/474 designs compiled
  in 2-state mode (91.6%)**, with 40 fallbacks and 20 distinct reasons.
  The rebuilt-`main` 4-state sweep compiles **all 40 of those 40**
  bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**. PR #694 passed the full local suite (380 suite results)
  and all seven CI checks before merge.
- (this session, continued) **PR #696 merged** (equal-width volatile PCA
  addition and subtraction — the shared proof now covers direct and
  function-return `Add`/`Sub` trees with exactly one proven known
  volatile side and a known literal on the other). Generated arithmetic
  receivers are parenthesized so casts and nested RNG expressions compile.
  The wrapper fixture checks one-argument, zero-argument callee, and
  direct top-level forms with active values, settled values, and following
  RNG positions in both modes. Multiplication, division, mixed widths,
  two volatile sides, and invalid-range arithmetic retain fallback. The
  census remains **434/474 designs compiled in 2-state mode (91.6%)**,
  with 40 fallbacks and 20 distinct reasons. The rebuilt-`main` 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0**
  unsupported, and finds **no transcript mismatches**. PR #696 passed the
  full local suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #698 merged** (unary-plus volatile PCA
  wrappers — `UnOp::Pos` now reuses the proven known-volatile expression
  and single-return recognizers alongside bitwise NOT and negation). The
  wrapper fixture covers one-argument, zero-argument callee, and direct
  top-level forms with active values, settled values, and following-RNG
  checks in both modes. Other unary operators and direct or argument
  invalid-range forms retain fallback. The census remains **434/474
  designs compiled in 2-state mode (91.6%)**, with 40 fallbacks and 20
  distinct reasons. The rebuilt-`main` 4-state sweep compiles **all 40 of
  those 40** bit-identically, leaves **0** unsupported, and finds **no
  transcript mismatches**. PR #698 passed the full local suite (380 suite
  results) and all seven CI checks before merge.
- (this session, continued) **PR #700 merged** (equal-width volatile PCA
  multiplication — the shared binary proof now admits `Mul` while still
  requiring exactly one proven volatile side and a known literal on the
  other). Argument, zero-argument callee, and direct top-level fixtures
  use a non-identity multiplier and check active values, settled values,
  truncation, and following-RNG positions in both modes. Signed and
  zero-literal transcript probes also match; division, remainder, mixed
  widths, two volatile sides, and invalid-range products retain fallback.
  The census remains **434/474 designs compiled in 2-state mode (91.6%)**,
  with 40 fallbacks and 20 distinct reasons. The rebuilt-`main` 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0**
  unsupported, and finds **no transcript mismatches**. PR #700 passed the
  full local suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #702 merged** (proven volatile PCA
  division and modulo — equal-width `Div`/`Mod` trees now require a known
  nonzero literal divisor on the right and one proven volatile side).
  Transcript probes exposed that wider function actuals retain their full
  width in the interpreter but are masked by AOT, so one-argument wrappers
  are admitted only at exact actual/formal widths; wider-actual forms stay
  fallback. Exact-width argument, zero-argument callee, and direct forms
  match in both modes, including signed probes and following-RNG checks.
  Literal-left divisors, zero divisors, mixed widths, two volatile sides,
  invalid ranges, and `Rem` retain fallback. The census remains **434/474
  designs compiled in 2-state mode (91.6%)**, with 40 fallbacks and 20
  distinct reasons. The rebuilt-`main` 4-state sweep compiles **all 40 of
  those 40** bit-identically, leaves **0** unsupported, and finds **no
  transcript mismatches**. PR #702 passed the full local suite (380 suite
  results) and all seven CI checks before merge.
- (this session, continued) **PR #704 merged** (proven constant volatile
  PCA shifts — equal-width `Shl`/`Shr` trees now accept one proven
  volatile left side and a known literal amount on the right). One-argument
  wrappers retain the exact actual/formal-width guard. Exact-width argument,
  zero-argument callee, and direct forms match in both modes, including zero
  shift, huge right shift, and following-RNG checks. Wide actuals, literal-left
  forms, mixed widths, volatile amounts, invalid ranges, and explicit `$signed`
  wrappers retain fallback; arithmetic shifts, rotates, and two-volatile-side
  expressions remain outside the proof. The census remains **434/474 designs
  compiled in 2-state mode (91.6%)**, with 40 fallbacks and 20 distinct reasons.
  The rebuilt-`main` 4-state sweep compiles **all 40 of those 40** bit-identically,
  leaves **0** unsupported, and finds **no transcript mismatches**. PR #704 passed
  the full local suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #706 merged** (two-sided volatile PCA
  expressions — equal-width bitwise AND/OR/XOR/XNOR and add/sub/mul trees now
  accept two proven volatile sides). Recursive top-level trees and zero-argument
  callees with two direct call operands preserve left-to-right RNG draws through
  registration and fixpoint replay. All seven allowed top-level operators and
  permanent XOR/add/multiply callee cases match active, settled, and following-RNG
  transcripts in both modes. Volatile divisors and shift amounts, invalid-range
  operands, one-argument mixed-draw wrappers, and nested zero-argument callee trees
  retain fallback. The census remains **434/474 designs compiled in 2-state mode
  (91.6%)**, with 40 fallbacks and 20 distinct reasons. The rebuilt-`main` 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0** unsupported,
  and finds **no transcript mismatches**. PR #706 passed the full local suite (380
  suite results) and all seven CI checks before merge.
- (this session, continued) **PR #708 merged** (nested volatile PCA callee trees —
  otherwise-unmatched zero-argument callee binary returns now delegate to the
  recursive volatile-expression proof). Nested top-level and callee XOR/add/shift
  cases match active, settled, and following-RNG transcripts in both modes,
  including three-draw expressions. One-argument mixed-draw wrappers and volatile
  divisors retain fallback. The explicit transcript label list was compacted without
  dropping any existing label, keeping the test below the module-line ratchet. The
  census remains **434/474 designs compiled in 2-state mode (91.6%)**, with 40
  fallbacks and 20 distinct reasons. The rebuilt-`main` 4-state sweep compiles **all
  40 of those 40** bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**. PR #708 passed the full local suite (380 suite results) and all seven
  CI checks before merge.
- (this session, continued) **PR #710 merged** (mixed-draw volatile PCA wrappers —
  direct one-argument wrappers now combine a proven volatile actual with a
  zero-argument volatile callee for total equal-width bitwise/add/sub/mul operations).
  Exact actual/formal widths are required. Forward and reverse add/subtract cases,
  plus manual multiply/XOR probes, match active, settled, noncommutative, and
  following-RNG transcripts in both modes. Wide or invalid actuals, volatile divisors
  and shift amounts, nested one-argument trees, and multi-argument wrappers retain
  fallback. The arity-one proof was extracted into a focused helper and redundant
  arity-zero arms were removed, restoring module-line headroom. The census remains
  **434/474 designs compiled in 2-state mode (91.6%)**, with 40 fallbacks and 20
  distinct reasons. The rebuilt-`main` 4-state sweep compiles **all 40 of those 40**
  bit-identically, leaves **0** unsupported, and finds **no transcript mismatches**.
  PR #710 passed the full local suite (380 suite results) and all seven CI checks
  before merge.
- (this session, continued) **PR #712 merged** (multi-argument volatile PCA wrappers —
  the argument proofs moved into `direct/args.rs`, which now also admits direct
  two-formal binary trees using both slots in either order). Total equal-width
  bitwise/add/sub/mul operators, exact widths, and proven actuals are required for
  every argument. Forward/reverse subtraction and manual XOR/multiply probes match
  active, settled, noncommutative, and following-RNG transcripts in both modes.
  Unused or same-slot actuals, wide or invalid actuals, volatile divisors and shift
  amounts, nested trees, and higher arities retain fallback. The census remains
  **434/474 designs compiled in 2-state mode (91.6%)**, with 40 fallbacks and 20
  distinct reasons. The rebuilt-`main` 4-state sweep compiles **all 40 of those 40**
  bit-identically, leaves **0** unsupported, and finds **no transcript mismatches**.
  PR #712 passed the full local suite (380 suite results) and all seven CI checks
  before merge.
- (this session, continued) **PR #714 merged** (nested volatile PCA argument trees —
  one- and two-formal returns now use a recursive total-operator walker after the
  existing direct proofs). Known literals, formal slots, and proven zero-argument
  volatile calls compose through equal-width bitwise/add/sub/mul nodes. A used-slot
  mask requires every formal to occur, and every actual must be exact-width and
  proven volatile. `(a-b)+a` and `(value+1)+random1()` match active, settled, and
  following-RNG transcripts in both modes. Unused/same-slot actuals, wide or invalid
  actuals, unknown literals, nested non-total/unary/call-argument forms, and higher
  arities retain fallback. The rebuilt-`main` census remains **434/474 designs
  compiled in 2-state mode (91.6%)**, with 40 fallbacks and 20 distinct reasons. The
  4-state sweep compiles **all 40 of those 40** bit-identically, leaves **0**
  unsupported, and finds **no transcript mismatches**. PR #714 passed the full local
  suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #716 merged** (higher-arity volatile PCA argument
  trees — the recursive proof now dispatches beyond two formals and replaces the
  used-slot bitmask with a slot set). Every formal must still occur, every actual
  must be exact-width and proven volatile, and every binary node retains its
  equal-width total-operator guard. Three-formal `(a-b)+c` and four-formal
  `(a-b)+(c-d)` cases match active, settled, and following-RNG transcripts in both
  modes. Unused slots, wide or invalid actuals, non-volatile literal actuals, nested
  non-total operators, and all earlier negative controls retain fallback. The
  rebuilt-`main` census remains **434/474 designs compiled in 2-state mode (91.6%)**,
  with 40 fallbacks and 20 distinct reasons. The 4-state sweep compiles **all 40 of
  those 40** bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**. PR #716 passed the full local suite (380 suite results) and all seven
  CI checks before merge.
- (this session, continued) **PR #718 merged** (nested volatile PCA operators — the
  recursive argument-tree walker now admits literal-right `Div`/`Mod`/`Shl`/`Shr`
  nodes whose left subtree contains a proven volatile leaf). A separate volatile-leaf
  counter rejects constant-only left trees while the existing slot set, exact-width,
  nonzero-divisor, and proven-actual guards remain mandatory. Permanent division,
  modulo, left-shift, and right-shift cases match active, settled, and following-RNG
  transcripts in both modes; older nested-division and nested-call probes also match.
  Zero divisors, volatile divisors/amounts, constant-only left trees, unused slots,
  mixed/wide/invalid actuals, unary and call-argument nodes retain fallback. The
  rebuilt-`main` census remains **434/474 designs compiled in 2-state mode (91.6%)**,
  with 40 fallbacks and 20 distinct reasons. The 4-state sweep compiles **all 40 of
  those 40** bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**. PR #718 passed the full local suite (380 suite results) and all seven
  CI checks before merge.
- (this session, continued) **PR #720 merged** (nested unary volatile PCA trees —
  the argument-tree walker now admits `BNot`/`Neg`/`Pos` nodes whose child contains
  a proven volatile leaf). The existing volatile-leaf counter rejects constant-only
  unary subtrees, while the slot set, exact-width, and proven-actual guards remain
  unchanged. Permanent nested positive, bitwise-NOT, and arithmetic-negation cases
  match active, settled, and following-RNG transcripts in both modes. Constant-only
  or unknown unary children, unused slots, wide or invalid actuals, and call-argument
  nodes retain fallback. The rebuilt-`main` census remains **434/474 designs compiled
  in 2-state mode (91.6%)**, with 40 fallbacks and 20 distinct reasons. The 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0** unsupported, and
  finds **no transcript mismatches**. PR #720 passed the full local suite (380 suite
  results) and all seven CI checks before merge.
- (this session, continued) **PR #722 merged** (direct arithmetic-shift volatile PCA
  wrappers — one-argument `value >>> known_literal` returns now execute through the
  existing `Sar` code generator). A proven volatile actual, exact actual/formal
  widths, equal operand widths, and a formal width of at most 64 bits are required.
  Permanent zero, narrow, width-sized, modulo-64, huge-amount, and signed cases match
  active, settled, and following-RNG transcripts in both modes; an exact-64-bit
  amount-63/64 probe also matches. Top-level, zero-argument callee, nested, two-formal,
  volatile-amount, literal-left, mixed/wide/invalid actual, wide-formal, and explicit
  `$signed` forms retain fallback. The rebuilt-`main` census remains **434/474 designs
  compiled in 2-state mode (91.6%)**, with 40 fallbacks and 20 distinct reasons. The
  4-state sweep compiles **all 40 of those 40** bit-identically, leaves **0**
  unsupported, and finds **no transcript mismatches**. PR #722 passed the full local
  suite (380 suite results) and all seven CI checks before merge.
- (this session, continued) **PR #724 merged** (recursive arithmetic-shift volatile
  PCA trees — `Sar` now also admits top-level expressions, zero-argument callees, and
  recursive argument trees). Every newly admitted node requires equal operand widths
  and a left width of at most 64 bits, alongside the existing literal-right and
  volatile-leaf proofs. Top-level, callee, nested, two-formal, three-formal, and
  nested modulo-64 cases match active, settled, and following-RNG transcripts in both
  modes. Volatile or literal-left amounts, unknown literals, constant-only left trees,
  invalid/mixed widths, explicit signed wrappers, and 65-bit top-level/callee/nested
  forms retain fallback. The rebuilt-`main` census remains **434/474 designs compiled
  in 2-state mode (91.6%)**, with 40 fallbacks and 20 distinct reasons. The 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0** unsupported, and
  finds **no transcript mismatches**. PR #724 passed the full local suite (380 suite
  results) and all seven CI checks before merge.
- (this session, continued) **PR #726 merged** (wide top-level arithmetic-shift
  volatile PCA expressions — top-level `Sar` nodes now accept proven volatile left
  operands through 128 bits, while function-frame paths retain the 64-bit ceiling).
  Inline 65-bit product and forced-sign cases at shifts 63, 64, 65, and 127 match
  active, settled, and following-RNG transcripts in both modes. All 18 negative
  controls were rerun in both modes; wide identity calls still retain `unsupported
  expr: wide function expression`, and function-frame widths above 64 bits remain
  fallback. The rebuilt-`main` census remains **434/474 designs compiled in 2-state
  mode (91.6%)**, with 40 fallbacks and 20 distinct reasons. The 4-state sweep
  compiles **all 40 of those 40** bit-identically, leaves **0** unsupported, and finds
  **no transcript mismatches**. PR #726 passed the full local suite (380 suite
  results) and all seven CI checks before merge.
- (this session, continued) **PR #728 merged** (literal-exponent volatile PCA powers —
  equal-width `Pow` trees now accept a proven volatile base and known literal right
  exponent, with exact function actual widths and a 64-bit ceiling at every node).
  The existing wrapping exponent generator is reused. Permanent zero, one, two, huge,
  signed, callee, nested, direct, exact-64-bit, and following-RNG cases match
  bit-identical transcripts in both modes. All 10 negative controls retain fallback
  in both modes, including volatile or literal-left exponents, unknown literals,
  invalid ranges, wider actuals, explicit `$signed` wrappers, and wide intermediate
  or nested trees. The rebuilt-`main` census remains **434/474 designs compiled in
  2-state mode (91.6%)**, with 40 fallbacks and 20 distinct reasons. The 4-state
  sweep compiles **all 40 of those 40** bit-identically, leaves **0** unsupported,
  and finds **no transcript mismatches**. PR #728 passed the full local suite (380
  suite results) and all seven CI checks before merge.
- (this session, continued) **PR #730** (volatile reduction PCA operators — all six
  reduction forms now accept proven volatile operands through the shared direct,
  callee, and argument-tree proofs). Reduction results have width one in both
  top-level and function-frame analysis. One-argument returns require exact
  actual/formal widths, and every reduction operand is limited to 64 bits. Twenty
  permanent active, settled, and following-RNG cases cover direct, callee, nested,
  exact-64-bit, valid-range, Pow-child, and two-draw forms in both modes. All 10
  negative controls retain fallback, including wider actuals, mixed-width parents,
  invalid ranges, logical NOT, and wider operands or function frames. The pre-merge
  census remains **434/474 designs compiled in 2-state mode (91.6%)**, with 40
  fallbacks and 20 distinct reasons. The 4-state sweep compiles **all 40 of those
  40** bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**.
- (this session, continued) **PR #731** (volatile logical-NOT PCA expressions — the
  shared unit-result unary proof now includes logical `Not` alongside the six
  reduction forms). Logical-NOT results have width one in top-level and
  function-frame analysis, with the same 64-bit operand ceiling and exact
  one-argument actual/formal-width guard. Eleven permanent active, settled, and
  following-RNG cases cover direct, callee, nested, exact-64-bit, valid-range,
  Pow-child, reduction-child, and two-draw forms in both modes. All 9 negative
  controls retain fallback, including invalid ranges, wider actuals, mixed-width
  parents, unknown children, and wider operands or function frames. The pre-merge
  census remains **434/474 designs compiled in 2-state mode (91.6%)**, with 40
  fallbacks and 20 distinct reasons. The 4-state sweep compiles **all 40 of those
  40** bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**.
- (this session, continued) **PR #732** (volatile equality PCA expressions — `Eq`,
  `Ne`, `EqStrict`, and `NeStrict` now admit proven volatile operands through the
  shared direct, callee, and argument-tree proofs). Equality operands have equal
  widths of at most 64 bits, function actuals retain their exact-width guards, and
  equality results have width one in top-level and function-frame analysis. Thirteen
  permanent active, settled, and following-RNG cases cover literal-left/right,
  strict, two-draw, callee, nested, exact-64-bit, valid-range, and one-bit-parent
  forms in both modes. All 10 negative controls retain fallback, including ordering,
  logical AND, invalid ranges, wider actuals, and mixed or wide operands. The
  pre-merge census remains **434/474 designs compiled in 2-state mode (91.6%)**,
  with 40 fallbacks and 20 distinct reasons. The 4-state sweep compiles **all 40 of
  those 40** bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**.
- (this session, continued) **PR #733** (volatile ordering PCA expressions — `Lt`,
  `Le`, `Gt`, and `Ge` now join the shared comparison proof with the same one-bit,
  64-bit, and exact-actual guards). Comparison operands are parenthesized in the
  ordinary and 4-state emitters so cast receivers compile correctly. Fourteen
  permanent active, settled, and following-RNG cases cover signed functions,
  literal-left/right, two-draw, callee, nested, exact-64-bit, valid-range, and
  one-bit-parent forms in both modes. All 10 negative controls retain fallback,
  including logical AND/OR, invalid ranges, wider actuals, and mixed or wide
  operands. The pre-merge census remains **434/474 designs compiled in 2-state mode
  (91.6%)**, with 40 fallbacks and 20 distinct reasons. The 4-state sweep compiles
  **all 40 of those 40** bit-identically, leaves **0** unsupported, and finds **no
  transcript mismatches**.
- (this session, continued) **PR #734** (two-volatile logical-shift PCA expressions —
  top-level and zero-argument callee `Shl`/`Shr` trees now admit two proven volatile,
  non-literal operands with equal widths of at most 64 bits). Function-argument
  forms, literal-left shifts, arithmetic shifts, and volatile division remain outside
  this proof. Seven permanent active, settled, and following-RNG cases cover direct,
  callee, nested, and exact-64-bit forms in both modes. All 14 negative controls
  retain fallback, including exact-width function-argument forms. The pre-merge
  census remains **434/474 designs compiled in 2-state mode (91.6%)**, with 40
  fallbacks and 20 distinct reasons. The 4-state sweep compiles **all 40 of those
  40** bit-identically, leaves **0** unsupported, and finds **no transcript
  mismatches**.
- (this session) **Nested report-image formatting** — stateless `Self::hdl_image`,
  `Self::hdl_real_image`, `Self::hdl_string`, and `Self::hdl_sel_string` helpers
  eliminate the generated-Rust mutable/immutable receiver borrow conflict for nested
  signed division, remainder, and modulo inside `integer'image`. Default report-image
  operands now require a conservative known-value proof; 4-state mode additionally
  accepts operands with an exact sidecar X mask. Three permanent fixtures prove
  bit-identical transcripts: nested signed `div`/`rem`/`mod` execute through AOT in
  both modes, a direct unknown vector image retains default fallback but executes
  through 4-state AOT, and nested unknown arithmetic retains fallback in both modes.
  Zero divisors, nonliteral divisors, and uninitialized-state controls also retain
  fallback with matching exits and transcripts. Dynamic `to_hstring`/`to_ostring`/
  `to_bstring` report messages remain a separate capability gap. The full local suite
  passed with **380 suite results**, `aot_report` passed **18 tests**, and `aot_census`
  passed **10 tests**. The fresh census remains **434/474 designs compiled in 2-state
  mode (91.6%)**, with 40 fallbacks and 20 distinct reasons. The 4-state sweep compiles
  **all 40 of those 40** bit-identically, leaves **0** unsupported, and finds **no
  transcript mismatches**.
- (this session) **Radix report messages** — `to_hstring`, `to_ostring`, and
  `to_bstring` now execute in report/assert messages through a stateless runtime
  helper that mirrors the interpreter's MSB-first padding and per-digit X handling.
  Proven-known operands execute in both modes, including literal-amount rotates and
  the 128-bit boundary; direct X/Z operands retain default fallback and execute through
  4-state AOT with exact masks. The original nested signed/rotate report now compiles
  with bit-identical output. Manual out-of-census controls for unknown or dynamic-
  amount rotates, radix comparisons, `to_string`, and user overloads remain fallback
  in both modes; the overload probe additionally exposes an unsupported funcall
  signature. Permanent differential fixtures cover narrow and non-nibble widths,
  octal/binary output, X/Z digits, rotates, and 128-bit values. The full local suite
  passed with **380 suite results**, `aot_report` passed **21 tests**, and `aot_census`
  passed **10 tests**. The fresh census remains **434/474 designs compiled in 2-state
  mode (91.6%)**, with 40 fallbacks and 20 distinct reasons. The 4-state sweep compiles
  **all 40 of those 40** bit-identically, leaves **0** unsupported, and finds **no
  transcript mismatches**.
