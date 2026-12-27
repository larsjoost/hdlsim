//! Width proofs for runtime function slots and call-site expressions.

use super::func_expr_width;
use super::reject;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::Expr;

pub(super) fn slots_ok(f: &FlatFunc) -> bool {
    f.ret_width <= 128
        && f.slots
            .iter()
            .skip(1)
            .take(f.arity)
            .all(|&w| w > 0 && w <= 128)
        && f.slots.iter().skip(f.arity + 1).all(|&w| w > 0 && w <= 128)
}

pub(super) fn has_wide_slots(f: &FlatFunc) -> bool {
    f.slots.iter().any(|&width| width > 64)
}

pub(super) fn expr_ok(flat: Option<(&Flat, usize)>, expr: &Expr, f: &FlatFunc) -> bool {
    let strict = f.ret_width > 64 || contains_wide_call(flat, expr);
    if !has_wide_slots(f) && !strict {
        return true;
    }
    all_expr(expr, &mut |node| func_node_ok(flat, node, f, strict))
}

fn func_node_ok(flat: Option<(&Flat, usize)>, expr: &Expr, f: &FlatFunc, strict: bool) -> bool {
    // An aggregate field select is a bit extract of one slot: allowed in
    // both proofs when the bounds are literal and inside the slot. The
    // interpreter executes the same extract, and a recorded real field
    // classifies real (real::expr_is_real).
    if let Expr::Sel { e, msb, lsb } = expr {
        if field_sel_ok(f, e, msb, lsb) {
            return true;
        }
    }
    // Real-typed nodes ride the f64 pipeline (`gen_operand_f64` /
    // `gen_bin_real`): every op emits native f64 arithmetic over 64-bit
    // IEEE-754 patterns, never the chunked u128 path the wide proof
    // bans, so the width and shape bans don't apply — including the
    // width ban itself, which a real-typed node cannot satisfy (its
    // bit pattern lives in the real slot model, not an integer width).
    // Realness itself is established by the classifier from the recorded
    // real ranges.
    let real = super::real::expr_is_real(flat, f, expr);
    if real {
        return true;
    }
    let width = func_expr_width(expr, &f.slots, flat);
    if width == 0 || width > 128 {
        reject::note_detail(
            super::lookup::display_name(&f.name),
            format!(
                "wide-proof reject: {} has no admissible width ({width})",
                reject::expr_kind(expr)
            ),
        );
        return false;
    }
    if let Some(verdict) = value_gate(flat, expr, f, width) {
        return verdict;
    }
    if let Some(verdict) = op_family_gate(flat, expr, f, width) {
        return verdict;
    }
    if strict {
        if strict_shape_ok(expr) {
            return true;
        }
        reject::note_detail(
            super::lookup::display_name(&f.name),
            format!(
                "wide-proof reject: {} outside the strict wide shape proof",
                expr_kind_detail(expr)
            ),
        );
        return false;
    }
    if legacy_shape_ok(expr) {
        return true;
    }
    reject::note_detail(
        super::lookup::display_name(&f.name),
        format!(
            "wide-proof reject: {} outside the legacy wide shape proof",
            expr_kind_detail(expr)
        ),
    );
    false
}

/// Width-independent value gates: an explicit all-X literal diverges
/// (the interpreter propagates X, the AOT is 2-state) and a shift
/// amount wider than 64 bits truncates in the interpreter's u64
/// reading. `Some(verdict)` = the gate decided the node.
fn value_gate(
    flat: Option<(&Flat, usize)>,
    expr: &Expr,
    f: &FlatFunc,
    width: usize,
) -> Option<bool> {
    if let Expr::Lit(value) = expr {
        // A literal whose every bit is unknown is an explicit X: the
        // interpreter propagates X through arithmetic, the AOT is
        // 2-state, so the shapes diverge. A partially-known literal is
        // admitted — the known bits drive codegen (`value_to_u128`
        // keeps V1 bits only) and the unknown bits sit in regions the
        // dataflow never observes (record-fold layout artifacts).
        if !value.is_known() && !value.bits().iter().any(|&b| hdl_ir::value::is_known(b)) {
            reject::note_detail(
                super::lookup::display_name(&f.name),
                format!("wide-proof reject: all-unknown literal ({width} bits)"),
            );
            return Some(false);
        }
    }
    if let Expr::Bin {
        op: BinOp::Shl | BinOp::Shr | BinOp::Sar,
        r,
        ..
    } = expr
    {
        if func_expr_width(r, &f.slots, flat) > 64 {
            reject::note_detail(
                super::lookup::display_name(&f.name),
                "wide-proof reject: shift amount wider than 64 bits".to_string(),
            );
            return Some(false);
        }
    }
    None
}

/// Operator-family gates mirroring the interpreter exactly at bounded
/// widths: a comparison over a real operand emits an f64 compare (not
/// the integer extract-compare); ordered compares and logical
/// connectives compare zero-extended bit patterns unsigned in a
/// function frame (frame slots carry no signedness metadata), which the
/// ≤64-bit guard keeps divergence-free; a real `integer(r)` converts
/// numerically (f64 round, ties away). `Some(verdict)` = the family
/// decided the node.
fn op_family_gate(
    flat: Option<(&Flat, usize)>,
    expr: &Expr,
    f: &FlatFunc,
    width: usize,
) -> Option<bool> {
    if let Expr::Bin { op, l, r } = expr {
        if super::super::real::is_real_compare(*op)
            && (super::real::expr_is_real(flat, f, l) || super::real::expr_is_real(flat, f, r))
        {
            return Some(true);
        }
    }
    // Beyond 64 bits the interpreter's u64 reading truncates, so the
    // compare stays out of the subset (divergence guard, not a mirror).
    if let Expr::Bin {
        op: BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge,
        ..
    } = expr
    {
        if width <= 64 {
            return Some(true);
        }
        reject::note_detail(
            super::lookup::display_name(&f.name),
            "wide-proof reject: ordered compare over operands wider than 64 bits".to_string(),
        );
        return Some(false);
    }
    // A logical connective (`&&`/`||`) emits the truthiness form
    // (`{ty}::from(a != 0 && b != 0)`), mirroring the interpreter's
    // `truth()` + `and1`/`or1` for known operands; X-divergent operand
    // values are unreachable because reads require definitely-written
    // bits. Beyond 64 bits the interpreter's u64 reading truncates
    // (a >64-bit operand whose low 64 bits are zero reads as false),
    // so the node stays out of the subset — the same divergence guard
    // as the ordered compares.
    if let Expr::Bin {
        op: BinOp::LogAnd | BinOp::LogOr,
        ..
    } = expr
    {
        if width <= 64 {
            return Some(true);
        }
        reject::note_detail(
            super::lookup::display_name(&f.name),
            "wide-proof reject: logical op over operands wider than 64 bits".to_string(),
        );
        return Some(false);
    }
    // integer(r): a real operand converts numerically in both backends
    // (f64 round, ties away — `eval_to_int`), riding the width-safe f64
    // pipeline; the bit-resize codegen only serves integer operands.
    if let Expr::ToInt(e) = expr {
        if super::real::expr_is_real(flat, f, e) {
            return Some(true);
        }
    }
    None
}

/// `expr_kind` refined with the operator for the wide-proof cause text.
fn expr_kind_detail(expr: &Expr) -> String {
    match expr {
        Expr::Bin { op, .. } => format!("binary op {op:?}"),
        Expr::Un { op, .. } => format!("unary op {op:?}"),
        other => reject::expr_kind(other),
    }
}

fn legacy_shape_ok(expr: &Expr) -> bool {
    if matches!(
        expr,
        Expr::Un {
            op: UnOp::RedAnd
                | UnOp::RedNand
                | UnOp::RedOr
                | UnOp::RedNor
                | UnOp::RedXor
                | UnOp::RedXnor,
            e,
            ..
        } if matches!(e.as_ref(), Expr::Lit(value) if value.is_known() && !value.real)
    ) {
        return true;
    }
    !matches!(
        expr,
        Expr::Sel { .. }
            | Expr::Concat(_)
            | Expr::Un { .. }
            | Expr::Bin {
                op: BinOp::Rol
                    | BinOp::Ror
                    // Ordered compares keep the signedness ban; the
                    // equality family compares exact values of any width
                    // ≤ 128 in both backends.
                    | BinOp::Lt
                    | BinOp::Le
                    | BinOp::Gt
                    | BinOp::Ge
                    | BinOp::LtM
                    | BinOp::LeM
                    | BinOp::GtM
                    | BinOp::GeM
                    | BinOp::LogAnd
                    | BinOp::LogOr,
                ..
            }
    )
}

fn strict_shape_ok(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(_) | Expr::Sig(_) => true,
        // Shape-bind validation is call_ok's job (it knows the callee's
        // dim slots); the node check stays shape-agnostic.
        Expr::Call { .. } => true,
        // A folded real literal carries its known IEEE-754 bits.
        Expr::Real(_) => true,
        // An (OTHERS => v) fold is a literal replicate: codegen builds
        // a shift-OR chain for a constant positive count with a direct
        // element. The expr width gate bounds the chain to the u128
        // regime.
        Expr::Replicate { count, e } => {
            matches!(count.as_ref(), Expr::Lit(v) if v.width() <= 64 && v.to_u64().is_some_and(|n| n > 0))
                && direct_expr(e)
        }
        // A `Signed` cast transforms nothing: codegen recurses
        // transparently and the eval marks only the result's signedness
        // for a parent op's flag walk. The inner nodes are policed by
        // their own checks in the same walk.
        Expr::Signed(_) => true,
        Expr::Resize { e, .. } => direct_expr(e),
        Expr::Bin { op, .. } => strict_bin_op(*op),
        _ => false,
    }
}

fn direct_expr(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(_) | Expr::Sig(_) => true,
        Expr::Signed(e) | Expr::Resize { e, .. } => direct_expr(e),
        _ => false,
    }
}

/// Whether a select is a field extract: base is a function slot, bounds
/// literal and inside the slot. Record and array field accesses lower to
/// this shape.
fn field_sel_ok(f: &FlatFunc, base: &Expr, msb: &Expr, lsb: &Expr) -> bool {
    // The read width: a direct slot, or a nested field select's
    // extracted width (a field-of-field read indexes into the inner
    // extract, so its bounds must fit the inner span).
    let width = match base {
        Expr::Sig(slot) => f.slots.get(*slot as usize).copied(),
        Expr::Sel {
            e,
            msb: im,
            lsb: il,
        } => {
            if !field_sel_ok(f, e, im, il) {
                return false;
            }
            match (const_bound(im), const_bound(il)) {
                (Some(m), Some(l)) if m >= l => Some((m - l + 1) as usize),
                _ => None,
            }
        }
        _ => None,
    };
    let Some(width) = width else {
        return false;
    };
    let (Some(m), Some(l)) = (const_bound(msb), const_bound(lsb)) else {
        return false;
    };
    m >= l && m < width as u32
}

fn const_bound(e: &Expr) -> Option<u32> {
    match e {
        Expr::Lit(v) => v.to_u64().map(|x| x as u32),
        // A signedness marker over a constant bound is transparent in
        // both backends (#1065): the value is the same bits.
        Expr::Signed(e) => const_bound(e),
        Expr::Bin { op, l, r } => {
            let (a, b) = (const_bound(l)?, const_bound(r)?);
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                _ => None,
            }
        }
        _ => None,
    }
}

/// In wide functions (strict proof) the real pipeline stays out of scope
/// except one node shape the interpreter executes identically: calls to
/// supported functions returning real — their f64 bits flow into the
/// write mask exactly like integer call results. Real field selects are
/// In wide functions (strict proof) real-typed nodes are accepted by
/// `func_node_ok` before the shape proof: the f64 pipeline is width-safe
/// by construction (64-bit IEEE-754 patterns, no chunked u128
/// arithmetic), so the #501 integer shape bans don't apply to them.
/// Whether a binary operator is admissible in the strict (wide) proof.
/// Arithmetic rides native u128 ops — every slot is ≤128 bits (generate
/// rejects wider designs), so integer arithmetic compiles identically to
/// the non-wide path; ordered compares stay out (the signedness ban the
/// legacy proof keeps, too).
fn strict_bin_op(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Add
            | BinOp::Sub
            | BinOp::Mul
            | BinOp::Div
            | BinOp::Mod
            | BinOp::Rem
            | BinOp::Pow
            | BinOp::Shl
            | BinOp::Shr
            | BinOp::Sar
            | BinOp::BAnd
            | BinOp::BOr
            | BinOp::BXor
            | BinOp::BNand
            | BinOp::BNor
            | BinOp::BXnor
    )
}

pub(super) fn func_call_arg_ok(
    flat: Option<(&Flat, usize)>,
    expr: &Expr,
    caller: &FlatFunc,
) -> bool {
    all_expr(expr, &mut |node| func_node_ok(flat, node, caller, true))
}

pub(super) fn call_arg_ok(flat: &Flat, expr: &Expr) -> bool {
    all_expr(expr, &mut |node| site_node_ok(flat, node))
}

fn site_node_ok(flat: &Flat, expr: &Expr) -> bool {
    let width = super::super::expr::expr_width(flat, expr);
    // Real-typed nodes ride the f64 pipeline (their 64-bit IEEE-754
    // pattern binds into the callee's real formal exactly as the
    // interpreter's value-based binding does), so they are not banned
    // here — only their width is checked.
    if width == 0 || width > 128 {
        return false;
    }
    if !strict_shape_ok(expr) {
        return false;
    }
    match expr {
        Expr::Lit(value) => value.is_known(),
        Expr::Sig(sid) => {
            super::super::wide::expr_sig_width(flat, *sid) <= 128
                && !super::super::wide::is_wide(flat, *sid)
        }
        Expr::Call { name, args, shapes } => {
            let arg_real = |arg: &Expr| super::super::real::expr_is_real(flat, arg);
            let Some(idx) = super::lookup::find_function(flat, name, args, &arg_real) else {
                return false;
            };
            // Same rule as the body-level call_ok: a bind on a
            // shape-observing (hidden) formal is out of subset; binds on
            // formals with no dim slots are inert IR the AOT never
            // emits, so their bound expressions need no admission.
            let f = &flat.functions[idx];
            !shapes
                .iter()
                .any(|b| f.hidden.iter().any(|h| h.formal == b.formal))
        }
        Expr::Bin {
            op: BinOp::Shl | BinOp::Shr | BinOp::Sar,
            r,
            ..
        } => super::super::expr::expr_width(flat, r) <= 64,
        _ => true,
    }
}

pub(in super::super) fn check_context(flat: &Flat, expr: &Expr) -> Result<(), String> {
    if !contains_wide_return(flat, expr) {
        return Ok(());
    }
    if call_arg_ok(flat, expr) {
        Ok(())
    } else {
        Err("unsupported expr: wide function expression".into())
    }
}

pub(in super::super) fn check_narrow_expr(flat: &Flat, expr: &Expr) -> Result<(), String> {
    if contains_wide_return(flat, expr) {
        return Err("unsupported expr: wide function result in narrow context".into());
    }
    super::super::check::check_expr(flat, expr)
}

fn contains_wide_call(flat: Option<(&Flat, usize)>, expr: &Expr) -> bool {
    any_expr(expr, &mut |node| {
        let Expr::Call { name, args, .. } = node else {
            return false;
        };
        call_needs_strict_proof(flat, name, args)
    })
}

fn call_needs_strict_proof(flat: Option<(&Flat, usize)>, name: &str, args: &[Expr]) -> bool {
    let Some((flat, caller)) = flat else {
        return true;
    };
    let caller_f = &flat.functions[caller];
    let arg_real = |arg: &Expr| super::real::expr_is_real(Some((flat, caller)), caller_f, arg);
    super::lookup::find_callee(flat, name, args, &arg_real, caller).is_some_and(|idx| {
        let f = &flat.functions[idx];
        f.ret_width > 64
            || f.slots
                .iter()
                .skip(1)
                .take(f.arity)
                .any(|&width| width > 64)
    })
}

fn contains_wide_return(flat: &Flat, expr: &Expr) -> bool {
    any_expr(expr, &mut |node| {
        let Expr::Call { name, args, .. } = node else {
            return false;
        };
        let arg_real = |arg: &Expr| super::super::real::expr_is_real(flat, arg);
        super::lookup::find_function(flat, name, args, &arg_real)
            .is_some_and(|idx| flat.functions[idx].ret_width > 64)
    })
}

fn all_expr(expr: &Expr, pred: &mut dyn FnMut(&Expr) -> bool) -> bool {
    !any_expr(expr, &mut |node| !pred(node))
}

fn any_expr(expr: &Expr, pred: &mut dyn FnMut(&Expr) -> bool) -> bool {
    if pred(expr) {
        return true;
    }
    match expr {
        Expr::Un { e, .. }
        | Expr::Stream { e, .. }
        | Expr::Rising(e)
        | Expr::Falling(e)
        | Expr::Prev(e)
        | Expr::ToInt(e)
        | Expr::ToString { e, .. }
        | Expr::Resize { e, .. }
        | Expr::Signed(e) => any_expr(e, pred),
        Expr::Bin { l, r, .. } => any_expr(l, &mut *pred) || any_expr(r, pred),
        Expr::Cond { c, t, e } => {
            any_expr(c, &mut *pred) || any_expr(t, &mut *pred) || any_expr(e, pred)
        }
        // Shape binds are call-level capability questions (call_ok /
        // the site-level Call arm own them); the node walk stays out —
        // a bind's bound expression on an inert formal is unobservable
        // IR, and on an observable formal the call is rejected as a
        // whole.
        Expr::Call { args, .. } => any_exprs(args, &mut *pred),
        Expr::Concat(parts) => any_exprs(parts, pred),
        Expr::Replicate { count, e } => any_expr(count, &mut *pred) || any_expr(e, pred),
        Expr::Sel { e, msb, lsb } => {
            any_expr(e, &mut *pred) || any_expr(msb, &mut *pred) || any_expr(lsb, pred)
        }
        Expr::Idx { e, i } => any_expr(e, &mut *pred) || any_expr(i, pred),
        Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } | Expr::Hier(_) => false,
    }
}

fn any_exprs(exprs: &[Expr], pred: &mut dyn FnMut(&Expr) -> bool) -> bool {
    for expr in exprs {
        if any_expr(expr, &mut *pred) {
            return true;
        }
    }
    false
}

pub(in super::super) fn max_slot_width(flat: &Flat) -> usize {
    flat.functions
        .iter()
        .enumerate()
        .filter(|(index, _)| super::supported_function(flat, *index))
        .flat_map(|(_, function)| function.slots.iter().copied())
        .max()
        .unwrap_or(1)
}
