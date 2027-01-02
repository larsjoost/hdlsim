//! Restricted volatile PCA support for direct and wrapped RNG calls.

use super::super::codegen::Codegen;
use super::super::{expr, funcall, real};
use super::Entry;
use hdl_ir::elab::Flat;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, ProcKind, Stmt};
use std::collections::BTreeSet;
use std::fmt::Write as _;

mod args;
use args::{known_actual, known_arg_binary_return, known_arg_tree, known_two_arg_binary_return};

pub(super) fn admit_flat(flat: &Flat) -> bool {
    let mut entries = Vec::new();
    for proc in &flat.procs {
        super::collect_entries(&proc.body, &mut entries);
    }
    admit(flat, &entries)
}

pub(super) fn admit(flat: &Flat, entries: &[Entry<'_>]) -> bool {
    if entries.is_empty()
        || !entries.iter().all(|entry| exact_rhs(flat, entry.rhs))
        || !flat.assigns.is_empty()
        || flat.procs.len() != 1
    {
        return false;
    }
    let proc = &flat.procs[0];
    proc.kind == ProcKind::Initial && straight_line(flat, &proc.body)
}

pub(super) fn exact_rhs(flat: &Flat, rhs: &Expr) -> bool {
    if let Expr::Call { name, args, shapes } = rhs {
        if shapes.is_empty() {
            if expr::is_random_call(name, args) {
                return true;
            }
            if expr::is_urandom_range_call(name, args)
                && urandom_bounds(args)
                    .is_some_and(|(lo, hi)| hi >= lo || crate::commands::run_options().aot_4state)
            {
                return true;
            }
        }
    }
    known_volatile_expr(flat, None, rhs, &mut BTreeSet::new()) || invalid_volatile_rhs(flat, rhs)
}

fn invalid_volatile_rhs(flat: &Flat, rhs: &Expr) -> bool {
    crate::commands::run_options().aot_4state
        && invalid_volatile_expr(flat, None, rhs, &mut BTreeSet::new())
}

fn known_volatile_expr(
    flat: &Flat,
    caller: Option<usize>,
    rhs: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    match rhs {
        Expr::Un {
            op: UnOp::BNot | UnOp::Neg | UnOp::Pos,
            e,
        } => known_volatile_expr(flat, caller, e, visiting),
        Expr::Un { op, e } if funcall::is_unit_result(*op) => {
            volatile_width(flat, caller, e) <= 64 && known_volatile_expr(flat, caller, e, visiting)
        }
        Expr::Bin { op, l, r } => known_binary_expr(flat, caller, *op, l, r, visiting),
        Expr::Call { name, args, shapes } => {
            known_volatile_call(flat, caller, name, args, shapes, visiting)
        }
        _ => false,
    }
}

fn known_volatile_call(
    flat: &Flat,
    caller: Option<usize>,
    name: &str,
    args: &[Expr],
    shapes: &[hdl_ir::ShapeBind],
    visiting: &mut BTreeSet<usize>,
) -> bool {
    if !shapes.is_empty() {
        return false;
    }
    if expr::is_random_call(name, args) {
        return true;
    }
    if expr::is_urandom_range_call(name, args) {
        return urandom_bounds(args).is_some_and(|(lo, hi)| hi >= lo);
    }
    let Some(index) = resolve_call(flat, caller, name, args) else {
        return false;
    };
    known_volatile_function(flat, caller, index, args, visiting)
}

fn known_binary_expr(
    flat: &Flat,
    caller: Option<usize>,
    op: BinOp,
    l: &Expr,
    r: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    if !matches!(
        op,
        BinOp::BAnd
            | BinOp::BOr
            | BinOp::BXor
            | BinOp::BXnor
            | BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Pow
            | BinOp::Div
            | BinOp::Mod
            | BinOp::Shl
            | BinOp::Shr
            | BinOp::Sar
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
    ) || volatile_width(flat, caller, l) != volatile_width(flat, caller, r)
        || (op == BinOp::Sar && !known_sar_expr_width(flat, caller, l))
        || (op == BinOp::Pow && volatile_width(flat, caller, l) > 64)
        || (funcall::is_comparison(op) && volatile_width(flat, caller, l) > 64)
    {
        return false;
    }
    match (l, r) {
        (Expr::Lit(value), _) if known_binary_literal(op, value, false) => {
            known_volatile_expr(flat, caller, r, visiting)
        }
        (_, Expr::Lit(value)) if known_binary_literal(op, value, true) => {
            known_volatile_expr(flat, caller, l, visiting)
        }
        _ if known_binary_sides(flat, caller, op, l, r) => {
            known_volatile_expr(flat, caller, l, visiting)
                && known_volatile_expr(flat, caller, r, visiting)
        }
        _ => false,
    }
}

fn known_binary_sides(flat: &Flat, caller: Option<usize>, op: BinOp, l: &Expr, r: &Expr) -> bool {
    known_two_sided(op)
        || (matches!(op, BinOp::Shl | BinOp::Shr)
            && !matches!(l, Expr::Lit(_))
            && !matches!(r, Expr::Lit(_))
            && volatile_width(flat, caller, l) <= 64)
}

fn known_two_sided(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::BAnd
            | BinOp::BOr
            | BinOp::BXor
            | BinOp::BXnor
            | BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
    )
}

fn known_binary_literal(op: BinOp, value: &hdl_ir::Value, right: bool) -> bool {
    let right_only = matches!(
        op,
        BinOp::Div | BinOp::Mod | BinOp::Pow | BinOp::Shl | BinOp::Shr | BinOp::Sar
    );
    if !value.is_known() || value.real || (right_only && !right) {
        return false;
    }
    !matches!(op, BinOp::Div | BinOp::Mod) || value.bits().contains(&hdl_ir::value::V1)
}

fn known_sar_expr_width(flat: &Flat, caller: Option<usize>, e: &Expr) -> bool {
    let width = volatile_width(flat, caller, e);
    width <= 64 || (caller.is_none() && width <= 128)
}

fn volatile_width(flat: &Flat, caller: Option<usize>, e: &Expr) -> usize {
    match caller {
        Some(index) => {
            let function = &flat.functions[index];
            funcall::func_expr_width(e, &function.slots, Some((flat, index)))
        }
        None => expr::expr_width(flat, e),
    }
}

fn invalid_volatile_expr(
    flat: &Flat,
    caller: Option<usize>,
    rhs: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    match rhs {
        Expr::Un { op: UnOp::BNot, e } => invalid_volatile_expr(flat, caller, e, visiting),
        Expr::Call { name, args, shapes } => {
            if !shapes.is_empty() {
                return false;
            }
            if expr::is_urandom_range_call(name, args) {
                return urandom_bounds(args).is_some_and(|(lo, hi)| hi < lo);
            }
            let Some(index) = resolve_call(flat, caller, name, args) else {
                return false;
            };
            invalid_volatile_function(flat, caller, index, args, visiting)
        }
        _ => false,
    }
}

fn invalid_volatile_function(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    visiting: &mut BTreeSet<usize>,
) -> bool {
    if !visiting.insert(index) {
        return false;
    }
    let invalid = flat.functions.get(index).is_some_and(|function| {
        funcall::supported_function(flat, index)
            && function.slots.len() == function.arity + 1
            && function.hidden.is_empty()
            && function.dyn_locals.is_empty()
            && function.uplevel.is_empty()
            && args.len() == function.arity
            && return_rhs(&function.body).is_some_and(|rhs| {
                invalid_return(flat, caller, index, function.arity, args, rhs, visiting)
            })
    });
    visiting.remove(&index);
    invalid
}

fn invalid_return(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    arity: usize,
    args: &[Expr],
    rhs: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    match (arity, rhs) {
        (_, Expr::Un { op: UnOp::BNot, e }) => {
            invalid_return(flat, caller, index, arity, args, e, visiting)
        }
        (0, Expr::Call { .. }) => invalid_volatile_expr(flat, Some(index), rhs, visiting),
        (1, Expr::Sig(1)) => {
            visiting.remove(&index);
            let invalid = invalid_volatile_expr(flat, caller, &args[0], visiting);
            visiting.insert(index);
            invalid
        }
        _ => false,
    }
}

fn known_volatile_function(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    visiting: &mut BTreeSet<usize>,
) -> bool {
    if !visiting.insert(index) {
        return false;
    }
    let known = flat.functions.get(index).is_some_and(|function| {
        funcall::supported_function(flat, index)
            && function.slots.len() == function.arity + 1
            && function.hidden.is_empty()
            && function.dyn_locals.is_empty()
            && function.uplevel.is_empty()
            && args.len() == function.arity
            && return_rhs(&function.body).is_some_and(|rhs| {
                known_return(flat, caller, index, function.arity, args, rhs, visiting)
            })
    });
    visiting.remove(&index);
    known
}

fn known_return(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    arity: usize,
    args: &[Expr],
    rhs: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    match (arity, rhs) {
        (
            _,
            Expr::Un {
                op: UnOp::BNot | UnOp::Neg | UnOp::Pos,
                e,
            },
        ) => known_return(flat, caller, index, arity, args, e, visiting),
        (_, Expr::Un { op, e }) if funcall::is_unit_result(*op) => {
            let function = &flat.functions[index];
            (arity != 1 || volatile_width(flat, caller, &args[0]) == function.slots[1])
                && funcall::func_expr_width(e, &function.slots, Some((flat, index))) <= 64
                && known_return(flat, caller, index, arity, args, e, visiting)
        }
        (0, Expr::Call { .. }) => known_volatile_expr(flat, Some(index), rhs, visiting),
        (1, Expr::Sig(1)) => known_actual(flat, caller, index, &args[0], visiting),
        (_, Expr::Bin { .. }) => known_binary_return(flat, caller, index, args, rhs, visiting),
        _ => false,
    }
}

fn known_binary_return(
    flat: &Flat,
    caller: Option<usize>,
    index: usize,
    args: &[Expr],
    rhs: &Expr,
    visiting: &mut BTreeSet<usize>,
) -> bool {
    let Expr::Bin { op, l, r } = rhs else {
        return false;
    };
    if !matches!(
        *op,
        BinOp::BAnd
            | BinOp::BOr
            | BinOp::BXor
            | BinOp::BXnor
            | BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Pow
            | BinOp::Div
            | BinOp::Mod
            | BinOp::Shl
            | BinOp::Shr
            | BinOp::Sar
            | BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
    ) {
        return false;
    }
    let function = &flat.functions[index];
    let context = Some((flat, index));
    if funcall::func_expr_width(l, &function.slots, context)
        != funcall::func_expr_width(r, &function.slots, context)
    {
        return false;
    }
    match function.arity {
        0 => known_binary_expr(flat, Some(index), *op, l, r, visiting),
        1 => known_arg_binary_return(flat, caller, index, args, rhs, visiting),
        2 => known_two_arg_binary_return(flat, caller, index, args, rhs, visiting),
        _ => known_arg_tree(flat, caller, index, args, rhs, visiting),
    }
}

fn return_rhs(mut stmt: &Stmt) -> Option<&Expr> {
    loop {
        match stmt {
            Stmt::Spanned { inner, .. } => stmt = inner,
            Stmt::Block(stmts) if stmts.len() == 1 => stmt = &stmts[0],
            Stmt::Assign {
                lhs: Expr::Sig(0),
                rhs,
                nba: false,
            } => return Some(rhs),
            _ => return None,
        }
    }
}

fn resolve_call(flat: &Flat, caller: Option<usize>, name: &str, args: &[Expr]) -> Option<usize> {
    let arg_real = |arg: &Expr| {
        if let Some(index) = caller {
            let function = &flat.functions[index];
            funcall::real::expr_is_real(Some((flat, index)), function, arg)
        } else {
            real::expr_is_real(flat, arg)
        }
    };
    match caller {
        Some(index) => funcall::lookup::resolve_callee(flat, name, args, &arg_real, index),
        None => funcall::lookup::resolve_call(flat, name, args, &arg_real),
    }
}

fn urandom_bounds(args: &[Expr]) -> Option<(i64, i64)> {
    match args {
        [hi] => Some((0, literal_bound(hi)?)),
        [lo, hi] => Some((literal_bound(lo)?, literal_bound(hi)?)),
        _ => None,
    }
}

fn literal_bound(arg: &Expr) -> Option<i64> {
    let Expr::Lit(value) = arg else {
        return None;
    };
    if !value.is_known() || value.real {
        return None;
    }
    Some(value.to_u64()? as i64)
}

fn straight_line(flat: &Flat, stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Block(stmts) => stmts.iter().all(|stmt| straight_line(flat, stmt)),
        Stmt::Spanned { inner, .. } | Stmt::Delay { stmt: inner, .. } => straight_line(flat, inner),
        Stmt::ProcContAssign {
            lhs: Expr::Sig(_),
            rhs,
        } => exact_rhs(flat, rhs),
        Stmt::Deassign {
            lhs: Expr::Sig(_), ..
        }
        | Stmt::Null => true,
        Stmt::SysCall { name, args, shapes } => {
            shapes.is_empty()
                && allowed_syscall(name)
                && args
                    .iter()
                    .all(|arg| matches!(arg, Expr::Lit(_) | Expr::Sig(_)))
        }
        _ => false,
    }
}

fn allowed_syscall(name: &str) -> bool {
    ["display", "write", "finish"]
        .iter()
        .any(|allowed| name.eq_ignore_ascii_case(allowed))
}

impl Codegen<'_> {
    pub(in super::super) fn emit_direct_volatile_registration_x(
        &mut self,
        lhs: &Expr,
        rhs: &Expr,
        pad: &str,
    ) {
        if !self.pca.has_direct_volatile()
            || !self.aot_4state()
            || !invalid_volatile_rhs(self.flat, rhs)
        {
            return;
        }
        let Expr::Sig(sid) = lhs else {
            return;
        };
        let width = self.sig_total_width(*sid);
        let x_mask = self.direct_volatile_x_mask(rhs, width);
        writeln!(self.out, "{pad}self.sig_x[{sid}] = {x_mask};")
            .expect("write to String is infallible");
    }

    fn direct_volatile_x_mask(&self, rhs: &Expr, width: usize) -> String {
        let ty = self.ty;
        if invalid_volatile_rhs(self.flat, rhs) {
            if width >= 128 {
                format!("{ty}::MAX")
            } else {
                format!("{}{ty}", (1u128 << width) - 1)
            }
        } else {
            format!("0{ty}")
        }
    }

    pub(in super::super) fn emit_direct_volatile_eval_entry(&mut self, entry: Entry<'_>) {
        let Some(index) = entry.active else {
            return;
        };
        let rhs = self.gen_expr(entry.rhs);
        let width = self.sig_total_width(entry.sid);
        let value = if width < 128 {
            let mask = (1u128 << width) - 1;
            format!("({rhs}) & {mask}")
        } else {
            rhs
        };
        let sid = entry.sid;
        let x_mask = self.direct_volatile_x_mask(entry.rhs, width);
        writeln!(self.out, "        if self.pca_active[{index}] {{")
            .expect("write to String is infallible");
        writeln!(self.out, "            let pca_value = {value};")
            .expect("write to String is infallible");
        let condition = if self.aot_4state() {
            format!("self.sig[{sid}] != pca_value || self.sig_x[{sid}] != ({x_mask})")
        } else {
            format!("self.sig[{sid}] != pca_value")
        };
        writeln!(self.out, "            if {condition} {{").expect("write to String is infallible");
        self.emit_direct_volatile_update(sid, &x_mask);
        writeln!(self.out, "            }}").expect("write to String is infallible");
        writeln!(self.out, "        }}").expect("write to String is infallible");
    }

    fn emit_direct_volatile_update(&mut self, sid: u32, x_mask: &str) {
        self.emit_edge_capture(sid, "                ");
        writeln!(
            self.out,
            "                self.sig_prev[{sid}] = self.sig[{sid}];"
        )
        .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, "                ");
        writeln!(self.out, "                self.sig[{sid}] = pca_value;")
            .expect("write to String is infallible");
        if self.aot_4state() {
            writeln!(self.out, "                self.sig_x[{sid}] = {x_mask};")
                .expect("write to String is infallible");
        }
        writeln!(self.out, "                changed = true;")
            .expect("write to String is infallible");
    }

    fn emit_direct_volatile_report_hint(&mut self, pad: &str) {
        let hint = crate::commands::internal_error_report_hint();
        writeln!(self.out, "{pad}        eprintln!({hint:?});")
            .expect("write to String is infallible");
    }

    pub(in super::super) fn emit_direct_volatile_assigns(&mut self, pad: &str) {
        writeln!(self.out, "{pad}loop {{").expect("write to String is infallible");
        writeln!(self.out, "{pad}    let mut any = false;").expect("write to String is infallible");
        writeln!(self.out, "{pad}    let mut settled = false;")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}    for _ in 0..10000 {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}        if self.eval_assigns() {{ any = true; }} else {{ settled = true; break; }}"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{pad}    }}").expect("write to String is infallible");
        writeln!(self.out, "{pad}    if !settled {{").expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}        println!(\"[error] error: combinational loop detected at t={{}} — continuous assignments never settle (a signal's value feeds back into its own RHS with no clock in between); simulation stopped\", Self::hdl_time(self.time));"
        )
        .expect("write to String is infallible");
        self.emit_direct_volatile_report_hint(pad);
        writeln!(self.out, "{pad}        self.exit_code = 1;")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}        return false;").expect("write to String is infallible");
        writeln!(self.out, "{pad}    }}").expect("write to String is infallible");
        writeln!(self.out, "{pad}    if !any {{ break; }}").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }
}
