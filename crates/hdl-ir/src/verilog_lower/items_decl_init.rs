//! Declaration-initializer lowering (`wire b = a;`, `reg r = 0;`, `new(...)`),
//! split out of `items.rs` to keep every file at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Apply init values from a declaration (names/widths were pre-registered).
    pub(super) fn lower_decl_init(
        &mut self,
        module: &mut ModuleIr,
        d: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let kids = real_children(d);
        let mut i = 1;
        while i < kids.len() {
            if kids[i].kind() == SyntaxKind::Name {
                let name = self.text(&kids[i]);
                i = self.decl_init_one(module, &kids, i, &name, env);
            } else {
                i += 1;
            }
        }
    }

    /// Handle one declared name at `i`; returns the next scan index.
    fn decl_init_one(
        &mut self,
        module: &mut ModuleIr,
        kids: &[SyntaxNode],
        i: usize,
        name: &str,
        env: &HashMap<String, Value>,
    ) -> usize {
        // Optional memory dimension(s) after the name: `reg [7:0] mem [0:255]`,
        // multi-dimensional `m [0:1][0:3]` — the depth is the product.
        let mut j = i + 1;
        while kids.get(j).is_some_and(|k| k.kind() == SyntaxKind::Range) {
            j += 1;
        }
        if j > i + 1 {
            self.decl_init_mem(module, &kids[i + 1..j], name, env);
            return j;
        }
        // Optional `= expr` after the name.
        if kids.get(i + 1).is_some_and(|k| self.text(k) == "=") {
            if let Some(e) = kids.get(i + 2) {
                // A NET declaration assignment (`wire b = a;`) is a
                // continuous driver, not an initial value — the RHS may
                // name another signal.
                let is_net = kids
                    .iter()
                    .find(|k| k.kind() == SyntaxKind::Ident)
                    .is_some_and(|k| {
                        matches!(
                            self.text(k).as_str(),
                            "wire"
                                | "tri"
                                | "tri0"
                                | "tri1"
                                | "trireg"
                                | "wand"
                                | "wor"
                                | "triand"
                                | "tri or"
                                | "supply0"
                                | "supply1"
                        )
                    });
                if let Some(step) = self.decl_init_assign(module, kids, name, e, env, is_net) {
                    return i + step;
                }
            }
        }
        i + 1
    }

    /// Record the memory depth of the declared name: the product over all
    /// unpacked ranges (`m [0:1][0:3]` → 8), flattened at index time.
    fn decl_init_mem(
        &mut self,
        module: &mut ModuleIr,
        ranges: &[SyntaxNode],
        name: &str,
        env: &HashMap<String, Value>,
    ) {
        let depth: usize = ranges.iter().map(|r| self.range_depth(r, env)).product();
        if let Some(id) = self.sig_id(name) {
            module.signals[id as usize].mem = Some(depth);
        }
    }

    /// The `= expr` value: `new(...)` constructor or a constant-folded init.
    /// Returns the scan step (3) when consumed, `None` to fall through.
    fn decl_init_assign(
        &mut self,
        module: &mut ModuleIr,
        dk: &[SyntaxNode],
        name: &str,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        is_net: bool,
    ) -> Option<usize> {
        if e.kind() == SyntaxKind::Allocator {
            self.decl_init_new(module, dk, name, e, env);
            return Some(3);
        }
        if is_expr_node(e.kind()) {
            self.decl_init_expr(module, name, e, env, is_net);
            return Some(3);
        }
        None
    }

    /// `C c = new(args);` — emit a one-shot initial process performing the
    /// `$new` call (see the extracted comment block below).
    fn decl_init_new(
        &mut self,
        module: &mut ModuleIr,
        dk: &[SyntaxNode],
        name: &str,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        // `C c = new(args);` — runtime constructor: emit a
        // one-shot initial process performing the $new call.
        let cn = self
            .decl_type_name(dk)
            .and_then(|t| self.types.get(&t).cloned())
            .and_then(|td| match td.kind {
                TypeKind::Class(cn) => Some(cn),
                _ => None,
            });
        if let (Some(cn), Some(id)) = (cn, self.sig_id(name)) {
            let mut args = vec![Expr::Sig(id)];
            args.extend(
                real_children(e)
                    .iter()
                    .filter(|k| is_expr_node(k.kind()))
                    .map(|k| self.lower_expr(k, env)),
            );
            module.processes.push(ProcessIr {
                kind: ProcKind::Initial,
                sens: Sens::List(Vec::new()),
                body: Stmt::SysCall {
                    name: format!("$new::{}", cn),
                    args,
                    shapes: Vec::new(),
                },
                label: String::new(),
                origin: format!("{} = new(...)", name),
                gen_scope: self.gen_path.join("."),
                initial: true,
            });
        }
    }

    /// A plain expression init: constant-fold it into the signal slot.
    fn decl_init_expr(
        &mut self,
        module: &mut ModuleIr,
        name: &str,
        e: &SyntaxNode,
        env: &HashMap<String, Value>,
        is_net: bool,
    ) {
        let expr = self.lower_expr(e, env);
        if let Some(id) = self.sig_id(name) {
            if is_net {
                module.assigns.push(crate::ir::AssignIr {
                    lhs: crate::ir::Expr::Sig(id),
                    rhs: expr,
                    at: Some(crate::debug::span_loc(e.span(), self.db)),
                });
                return;
            }
            let w = module.signals[id as usize].width.max(1);
            module.signals[id as usize].init = const_eval(&expr, env).map(|v| v.resize(w));
        }
    }
}
