//! Package lowering and scope merging: FuncIr registration, package merge (transitive use-clause expansion), and package instantiations. Package body/spec lowering lives in the `lower` child, item merging in `merge`.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

mod inst;
mod lower;
mod merge;

use super::*;

impl<'a> Lower<'a> {
    /// Merge a package's items into scope: all of them, or only `item`.
    /// Built-in type marks win (`or_insert`), so e.g. `std_logic` keeps the
    /// 1-bit scalar model even though ieee.std_logic_1164 declares it as a
    /// resolved 9-state subtype.
    /// With `force`, an instantiated package's items override existing ones
    /// (e.g. the generic package's own defaults that leaked into scope while
    /// it was lowered); otherwise built-ins and earlier bindings win.
    /// Register a lowered function/procedure. Overloads (same name, other
    /// signatures) coexist as separate candidates. A candidate with the same
    /// signature (formal count and widths) replaces the earlier one: package
    /// bodies follow specs and real bodies follow pre-registered stubs, and
    /// the body is the one that must execute.
    pub(super) fn register_func(&mut self, f: FuncIr) {
        let cands = self.funcs.entry(f.name.to_ascii_lowercase()).or_default();
        let sig = |c: &FuncIr| {
            c.args.len() == f.args.len()
                && c.args.iter().map(|a| a.1).eq(f.args.iter().map(|a| a.1))
        };
        let is_stub = |c: &FuncIr| crate::ir::is_bodiless(&c.body);
        // A spec stub followed by its body: the body replaces the stub and
        // inherits the spec's interface defaults (`w : natural := 8`); a
        // stub never displaces a real body. Two REAL bodies with the same
        // formal widths are genuine overloads the width model cannot
        // separate (`round(signed)` vs `round(std_ulogic_vector)`, both
        // w1) — they must coexist, or a type-conversion call inside one of
        // them (`round(signed(arg))` in the suv body) resolves back to the
        // executing function itself and recurses forever.
        // Stub matching is by name + arity, not formal widths: the stub's
        // widths are placeholders (`subprogram_stub` registers every formal
        // at 32), so a width-equality match never fires for a body whose
        // formal resolves differently (`string` → 8) — the placeholder stub
        // stayed registered beside its own body and dispatch matched an
        // actual to the placeholder width, const-evaluating the call to X
        // (every `f("abc", n)`-shaped constant initializer).
        if is_stub(&f)
            && cands
                .iter()
                .any(|c| c.args.len() == f.args.len() && !is_stub(c))
        {
            return;
        }
        if crate::debug::TRACE_OVERLOAD.load(std::sync::atomic::Ordering::Relaxed)
            && !is_stub(&f)
            && cands.iter().any(|c| sig(c) && !is_stub(c))
        {
            let span_of = |c: &FuncIr| match &c.body {
                Stmt::Spanned { span, .. } => Some((span.file.0, span.start)),
                _ => None,
            };
            eprintln!(
                "overload {:?} arity={} widths {:?} spans {:?}",
                f.name,
                f.args.len(),
                f.args.iter().map(|a| a.1).collect::<Vec<_>>(),
                cands
                    .iter()
                    .filter(|c| sig(c) && !is_stub(c))
                    .filter_map(span_of)
                    .chain(span_of(&f))
                    .collect::<Vec<_>>(),
            );
        }
        // Same placeholder-width rule for the replacement: find the stub by
        // name + arity so the body takes over the spec's slot even when the
        // resolved formal widths differ from the stub's placeholders.
        match cands
            .iter()
            .position(|c| c.args.len() == f.args.len() && is_stub(c))
        {
            Some(i) => {
                // The spec's interface carries the formals' defaults, the
                // body's capture usually records none — keep them when the
                // replacement records none.
                let mut f = f;
                if !f.defaults.iter().any(|d| d.is_some())
                    && cands[i].defaults.iter().any(|d| d.is_some())
                {
                    f.defaults = cands[i].defaults.clone();
                }
                cands[i] = f;
            }
            None => cands.push(f),
        }
    }

    pub(super) fn merge_package(&mut self, p: &PackageIr, item: Option<&str>, force: bool) {
        let mut visited = std::mem::take(&mut self.merged_all);
        self.merge_package_rec(p, item, force, &mut visited);
        self.merged_all = visited;
    }

    /// Register a `package p is new g generic map (...);` found in a
    /// declarative part: instantiate it, make its items visible in the
    /// current scope (overriding the generic package's defaults), and add it
    /// to the known-package map so a following `use work.p.all;` resolves.
    pub(super) fn register_package_inst(&mut self, d: &SyntaxNode) {
        if let Some(q) = self.lower_package_inst(d) {
            let key = q.name.to_ascii_lowercase();
            self.merge_package(&q, None, true);
            self.pkgs.insert(key.clone(), Rc::new(q.clone()));
            self.inst_packages.push(q);
        }
    }
}
