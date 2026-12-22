//! Function-local constant declarations: the subprogram declarative
//! part's `constant n : t := init;` lowering. Split out of
//! `decls/constant.rs` (the package/architecture const family) to keep
//! both modules at their standards baseline.

use super::*;
use crate::vhdl_lower::slots::FnLocalDecls;

/// Resolved type shape of a function-local constant (for the runtime-slot
/// fallback SignalIr).
struct FnLocalShape {
    width: usize,
    signed: bool,
    real: bool,
}

/// Parsed header of a function-local constant declaration: the declared
/// names, the type mark, the constraint (whole-tail `find` form — kept
/// distinct from the type-part-only scan in `parse_const_decl`), and the
/// initializer (see `parse_const_decl` for the `:=` handling).
struct FnConstParse {
    names: Vec<String>,
    type_mark: Option<SyntaxNode>,
    constraint: Option<SyntaxNode>,
    init: Option<SyntaxNode>,
}

impl<'a> Lower<'a> {
    /// Function-local constant declaration. If the initializer is
    /// const-evalable it is bound in `consts` like a package-level constant.
    /// Otherwise (e.g. `constant msb := min(arg'length, size) - 1;` in
    /// std_logic_arith — valid VHDL, ModelSim accepts it) the constant gets a
    /// runtime slot and the initializer is evaluated on every call: the
    /// lowered initializer is handed back in `pending` so the caller can
    /// prepend `slot := init;` assignments to the function body. No warning:
    /// the value is legitimately dynamic, not a degraded construct.
    pub(in crate::vhdl_lower) fn lower_fn_local_constant(
        &mut self,
        d: &SyntaxNode,
        fd: &mut FnLocalDecls,
    ) {
        let Some(p) = self.parse_fn_const_decl(d) else {
            return;
        };
        let env = self.consts.clone();
        let type_mark = p.type_mark.as_ref();
        let constraint = p.constraint.as_ref();
        let (width, signed, _, real) = type_mark
            .map(|tm| self.resolve_type(tm, constraint, d.span()))
            .unwrap_or((32, false, None, false));
        let shape = FnLocalShape {
            width,
            signed,
            real,
        };
        if let Some(tm) = type_mark {
            let tn = self.text(tm).to_ascii_lowercase();
            for n in &p.names {
                self.const_types.insert(n.to_ascii_lowercase(), tn.clone());
                fd.local_types.push((n.clone(), self.kw(tm)));
            }
        }
        // Inline array constraint: record the object's shape (dims +
        // directions) the same way declaration-level constants do, so
        // index/slice addressing of a local constant remaps too.
        self.record_const_shapes(type_mark, constraint, &p.names);
        let Some(init) = p.init else {
            for n in &p.names {
                Rc::make_mut(&mut self.consts)
                    .insert(n.to_ascii_lowercase(), Value::x(width.max(1)));
            }
            return;
        };
        let saved_str = self.str_ctx;
        self.str_ctx = type_mark.is_some_and(|tm| self.string_typed(tm));
        let ex = match type_mark {
            Some(tm) if init.kind() == SyntaxKind::Aggregate => {
                self.const_agg_expr(&init, tm, constraint, &env, d.span())
            }
            _ => self.lower_expr(&init, &env),
        };
        self.str_ctx = saved_str;
        match self.ce_env(&ex, &env) {
            Some(v) => self.fn_local_bind_folded(&v, &p.names, d),
            None => self.fn_local_bind_dynamic(
                &ex,
                &p.names,
                d,
                shape,
                type_mark.map(|tm| self.kw(tm)).as_deref(),
                fd,
            ),
        }
    }

    /// Parse a function-local constant declaration header (see
    /// [`FnConstParse`]).
    fn parse_fn_const_decl(&self, d: &SyntaxNode) -> Option<FnConstParse> {
        let kids = real_children(d);
        let colon = kids
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == ":")?;
        let names: Vec<String> = kids[..colon]
            .iter()
            .filter(|k| k.kind() == SyntaxKind::Name)
            .map(|k| self.text(k))
            .collect();
        let type_mark = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Name)
            .cloned();
        let constraint = kids[colon + 1..]
            .iter()
            .find(|k| k.kind() == SyntaxKind::Range)
            .cloned();
        let eq = kids[colon + 1..]
            .iter()
            .position(|k| k.kind() == SyntaxKind::Punct && self.text(k) == "=");
        let init = match eq {
            Some(e) => kids[colon + 1 + e + 1..]
                .iter()
                .find(|k| is_expr_node(k.kind()))
                .cloned(),
            None => kids[colon + 1..]
                .iter()
                .find(|k| is_expr_node(k.kind()) && k.kind() != SyntaxKind::Name)
                .cloned(),
        };
        Some(FnConstParse {
            names,
            type_mark,
            constraint,
            init,
        })
    }

    /// Bind a const-evalable function-local constant (like a package-level
    /// one, tagged "local" in the dump).
    fn fn_local_bind_folded(&mut self, v: &Value, names: &[String], d: &SyntaxNode) {
        for n in names {
            Rc::make_mut(&mut self.consts).insert(n.to_ascii_lowercase(), v.clone());
            let status = if v.is_known() { "ok" } else { "x" };
            self.dump_const(n, "local", d.span(), status, v);
        }
    }

    /// Bind a dynamic function-local constant: a runtime slot per name, the
    /// initializer re-evaluated on every call via the pending
    /// `slot := init` assignments.
    fn fn_local_bind_dynamic(
        &mut self,
        ex: &Expr,
        names: &[String],
        d: &SyntaxNode,
        shape: FnLocalShape,
        ty_mark: Option<&str>,
        fd: &mut FnLocalDecls,
    ) {
        for n in names {
            let id = fd.slots.len() as SigId;
            fd.slots.push((n.clone(), shape.width.max(1)));
            self.names.insert(n.clone(), id);
            // Declare-time record typing: the map pass runs only after the
            // declarative part, but a later declarative item selects this
            // constant's fields (see `map_slot_records_one`).
            if let Some(tn) = ty_mark {
                self.map_slot_records_one(id, tn);
            }
            fd.locals.push(SignalIr {
                name: n.clone(),
                width: shape.width.max(1),
                kind: if shape.real {
                    SigKind::Real
                } else {
                    SigKind::Wire
                },
                init: None,
                mem: None,
                signed: shape.signed,
                origin: crate::ir::SignalOrigin::Normal,
                res_fn: None,
                dims: Vec::new(),
            });
            // Not bound in `consts`: expression uses resolve through
            // `names` to the runtime slot (consts are checked first in
            // lower_expr's env), and const contexts fall back to the
            // default width silently — the real value is computed per
            // call.
            fd.pending_const_inits.push((id, ex.clone()));
            fd.dyn_const_inits.insert(id, ex.clone());
            self.dump_const(
                n,
                "local",
                d.span(),
                "dynamic",
                &Value::x(shape.width.max(1)),
            );
        }
    }
}
