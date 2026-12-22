//! Package lowering and scope merging: FuncIr registration, package merge (transitive use-clause expansion), and package instantiations. Package body/spec lowering lives in the `lower` child, item merging in `merge`.
//!
//! Extracted verbatim from vhdl_lower.rs (pure move, no logic changes).

mod inst;
mod lower;
mod merge;

use super::*;

impl<'a> Lower<'a> {
    /// Register a lowered function/procedure. Overloads (same name, other
    /// signatures) coexist as separate candidates. A candidate with the same
    /// signature (formal count and widths) replaces the earlier one: package
    /// bodies follow specs and real bodies follow pre-registered stubs, and
    /// the body is the one that must execute.
    pub(super) fn register_func(&mut self, f: FuncIr) {
        let f_name_key = f.name.to_ascii_lowercase();
        let cands = self.funcs.entry(f_name_key.clone()).or_default();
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
        Self::trace_overload_replacement(&f, cands);
        Self::register_body_over_stub(f, cands);
        // A body's suspension answer feeds the `call_suspends` memo; a
        // stub→body replacement (or a new overload) can change it — drop
        // exactly the answers that consulted this designator.
        self.invalidate_suspends_for(&f_name_key);
    }

    /// Trace a real body arriving beside an equally-signatured real
    /// overload (the width model cannot separate them) when overload
    /// tracing is on.
    fn trace_overload_replacement(f: &FuncIr, cands: &[FuncIr]) {
        if !crate::debug::TRACE_OVERLOAD.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let sig = |c: &FuncIr| {
            c.args.len() == f.args.len()
                && c.args.iter().map(|a| a.1).eq(f.args.iter().map(|a| a.1))
        };
        let is_stub = |c: &FuncIr| crate::ir::is_bodiless(&c.body);
        if is_stub(f) || !cands.iter().any(|c| sig(c) && !is_stub(c)) {
            return;
        }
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
                .chain(span_of(f))
                .collect::<Vec<_>>(),
        );
    }

    /// Take the registration slot: a spec stub is replaced by its body
    /// (name + arity match — the stub's widths are placeholders), and the
    /// body inherits the spec's interface defaults. Without a stub slot
    /// the body is a new overload and is appended.
    fn register_body_over_stub(f: FuncIr, cands: &mut Vec<FuncIr>) {
        match cands
            .iter()
            .position(|c| c.args.len() == f.args.len() && crate::ir::is_bodiless(&c.body))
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

    /// Merge a package's items into scope: all of them, or only `item`.
    /// Built-in type marks win (`or_insert`), so e.g. `std_logic` keeps the
    /// 1-bit scalar model even though ieee.std_logic_1164 declares it as a
    /// resolved 9-state subtype.
    /// With `force`, an instantiated package's items override existing ones
    /// (e.g. the generic package's own defaults that leaked into scope while
    /// it was lowered); otherwise built-ins and earlier bindings win.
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

    /// The unit-scoped map key for a subprogram declared in the current
    /// declarative region: `<unit>\u{1f}<name>` — one design unit per key
    /// (LRM 10.1: each declarative region is its own scope), so same-name
    /// functions of different units of one file stay distinct instead of
    /// collapsing into one candidate list (two architectures of one
    /// hierarchy each declaring `NORMALIZATION_SHIFT` made every call
    /// execute whichever body registered last). Empty scope (package
    /// lowering) keeps the bare key: package functions are design-wide
    /// via use clauses and their flat-pool names are bare.
    pub(super) fn unit_fn_key(&self, name: &str) -> String {
        if self.cur_scope.is_empty() {
            name.to_ascii_lowercase()
        } else {
            format!(
                "{}\u{1f}{}",
                self.cur_scope.to_ascii_lowercase(),
                name.to_ascii_lowercase()
            )
        }
    }

    /// Register a subprogram declared in the current unit (entity,
    /// architecture, process, or nested): its flat-pool name and map key
    /// carry the unit scope (see `unit_fn_key`), so runtime dispatch
    /// resolves the declaring unit's body. Returns the renamed FuncIr for
    /// the caller's `module.functions` push.
    pub(super) fn register_unit_func(&mut self, mut f: FuncIr) -> FuncIr {
        f.name = self.unit_fn_key(&f.name);
        self.register_func(f.clone());
        f
    }

    /// Candidates for a call to `name` from the current declarative scope,
    /// with the resolved map key: the current unit's key, then its
    /// ancestor-unit keys (the entity declarative part for an
    /// architecture body — the `ent/arch` scope's `/`-prefixes), then the
    /// design-wide bare key (packages merged by use clauses). `None`
    /// leaves the caller's non-function handling (builtins, signal
    /// indexing) in place.
    pub(super) fn func_cands(&self, name: &str) -> Option<(String, &Vec<FuncIr>)> {
        let lc = name.to_ascii_lowercase();
        let scope = self.cur_scope.to_ascii_lowercase();
        let mut unit = scope.as_str();
        loop {
            let key = format!("{}\u{1f}{}", unit, lc);
            if let Some(c) = self.funcs.get(&key) {
                return Some((key, c));
            }
            match unit.split_once('/') {
                Some((_, rest)) => unit = rest,
                None => break,
            }
        }
        // Entity-declared subprograms: an architecture body sees the entity's
        // declarative region (LRM 10.1). Those register under the entity's
        // own scope key — the FIRST '/'-segment of the arch's ent/arch scope
        // (the loop above walks trailing segments, so it never tries this).
        if let Some((ent, _)) = scope.split_once('/') {
            let key = format!("{}\u{1f}{}", ent, lc);
            if let Some(c) = self.funcs.get(&key) {
                return Some((key, c));
            }
        }
        let c = self.funcs.get(&lc)?;
        Some((lc, c))
    }

    /// Whether any subprogram candidate for `name` is visible from the
    /// current scope (see `func_cands`).
    pub(super) fn has_visible_fn(&self, name: &str) -> bool {
        self.func_cands(name).is_some()
    }

    /// Resolve a call name to the key its flat-pool entry carries:
    /// the visible candidate key (see `func_cands`) or the bare name.
    pub(super) fn resolved_fn_key(&self, name: &str) -> String {
        self.func_cands(name)
            .map(|(k, _)| k)
            .unwrap_or_else(|| name.to_ascii_lowercase())
    }
}
