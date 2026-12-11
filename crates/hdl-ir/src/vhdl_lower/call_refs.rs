//! Design-call reference detection: whether an expression calls a
//! subprogram the kernel can evaluate at runtime, and whether it calls an
//! impure subprogram (the const-eval X fallback). Split out of `width.rs`
//! to keep every module at its standards baseline.

use std::collections::HashSet;

use super::*;

impl<'a> Lower<'a> {
    /// Whether `ex` contains a call to a design function the kernel can
    /// evaluate at runtime (a registered subprogram with a body — stubs
    /// from forward references don't count). Runtime-slot constant
    /// initializers are deferred to a t=0 process only when this holds;
    /// otherwise the value could never appear and the X binding stays.
    pub(in crate::vhdl_lower) fn refs_design_call(&self, ex: &Expr) -> bool {
        match ex {
            Expr::Call { name, args, .. } => {
                self.has_function_body(name) || args.iter().any(|a| self.refs_design_call(a))
            }
            Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => {
                false
            }
            Expr::Bin { l, r, .. } => self.refs_design_call(l) || self.refs_design_call(r),
            Expr::Un { e, .. } | Expr::Signed(e) | Expr::ToInt(e) | Expr::ToString { e, .. } => {
                self.refs_design_call(e)
            }
            Expr::Cond { c, t, e } => {
                self.refs_design_call(c) || self.refs_design_call(t) || self.refs_design_call(e)
            }
            Expr::Concat(v) => v.iter().any(|e| self.refs_design_call(e)),
            Expr::Stream { e, .. } => self.refs_design_call(e),
            Expr::Replicate { count, e } => {
                self.refs_design_call(count) || self.refs_design_call(e)
            }
            Expr::Sel { e, msb, lsb } => {
                self.refs_design_call(e) || self.refs_design_call(msb) || self.refs_design_call(lsb)
            }
            Expr::Idx { e, i } => self.refs_design_call(e) || self.refs_design_call(i),
            Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::Resize { e, .. } => {
                self.refs_design_call(e)
            }
        }
    }

    /// Whether any registered overload of `name` carries a body.
    /// Record a subprogram's `impure` marker (the keyword precedes the
    /// designator, so the scan stops at the `Name` node) under its lowercase
    /// designator, before the body lowers: a constant initializer in the
    /// same declarative region then sees it via `refs_impure_call`.
    pub(super) fn note_impure_marker(&mut self, f: &SyntaxNode, name: &str) {
        let marked = real_children(f)
            .into_iter()
            .take_while(|k| k.kind() != SyntaxKind::Name)
            .any(|k| k.kind() == SyntaxKind::Ident && self.kw(&k) == "impure");
        if marked {
            self.impure_fns.insert(name.to_ascii_lowercase());
        }
    }

    /// Whether the lowered initializer expression calls an impure function
    /// declared in this file. An impure function's value is legal VHDL —
    /// evaluated once, at elaboration — but it may read files or shared
    /// state the const-eval cannot execute, so the X fallback there is by
    /// design, not a fold gap, and the constant-initializer warning would
    /// be misleading (same stance as `refs_unset_generic`). Both call forms
    /// arrive as [`Expr::Call`] — a parameterless call lowers from a bare
    /// name — so scanning the lowered expression covers `f(x)` and `f`
    /// alike. Callees keep their source casing, so the lookup is
    /// case-insensitive.
    pub(super) fn refs_impure_call(&self, ex: &Expr) -> bool {
        match ex {
            Expr::Call { name, args, .. } => {
                let bare = name.rsplit('\u{1f}').next().unwrap_or(name); // unit-qualified call names (unit_fn_key) resolve to their bare impurity entry
                self.impure_fns.contains(&bare.to_ascii_lowercase())
                    || args.iter().any(|a| self.refs_impure_call(a))
            }
            Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => {
                false
            }
            Expr::Bin { l, r, .. } => self.refs_impure_call(l) || self.refs_impure_call(r),
            Expr::Un { e, .. } | Expr::Signed(e) | Expr::ToInt(e) | Expr::ToString { e, .. } => {
                self.refs_impure_call(e)
            }
            Expr::Cond { c, t, e } => {
                self.refs_impure_call(c) || self.refs_impure_call(t) || self.refs_impure_call(e)
            }
            Expr::Concat(v) => v.iter().any(|e| self.refs_impure_call(e)),
            Expr::Stream { e, .. } => self.refs_impure_call(e),
            Expr::Replicate { count, e } => {
                self.refs_impure_call(count) || self.refs_impure_call(e)
            }
            Expr::Sel { e, msb, lsb } => {
                self.refs_impure_call(e) || self.refs_impure_call(msb) || self.refs_impure_call(lsb)
            }
            Expr::Idx { e, i } => self.refs_impure_call(e) || self.refs_impure_call(i),
            Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::Resize { e, .. } => {
                self.refs_impure_call(e)
            }
        }
    }

    fn has_function_body(&self, name: &str) -> bool {
        self.func_cands(name)
            .map(|(_, cands)| cands.iter().any(|f| !crate::ir::is_bodiless(&f.body)))
            .unwrap_or(false)
    }

    /// Classify the plain signal reads in `ex`: `slots` is set when the
    /// expression reads a registered runtime-slot constant, `signal` when
    /// it reads any other signal. A constant initializer may only defer
    /// when it reads slots and no real signal — a signal read would make
    /// the "constant" track a design signal at t=0. Attribute reads
    /// (`SigAttr`) count as signals: they cannot be re-evaluated from a
    /// slot id alone.
    pub(in crate::vhdl_lower) fn classify_sig_reads(
        &self,
        ex: &Expr,
        slots: &mut bool,
        signal: &mut bool,
    ) {
        match ex {
            Expr::Sig(id) => {
                if self.runtime_const_slots.contains(id) {
                    *slots = true;
                } else {
                    *signal = true;
                }
            }
            Expr::Lit(_) | Expr::Real(_) | Expr::Hier(_) => {}
            Expr::SigAttr { .. } => *signal = true,
            Expr::Call { args, .. } => {
                for a in args {
                    self.classify_sig_reads(a, slots, signal);
                }
            }
            Expr::Bin { l, r, .. } => {
                self.classify_sig_reads(l, slots, signal);
                self.classify_sig_reads(r, slots, signal);
            }
            Expr::Un { e, .. } | Expr::Signed(e) | Expr::ToInt(e) | Expr::ToString { e, .. } => {
                self.classify_sig_reads(e, slots, signal);
            }
            Expr::Cond { c, t, e } => {
                self.classify_sig_reads(c, slots, signal);
                self.classify_sig_reads(t, slots, signal);
                self.classify_sig_reads(e, slots, signal);
            }
            Expr::Concat(v) => {
                for e in v {
                    self.classify_sig_reads(e, slots, signal);
                }
            }
            Expr::Stream { e, .. } => self.classify_sig_reads(e, slots, signal),
            Expr::Replicate { count, e } => {
                self.classify_sig_reads(count, slots, signal);
                self.classify_sig_reads(e, slots, signal);
            }
            Expr::Sel { e, msb, lsb } => {
                self.classify_sig_reads(e, slots, signal);
                self.classify_sig_reads(msb, slots, signal);
                self.classify_sig_reads(lsb, slots, signal);
            }
            Expr::Idx { e, i } => {
                self.classify_sig_reads(e, slots, signal);
                self.classify_sig_reads(i, slots, signal);
            }
            Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::Resize { e, .. } => {
                self.classify_sig_reads(e, slots, signal);
            }
        }
    }

    /// Whether `ex` reaches a subprogram body containing a suspension
    /// statement (`wait`, `wait until`, `#delay`), directly or through
    /// nested calls. Bodies run inline inside the t=0 initializer
    /// process, so the kernel would skip the suspension and the constant
    /// would change value mid-simulation, silently. Recursion and failing
    /// report/assert do NOT block deferral: the runtime's own depth guard
    /// latches recursion and the pump stops the run with the call chain
    /// (`report_fn_recursion`), and an error/failure assert replays at
    /// t=0 exactly as the LRM reports an elaboration failure — both loud,
    /// so deferral cannot turn them into a silently wrong constant.
    pub(in crate::vhdl_lower) fn refs_misexecuted_calls(&mut self, ex: &Expr) -> bool {
        let mut visited = HashSet::new();
        let mut consulted = HashSet::new();
        let mut dfs = DfsPath::default();
        expr_suspends_in(
            ex,
            &self.funcs,
            &self.funcs_ce,
            &mut self.suspends_cache,
            &mut visited,
            &mut consulted,
            &mut dfs,
        )
    }

    /// Drop memoized suspend answers that consulted `key`'s bodies. A
    /// registry mutation (body registration, package merge) changes the
    /// transitive answer of exactly those designators whose scan walked
    /// `key` — entries that never reached it stay valid, so lowering
    /// keeps most of its memo across the design's hundreds of
    /// registrations (a whole-cache clear made the memo useless there).
    pub(in crate::vhdl_lower) fn invalidate_suspends_for(&mut self, key: &str) {
        self.suspends_cache
            .retain(|_, e| !e.consulted.contains(key));
    }
}
/// The transitive suspend walk, as free functions over the registry maps.
/// Free-standing (not methods on `Lower`) so the walk borrows the maps
/// while the memo writes only the cache — the split keeps the borrow
/// checker happy without deep-cloning candidate lists.
///
/// Memoization note: the design's package bodies make the walk expensive
/// (every call site re-walked every reachable body — the 106s→384s
/// elaboration regression), so `call_suspends_in` results are cached with
/// the set of designators whose bodies the producing scan consulted
/// ([`SuspEntry`]). A sub-walk's answer is memoized only when it is
/// provably complete: a scan truncated at a call-cycle back-edge may have
/// missed the target's remaining successors (they are explored later, by
/// the target's own frame — after the truncated sub-walk has ended), so
/// every open frame strictly below the back-edge target is tainted and
/// stays uncached ([`DfsPath`]). Untainted frames memoize — including the
/// outermost walk (no ancestors to be truncated against) and self- or
/// mutually-recursive designators whose back-edges target only their own
/// frames — so a second walk over the same call web hits the cache at
/// every depth instead of re-walking it. A hit unions the entry's
/// consulted set into the caller's ([`call_suspends_in`]) so dependence
/// sets stay transitive. `invalidate_suspends_for` drops exactly the
/// entries whose consulted set contains a mutated designator.
type FuncMap = HashMap<String, Vec<FuncIr>>;
type CeMap = HashMap<String, Vec<std::rc::Rc<FuncIr>>>;
type SuspCache = HashMap<String, SuspEntry>;

/// Per-scan DFS state beside the registry maps: the on-stack call path in
/// insertion order (`visited` carries membership only) and the taint log —
/// designators whose computed answer may be incomplete because a back-edge
/// truncated a path through one of their proper ancestors. A designator is
/// appended only while its own frame is open, so a frame detects its taints
/// by scanning the log slice appended during its sub-walk.
#[derive(Default)]
struct DfsPath {
    path: Vec<String>,
    tainted: Vec<String>,
}

/// A memoized top-level suspend answer plus its dependence set: every
/// designator whose bodies the producing scan entered (including cycle
/// back-edges). The answer is a pure function of those bodies, so
/// invalidation only has to drop entries whose set contains the mutated
/// designator.
#[derive(Default)]
pub(super) struct SuspEntry {
    found: bool,
    consulted: HashSet<String>,
}

fn expr_suspends_in(
    ex: &Expr,
    funcs: &FuncMap,
    funcs_ce: &CeMap,
    cache: &mut SuspCache,
    visited: &mut HashSet<String>,
    consulted: &mut HashSet<String>,
    dfs: &mut DfsPath,
) -> bool {
    match ex {
        Expr::Call { name, args, .. } => {
            call_suspends_in(name, funcs, funcs_ce, cache, visited, consulted, dfs)
                || args
                    .iter()
                    .any(|a| expr_suspends_in(a, funcs, funcs_ce, cache, visited, consulted, dfs))
        }
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => false,
        Expr::Bin { l, r, .. } => {
            expr_suspends_in(l, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(r, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Expr::Un { e, .. } | Expr::Signed(e) | Expr::ToInt(e) | Expr::ToString { e, .. } => {
            expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Expr::Cond { c, t, e } => {
            expr_suspends_in(c, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(t, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Expr::Concat(v) => v
            .iter()
            .any(|e| expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)),
        Expr::Stream { e, .. } => {
            expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Expr::Replicate { count, e } => {
            expr_suspends_in(count, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Expr::Sel { e, msb, lsb } => {
            expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(msb, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(lsb, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Expr::Idx { e, i } => {
            expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(i, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::Resize { e, .. } => {
            expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
    }
}

/// Whether any registered overload of `name` (a real body, not a
/// forward-reference stub) suspends, directly or through nested calls.
/// Name-keyed `visited` keeps the walk cycle-safe: the question is only
/// whether SOME overload might suspend, so legal cross-overload calling
/// (`conv_db(float_t)` calling `conv_db(real)`) cannot read as a finding.
fn call_suspends_in(
    name: &str,
    funcs: &FuncMap,
    funcs_ce: &CeMap,
    cache: &mut SuspCache,
    visited: &mut HashSet<String>,
    consulted: &mut HashSet<String>,
    dfs: &mut DfsPath,
) -> bool {
    let key = name.to_ascii_lowercase();
    if !visited.insert(key.clone()) {
        consulted.insert(key.clone());
        // Back-edge: the path exploration through every open frame strictly
        // below the target is truncated — their answers may miss the
        // target's remaining successors, which the target's own frame only
        // explores later. Taint them so they are not memoized.
        if let Some(i) = dfs.path.iter().position(|n| *n == key) {
            dfs.tainted.extend_from_slice(&dfs.path[i + 1..]);
        }
        return false;
    }
    // The caller's dependence on this designator's bodies.
    consulted.insert(key.clone());
    dfs.path.push(key.clone());
    let mark = dfs.tainted.len();
    let found = if let Some(e) = cache.get(&key) {
        // A memoized answer stands in for this designator's scan: its
        // dependence set IS this query's dependence on those bodies.
        // Without the union, a later registration that mutates a designator
        // only the nested scan consulted would leave this entry's stale
        // boolean in the cache.
        consulted.extend(e.consulted.iter().cloned());
        e.found
    } else {
        // A fresh set for this frame only: the entry must record exactly
        // the designators this sub-walk consulted, not the parent's.
        let mut my = HashSet::new();
        my.insert(key.clone());
        let f = call_suspends_scan_in(&key, funcs, funcs_ce, cache, visited, &mut my, dfs);
        if dfs.tainted[mark..].iter().any(|n| n == &key) {
            // Tainted during this sub-walk: the answer may be incomplete —
            // merge the dependence set up, memoize nothing.
            consulted.extend(my);
        } else {
            consulted.extend(my.iter().cloned());
            cache.insert(
                key.clone(),
                SuspEntry {
                    found: f,
                    consulted: my,
                },
            );
        }
        f
    };
    dfs.path.pop();
    visited.remove(&key);
    found
}

/// The uncached transitive scan behind [`call_suspends_in`]: whether any
/// registered overload of `key` suspends, directly or through nested calls.
fn call_suspends_scan_in(
    key: &str,
    funcs: &FuncMap,
    funcs_ce: &CeMap,
    cache: &mut SuspCache,
    visited: &mut HashSet<String>,
    consulted: &mut HashSet<String>,
    dfs: &mut DfsPath,
) -> bool {
    funcs.get(key).is_some_and(|c| {
        c.iter()
            .any(|f| stmt_suspends_in(&f.body, funcs, funcs_ce, cache, visited, consulted, dfs))
    }) || funcs_ce.get(key).is_some_and(|c| {
        c.iter()
            .any(|f| stmt_suspends_in(&f.body, funcs, funcs_ce, cache, visited, consulted, dfs))
    })
}

fn stmt_suspends_in(
    s: &Stmt,
    funcs: &FuncMap,
    funcs_ce: &CeMap,
    cache: &mut SuspCache,
    visited: &mut HashSet<String>,
    consulted: &mut HashSet<String>,
    dfs: &mut DfsPath,
) -> bool {
    match s {
        Stmt::Wait { .. } | Stmt::WaitUntil { .. } | Stmt::Delay { .. } => true,
        Stmt::Block(ss) => ss
            .iter()
            .any(|s| stmt_suspends_in(s, funcs, funcs_ce, cache, visited, consulted, dfs)),
        Stmt::If { cond, then, els } => {
            expr_suspends_in(cond, funcs, funcs_ce, cache, visited, consulted, dfs)
                || stmt_suspends_in(then, funcs, funcs_ce, cache, visited, consulted, dfs)
                || els.as_deref().is_some_and(|e| {
                    stmt_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs)
                })
        }
        Stmt::Case { items, default, .. } => {
            items
                .iter()
                .any(|(_, s)| stmt_suspends_in(s, funcs, funcs_ce, cache, visited, consulted, dfs))
                || default.as_deref().is_some_and(|d| {
                    stmt_suspends_in(d, funcs, funcs_ce, cache, visited, consulted, dfs)
                })
        }
        Stmt::Repeat { count, body } => {
            expr_suspends_in(count, funcs, funcs_ce, cache, visited, consulted, dfs)
                || stmt_suspends_in(body, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => {
            stmt_suspends_in(init, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(cond, funcs, funcs_ce, cache, visited, consulted, dfs)
                || stmt_suspends_in(step, funcs, funcs_ce, cache, visited, consulted, dfs)
                || stmt_suspends_in(body, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        _ => stmt_suspends_leaf(s, funcs, funcs_ce, cache, visited, consulted, dfs),
    }
}

/// Tail arms of the statement walk (leaf/assign forms — split off to keep
/// the dispatcher under the ratchet's function-size line).
fn stmt_suspends_leaf(
    s: &Stmt,
    funcs: &FuncMap,
    funcs_ce: &CeMap,
    cache: &mut SuspCache,
    visited: &mut HashSet<String>,
    consulted: &mut HashSet<String>,
    dfs: &mut DfsPath,
) -> bool {
    match s {
        Stmt::SysCall { name, args, .. } => {
            syscall_suspends(name)
                || args
                    .iter()
                    .any(|a| expr_suspends_in(a, funcs, funcs_ce, cache, visited, consulted, dfs))
        }
        Stmt::Assign { lhs, rhs, .. }
        | Stmt::AssignDelayed { lhs, rhs, .. }
        | Stmt::ProcContAssign { lhs, rhs } => {
            expr_suspends_in(lhs, funcs, funcs_ce, cache, visited, consulted, dfs)
                || expr_suspends_in(rhs, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Stmt::ExprStmt(e) => expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs),
        Stmt::Return(e) => expr_suspends_in(e, funcs, funcs_ce, cache, visited, consulted, dfs),
        Stmt::Deassign { lhs } => {
            expr_suspends_in(lhs, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        Stmt::Spanned { inner, .. } => {
            stmt_suspends_in(inner, funcs, funcs_ce, cache, visited, consulted, dfs)
        }
        _ => false, // unreachable from the dispatcher; keeps the leaf exhaustive
    }
}

/// Whether a statement-position SysCall misexecutes when the runtime
/// evaluates the initializer's function body: a user procedure call is
/// skipped by the function-body executor (`FnRunner::exec` handles only
/// `$`-prefixed kernel ops — the call would be silently dropped, its
/// `inout`/`out` writes lost). `report`/`assert` are deferrable: the
/// kernel replays them during the deferred fold (`FnRunner` latches, the
/// pump reports; error/failure stops the run exactly like the LRM's
/// elaboration abort), so deferral never hides a firing assert. Non-`$`
/// names are user procedures (e.g. the `math_real` randomizer) —
/// structurally unrunnable at const-eval time, so the refusal keeps the
/// initializer from silently binding a garbage value (W0401).
/// `$`-prefixed kernel ops run normally.
fn syscall_suspends(name: &str) -> bool {
    match name {
        "report" | "assert" => false,
        n if n.eq_ignore_ascii_case("uniform") => false,
        _ => !name.starts_with('$'),
    }
}

#[cfg(test)]
mod tests;
