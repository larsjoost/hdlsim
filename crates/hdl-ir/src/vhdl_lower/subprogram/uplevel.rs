//! The subprogram body's uplevel-reference pre-pass: a body reference to
//! an enclosing scope's object whose flat id falls inside the subprogram's
//! frame would address one of the frame's own cells (slot ids alias the
//! flat id space — see `install_fn_slots`), so each referenced object gets
//! a shadow slot the kernel seeds at call time and forwards writes back
//! from (`FuncIr::uplevel`).
//!
//! Split out of `subprogram.rs` to keep it at its standards baseline.

use super::super::*;

impl Lower<'_> {
    /// Pre-pass a body's statements for uplevel references (LRM 1076
    /// §10.5): allocate a shadow slot per referenced enclosing object,
    /// bind the name to it in `self.names` (innermost — the body resolves
    /// it naturally), and return the (shadow id, enclosing flat id) pairs
    /// for `FuncIr::uplevel`. The frame is
    /// `[ret] + formals + hidden + shadows + statement extras`, so the
    /// shadow set covers every referenced flat id below the final frame
    /// length — to a fixed point, because each shadow widens the frame.
    /// Ids at or above it need no shadow: the frame never covers them and
    /// the body's references address the flat signal directly. Walking
    /// `Name` nodes and taking the leading bare segment keeps labels,
    /// keywords, and literals out; objects already visible in `self.names`
    /// (own formals/locals, loop variables) and procedure/function names
    /// (not in `names`) are skipped. References inside nested subprogram
    /// bodies resolve through their own scope when those bodies lower; the
    /// dead shadows this walk may allocate for them are harmless.
    pub(super) fn capture_uplevel(
        &mut self,
        stmt_nodes: &[SyntaxNode],
        base: usize,
    ) -> Vec<(SigId, SigId)> {
        // Distinct referenced flat ids, first-occurrence order.
        let mut found: Vec<SigId> = Vec::new();
        for st in stmt_nodes {
            self.collect_uplevel_names(st, &mut found);
        }
        // Statement-region extras: one for-loop variable per `for` (see
        // `fresh_for_var`); they allocate above the shadows.
        let mut extras = 0;
        for st in stmt_nodes {
            extras += Self::count_for_loops(st);
        }
        // Fixed point: shadow every referenced flat id below the final
        // frame length (each shadow widens the frame by one slot).
        let mut shadows: Vec<SigId> = Vec::new();
        loop {
            let frame_len = base + extras + shadows.len();
            let next: Vec<SigId> = found
                .iter()
                .copied()
                .filter(|r| (*r as usize) < frame_len)
                .collect();
            let done = next.len() == shadows.len();
            shadows = next;
            if done {
                break;
            }
        }
        // Allocate the shadow slots, carry the original's per-id resolution
        // metadata (a shadow cell holds the same bits, so every entry the
        // expression lowering consults mirrors the original's), and bind
        // the name for the body's resolution.
        let mut refs = Vec::with_capacity(shadows.len());
        for real in shadows {
            let root = self.uplevel_root_name(real);
            let id = (self.extra_base + self.extra_signals.len()) as SigId;
            let w = self.sig_width.get(&real).copied().unwrap_or(1).max(1);
            self.extra_signals.push(SignalIr {
                name: format!("{}{}", crate::internal_names::UPLEVEL_PREFIX, root),
                width: w,
                kind: SigKind::Wire,
                init: None,
                mem: None,
                signed: self.sig_signed.get(&real).copied().unwrap_or(false),
                origin: crate::ir::SignalOrigin::Hidden,
                res_fn: None,
                dims: self.sig_dims.get(&real).cloned().unwrap_or_default(),
            });
            self.copy_obj_meta(real, id);
            self.sig_width.insert(id, w);
            self.names.insert(root, id);
            refs.push((id, real));
        }
        refs
    }

    /// The source name of an uplevel object, for the shadow slot's
    /// `__up_<name>` marker: the first enclosing-scope binding that maps
    /// to `real`.
    fn uplevel_root_name(&self, real: SigId) -> String {
        for scope in self.names_stack.iter().rev() {
            if let Some((n, _)) = scope.iter().find(|(_, v)| **v == real) {
                return n.clone();
            }
        }
        String::new()
    }

    /// Collect the distinct uplevel flat ids a statement subtree
    /// references (see `capture_uplevel`).
    fn collect_uplevel_names(&mut self, n: &SyntaxNode, out: &mut Vec<SigId>) {
        if n.kind() == SyntaxKind::Name {
            let t = self.text(n).to_ascii_lowercase();
            let root: String = t
                .chars()
                .take_while(|c| *c == '_' || c.is_alphanumeric())
                .collect();
            if !root.is_empty() && !self.has_name(&root) {
                if let Some(real) = self.uplevel_flat_id(&root) {
                    if !out.contains(&real) {
                        out.push(real);
                    }
                }
            }
        }
        for c in n.children() {
            self.collect_uplevel_names(&c, out);
        }
    }

    /// Statement-region `for` loops in a subtree: each allocates one
    /// for-loop variable slot (`fresh_for_var`).
    fn count_for_loops(n: &SyntaxNode) -> usize {
        let own = (n.kind() == SyntaxKind::For) as usize;
        own + n
            .children()
            .map(|c| Self::count_for_loops(&c))
            .sum::<usize>()
    }

    /// Whether `name` is visible in the body's OWN scope (`self.names`,
    /// case-insensitive like the resolution itself).
    fn has_name(&self, name: &str) -> bool {
        self.names.contains_key(name) || self.names.keys().any(|k| k.eq_ignore_ascii_case(name))
    }

    /// The enclosing flat id `name` resolves to through `names_stack`
    /// (innermost first, case-insensitive), or `None` when only own-scope
    /// or package/type resolution applies.
    fn uplevel_flat_id(&self, name: &str) -> Option<SigId> {
        for scope in self.names_stack.iter().rev() {
            if let Some(id) = scope.get(name).copied() {
                return Some(id);
            }
            if let Some((_, id)) = scope.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)) {
                return Some(*id);
            }
        }
        None
    }

    /// Copy one object's per-id lowering metadata to another id (a shadow
    /// slot mirroring the original): every id-keyed map the expression
    /// lowering consults. Entries absent on the source stay absent — the
    /// fallbacks apply as they would to the original.
    fn copy_obj_meta(&mut self, from: SigId, to: SigId) {
        macro_rules! cp {
            ($m:expr) => {
                if let Some(v) = $m.get(&from).cloned() {
                    $m.insert(to, v);
                }
            };
        }
        cp!(self.sig_signed);
        cp!(self.sig_asc);
        cp!(self.sig_class);
        cp!(self.sig_rec);
        cp!(self.sig_rec_layout);
        cp!(self.sig_type);
        cp!(self.sig_elem);
        cp!(self.sig_elem_rec);
        cp!(self.sig_elem_arr);
        cp!(self.sig_arr_type);
        cp!(self.sig_elem_asc);
        cp!(self.sig_elem_dims);
        cp!(self.sig_dims);
        cp!(self.sig_index_enums);
        cp!(self.sig_dynw);
    }
}
