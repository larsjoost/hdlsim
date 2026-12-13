//! Design-call reference detection: whether an expression calls a
//! subprogram the kernel can evaluate at runtime, and whether it calls an
//! impure subprogram (the const-eval X fallback). Split out of `width.rs`
//! to keep every module at its standards baseline.
//!
//! Suspension answers (does a call chain reach a `wait`/delay or a
//! procedure call the inline-run body executor would drop?) come from a
//! per-[`Lower`](super::Lower) call graph, not from a per-query walk:
//! package bodies make the web of designators large and full of cycles,
//! and every constant initializer used to re-walk it (the census designs'
//! multi-minute `re-lowering … (generic-map variant)` stages). The graph
//! is built lazily on the first query and then maintained incrementally:
//! a registry mutation (`invalidate_suspends_for`) rescans only the
//! mutated designator's own bodies and, because registration is
//! monotone — stub→body swaps and overloads only ever ADD suspenders and
//! edges — reachability only ever flips false→true, so the flip
//! propagates over reverse edges once per designator. A defensive full
//! rebuild covers the (not currently reachable) edge-shrinking mutation.

use std::collections::{HashMap, HashSet};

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
    /// statement (`wait`, `wait until`, `#delay`) or a procedure call the
    /// inline-run body executor would drop, directly or through nested
    /// calls. Bodies run inline inside the t=0 initializer process, so the
    /// kernel would skip the suspension and the constant would change
    /// value mid-simulation, silently. Recursion and failing
    /// report/assert do NOT block deferral: the runtime's own depth guard
    /// latches recursion and the pump stops the run with the call chain
    /// (`report_fn_recursion`), and an error/failure assert replays at
    /// t=0 exactly as the LRM reports an elaboration failure — both loud,
    /// so deferral cannot turn them into a silently wrong constant.
    ///
    /// Answers come from the per-`Lower` call graph (see the module doc):
    /// the walk below is over the initializer expression only, and every
    /// call resolves in O(1) against the precomputed reachability set.
    pub(in crate::vhdl_lower) fn refs_misexecuted_calls(&mut self, ex: &Expr) -> bool {
        self.suspends.ensure_built(&self.funcs, &self.funcs_ce);
        query_suspends(ex, &self.suspends)
    }

    /// Note a registry mutation under `key` (a body registered over a
    /// stub, a new overload, an operator specialization): rescan only
    /// that designator's own bodies. Registration is monotone, so
    /// reachability only grows; the flip propagates over reverse edges.
    pub(in crate::vhdl_lower) fn invalidate_suspends_for(&mut self, key: &str) {
        SuspGraph::note_mutation(&mut self.suspends, key, &self.funcs, &self.funcs_ce);
    }
}

/// The transitive suspension graph over the registered designators, as
/// free functions over the registry maps. Free-standing (not methods on
/// `Lower`) so the graph borrows the maps while writing only itself —
/// the split keeps the borrow checker happy without cloning registries.
///
/// A designator node records whether any of its overload bodies suspends
/// directly (`wait`/`wait until`/`#delay`, or a statement-position call
/// the body executor would drop — `syscall_suspends`), the designators
/// its bodies call, the reverse edges, and the transitive
/// can-reach-a-suspender answer. `Expr::Call` names are lowercased
/// registry keys, exactly as `register_func` keys them; a call to a name
/// with no registered overload answers false (a forward reference with
/// no body cannot suspend), and the designator's own registration later
/// flips the answer through `note_mutation`.
#[derive(Default)]
pub(in crate::vhdl_lower) struct SuspGraph {
    built: bool,
    nodes: HashMap<String, Node>,
}

type FuncMap = HashMap<String, Vec<FuncIr>>;
type CeMap = HashMap<String, Vec<std::rc::Rc<FuncIr>>>;

#[derive(Clone, Default)]
struct Node {
    direct: bool,
    callees: Vec<String>,
    callers: Vec<String>,
    reach: bool,
}

impl SuspGraph {
    /// Build the graph over every registered designator on the first
    /// query of this `Lower`. One walk over all bodies — the cost of a
    /// single per-query walk under the old scheme — then O(1) answers.
    /// Also the defensive path after a non-monotone mutation (see
    /// `note_mutation`).
    pub(in crate::vhdl_lower) fn ensure_built(&mut self, funcs: &FuncMap, funcs_ce: &CeMap) {
        if self.built {
            return;
        }
        self.nodes.clear();
        let mut keys: HashSet<String> = funcs.keys().chain(funcs_ce.keys()).cloned().collect();
        let keys: Vec<String> = keys.drain().collect();
        for key in keys {
            let (direct, callees) = scan_designator(&key, funcs, funcs_ce);
            Self::install(&mut self.nodes, key, direct, callees);
        }
        self.built = true;
        // Seed the fixpoint with the direct suspenders.
        let seeds: Vec<String> = self
            .nodes
            .iter()
            .filter(|(_, n)| n.direct)
            .map(|(k, _)| k.clone())
            .collect();
        for key in seeds {
            self.propagate_from(&key);
        }
    }

    /// Rescan `key`'s own bodies after a registry mutation and let any
    /// new suspender or edge flip reachability outward. A no-op before
    /// the graph exists: the lazy build covers the current registry.
    pub(in crate::vhdl_lower) fn note_mutation(
        graph: &mut Self,
        key: &str,
        funcs: &FuncMap,
        funcs_ce: &CeMap,
    ) {
        if !graph.built {
            return;
        }
        let key = key.to_ascii_lowercase();
        let (direct, callees) = scan_designator(&key, funcs, funcs_ce);
        let old = graph.nodes.get(&key).cloned();
        if let Some(old) = &old {
            // Registration only ever adds bodies, so a body's callee set
            // only grows. A shrink means a real body was replaced —
            // outside the current contract — and the graph is rebuilt
            // rather than trusting stale reverse edges.
            if !old.callees.iter().all(|c| callees.contains(c)) {
                graph.built = false;
                return;
            }
        }
        Self::install(&mut graph.nodes, key.clone(), direct, callees);
        if !old.map(|n| n.reach).unwrap_or(false) {
            graph.propagate_from(&key);
        }
    }

    /// (Re)install a node's direct flag and edges, adding the missing
    /// reverse edges — including edges into designators not yet
    /// registered (placeholder nodes keep `can_reach` answering false
    /// until their own registration flips them).
    fn install(nodes: &mut HashMap<String, Node>, key: String, direct: bool, callees: Vec<String>) {
        for c in &callees {
            nodes.entry(c.clone()).or_default();
        }
        let fresh = {
            let node = nodes.entry(key.clone()).or_default();
            let fresh: Vec<String> = callees
                .iter()
                .filter(|c| !node.callees.contains(c))
                .cloned()
                .collect();
            node.callees.extend(fresh.iter().cloned());
            node.direct |= direct;
            fresh
        };
        for c in fresh {
            let callee = nodes.get_mut(&c).expect("callee node installed above");
            if !callee.callers.contains(&key) {
                callee.callers.push(key.clone());
            }
        }
    }

    /// Flip `key`'s reachability to true (its direct flag or a callee's
    /// reach says it can suspend) and propagate to its callers. Every
    /// designator flips at most once — the fixpoint is monotone — so the
    /// work over a whole lowering is linear in graph size.
    fn propagate_from(&mut self, key: &str) {
        let mut queue: Vec<String> = vec![key.to_string()];
        while let Some(k) = queue.pop() {
            if !self.flip_if_suspender(&k) {
                continue;
            }
            let callers = self
                .nodes
                .get(&k)
                .expect("worklist node exists")
                .callers
                .clone();
            for caller in callers {
                let reached = self
                    .nodes
                    .get(&caller)
                    .map(|n| n.reach)
                    .expect("callers exist");
                if !reached {
                    queue.push(caller);
                }
            }
        }
    }

    /// Set `k`'s reach flag from its direct flag and callees' flags;
    /// true when the flag flipped this call.
    fn flip_if_suspender(&mut self, k: &str) -> bool {
        let (reach, direct, callees) = {
            let n = self.nodes.get(k).expect("worklist node exists");
            (n.reach, n.direct, n.callees.clone())
        };
        if reach {
            return false;
        }
        let now = direct
            || callees
                .iter()
                .any(|c| self.nodes.get(c).map(|n| n.reach).unwrap_or(false));
        if now {
            self.nodes.get_mut(k).expect("node exists").reach = true;
        }
        now
    }

    /// The O(1) query: can a call to `name` reach a suspender?
    fn can_reach(&self, name: &str) -> bool {
        self.nodes
            .get(&name.to_ascii_lowercase())
            .map(|n| n.reach)
            .unwrap_or(false)
    }
}

/// Scan every registered overload of `key` (direct map first, then the
/// const-eval fallback — the same order the old per-query walk used):
/// does any body suspend directly, and which designators do they call?
fn scan_designator(key: &str, funcs: &FuncMap, funcs_ce: &CeMap) -> (bool, Vec<String>) {
    let mut out = BodyScan::default();
    for f in funcs.get(key).map(|v| v.as_slice()).unwrap_or(&[]) {
        scan_stmt(&f.body, &mut out);
    }
    for f in funcs_ce.get(key).map(|v| v.as_slice()).unwrap_or(&[]) {
        scan_stmt(&f.body, &mut out);
    }
    out.callees.sort_unstable();
    out.callees.dedup();
    (out.direct, out.callees)
}

/// Accumulator for one body scan: direct suspension plus called names.
#[derive(Default)]
struct BodyScan {
    direct: bool,
    callees: Vec<String>,
}

fn scan_stmt(s: &Stmt, out: &mut BodyScan) {
    match s {
        Stmt::Wait { .. } | Stmt::WaitUntil { .. } | Stmt::Delay { .. } => out.direct = true,
        Stmt::Block(ss) => ss.iter().for_each(|s| scan_stmt(s, out)),
        Stmt::If { cond, then, els } => {
            scan_expr(cond, out);
            scan_stmt(then, out);
            if let Some(e) = els {
                scan_stmt(e, out);
            }
        }
        Stmt::Case { items, default, .. } => {
            for (_, s) in items {
                scan_stmt(s, out);
            }
            if let Some(d) = default {
                scan_stmt(d, out);
            }
        }
        Stmt::Repeat { count, body } => {
            scan_expr(count, out);
            scan_stmt(body, out);
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => {
            scan_stmt(init, out);
            scan_expr(cond, out);
            scan_stmt(step, out);
            scan_stmt(body, out);
        }
        _ => scan_stmt_leaf(s, out),
    }
}

/// Tail arms of the statement scan (leaf/assign forms — split off to keep
/// the dispatcher under the ratchet's function-size line).
fn scan_stmt_leaf(s: &Stmt, out: &mut BodyScan) {
    match s {
        Stmt::SysCall { name, args, .. } => {
            out.direct |= syscall_suspends(name);
            args.iter().for_each(|a| scan_expr(a, out));
        }
        Stmt::Assign { lhs, rhs, .. }
        | Stmt::AssignDelayed { lhs, rhs, .. }
        | Stmt::ProcContAssign { lhs, rhs } => {
            scan_expr(lhs, out);
            scan_expr(rhs, out);
        }
        Stmt::ExprStmt(e) => scan_expr(e, out),
        Stmt::Return(e) => scan_expr(e, out),
        Stmt::Deassign { lhs } => scan_expr(lhs, out),
        Stmt::Spanned { inner, .. } => scan_stmt(inner, out),
        _ => {} // unreachable from the dispatcher; keeps the scan exhaustive
    }
}

fn scan_expr(e: &Expr, out: &mut BodyScan) {
    match e {
        Expr::Call { name, args, .. } => {
            out.callees.push(name.to_ascii_lowercase());
            args.iter().for_each(|a| scan_expr(a, out));
        }
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => {}
        Expr::Bin { l, r, .. } => {
            scan_expr(l, out);
            scan_expr(r, out);
        }
        Expr::Un { e, .. } | Expr::Signed(e) | Expr::ToInt(e) | Expr::ToString { e, .. } => {
            scan_expr(e, out)
        }
        Expr::Cond { c, t, e } => {
            scan_expr(c, out);
            scan_expr(t, out);
            scan_expr(e, out);
        }
        Expr::Concat(v) => v.iter().for_each(|e| scan_expr(e, out)),
        Expr::Stream { e, .. } => scan_expr(e, out),
        Expr::Replicate { count, e } => {
            scan_expr(count, out);
            scan_expr(e, out);
        }
        Expr::Sel { e, msb, lsb } => {
            scan_expr(e, out);
            scan_expr(msb, out);
            scan_expr(lsb, out);
        }
        Expr::Idx { e, i } => {
            scan_expr(e, out);
            scan_expr(i, out);
        }
        Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::Resize { e, .. } => {
            scan_expr(e, out)
        }
    }
}

/// Whether the initializer expression `ex` can reach a suspender, with
/// calls answered from the precomputed graph.
fn query_suspends(ex: &Expr, graph: &SuspGraph) -> bool {
    match ex {
        Expr::Call { name, args, .. } => {
            graph.can_reach(name) || args.iter().any(|a| query_suspends(a, graph))
        }
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => false,
        Expr::Bin { l, r, .. } => query_suspends(l, graph) || query_suspends(r, graph),
        Expr::Un { e, .. } | Expr::Signed(e) | Expr::ToInt(e) | Expr::ToString { e, .. } => {
            query_suspends(e, graph)
        }
        Expr::Cond { c, t, e } => {
            query_suspends(c, graph) || query_suspends(t, graph) || query_suspends(e, graph)
        }
        Expr::Concat(v) => v.iter().any(|e| query_suspends(e, graph)),
        Expr::Stream { e, .. } => query_suspends(e, graph),
        Expr::Replicate { count, e } => query_suspends(count, graph) || query_suspends(e, graph),
        Expr::Sel { e, msb, lsb } => {
            query_suspends(e, graph) || query_suspends(msb, graph) || query_suspends(lsb, graph)
        }
        Expr::Idx { e, i } => query_suspends(e, graph) || query_suspends(i, graph),
        Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::Resize { e, .. } => {
            query_suspends(e, graph)
        }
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
