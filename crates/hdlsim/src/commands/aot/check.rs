//! Capability checking: determine whether a design fits the AOT subset.

use hdl_ir::elab::Flat;
use hdl_ir::internal_names::{FUNC_CONST_IDX, FUNC_ENV_FINISH};
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, Stmt};

/// Check whether a design is within the AOT prototype's subset.
pub fn check_caps(flat: &Flat) -> Result<(), String> {
    super::force::check_flat(flat)?;
    super::memfile_known::check_flat(flat)?;
    let edge_sigs = super::edge::collect_signals(flat);
    super::edge::check_writes(flat, &edge_sigs)?;
    for (i, sig) in flat.signals.iter().enumerate() {
        let w = super::wide::expr_sig_width(flat, i as hdl_ir::SigId);
        if w > 128 {
            return Err(format!("signal '{}' is {w} bits (>128)", sig.name));
        }
    }
    // Continuous assigns: bare-signal or part-select LHS supported.
    for a in &flat.assigns {
        super::wide::check_cont_assign(flat, &a.lhs)?;
        check_lhs(flat, &a.lhs)?;
        check_expr(flat, &a.rhs)?;
    }
    // Note: std-package functions (rising_edge, to_integer, …) are inlined
    // by the lowerer into dedicated Expr nodes, so flat.functions is often
    // non-empty even when no Call node remains. Actual calls are rejected
    // by check_expr's catch-all, so no blanket functions check here.
    for (i, proc) in flat.procs.iter().enumerate() {
        if let hdl_ir::Sens::List(edges) = &proc.sens {
            check_edge_conds(flat, edges).map_err(|r| format!("process {i}: {r}"))?;
        }
        if has_wait_until(&proc.body) && matches!(proc.sens, hdl_ir::Sens::All) {
            return Err(format!("process {i}: wait until with sensitivity all"));
        }
        super::delayed::check_process(flat, i, &proc.body)
            .and_then(|()| check_stmt(flat, &proc.body))
            .map_err(|r| format!("process {i}: {r}"))?;
    }
    Ok(())
}
fn check_stmt(flat: &Flat, s: &Stmt) -> Result<(), String> {
    match s {
        Stmt::Spanned { inner, .. } => check_stmt(flat, inner),
        Stmt::Block(ss) => {
            for s in ss {
                check_stmt(flat, s)?;
            }
            Ok(())
        }
        Stmt::Assign { lhs, rhs, nba } => {
            super::wide::check_nba(flat, lhs, *nba)?;
            check_lhs(flat, lhs)?;
            check_expr(flat, rhs)
        }
        Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } => super::delayed::check_stmt(flat, lhs, rhs, delay),
        Stmt::ProcContAssign { lhs, rhs } => super::pca::check_assign(flat, lhs, rhs),
        Stmt::Deassign { lhs } => super::pca::check_deassign(flat, lhs),
        Stmt::If { cond, then, els } => check_if(flat, cond, then, els.as_deref()),
        Stmt::Case {
            expr,
            items,
            default,
            matching,
        } => check_case(flat, expr, items, default.as_deref(), *matching),
        Stmt::Delay { stmt, .. } => check_stmt(flat, stmt),
        Stmt::Wait { sens, body } => check_wait(flat, sens, body),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => check_wait_until(flat, cond, sens, timeout),
        Stmt::Repeat { count, body } => {
            check_expr(flat, count)?;
            check_stmt(flat, body)
        }
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => check_for(flat, init, cond, step, body),
        Stmt::Break { depth } => check_loop_depth(*depth, "break"),
        Stmt::Continue { depth } => check_loop_depth(*depth, "continue"),
        Stmt::SysCall { name, args, .. } => check_syscall(flat, name, args),
        Stmt::Null => Ok(()),
        _ => Err("unsupported statement".into()),
    }
}

fn check_if(flat: &Flat, cond: &Expr, then: &Stmt, els: Option<&Stmt>) -> Result<(), String> {
    check_expr(flat, cond)?;
    check_stmt(flat, then)?;
    if let Some(e) = els {
        check_stmt(flat, e)?;
    }
    Ok(())
}

fn check_loop_depth(depth: u32, keyword: &str) -> Result<(), String> {
    if depth == 0 {
        return Err(format!("{keyword} with depth 0"));
    }
    Ok(())
}

fn check_edge_conds(flat: &Flat, edges: &[hdl_ir::Edge]) -> Result<(), String> {
    for e in edges {
        super::wide::check_edge_sig(flat, e.sig)?;
        if let Some(cond) = &e.iff {
            check_expr(flat, cond)?;
        }
    }
    Ok(())
}

fn check_wait(flat: &Flat, sens: &[hdl_ir::Edge], body: &Stmt) -> Result<(), String> {
    check_edge_conds(flat, sens)?;
    check_stmt(flat, body)
}

fn check_wait_until(
    flat: &Flat,
    cond: &Option<Expr>,
    sens: &[hdl_ir::Edge],
    timeout: &Option<Expr>,
) -> Result<(), String> {
    check_wait(flat, sens, &Stmt::Null)?;
    if let Some(c) = cond {
        check_expr(flat, c)?;
    }
    if let Some(t) = timeout {
        check_expr(flat, t)?;
    }
    Ok(())
}

fn check_syscall(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    match name {
        "display" | "write" | "monitor" | "error" | "fatal" | "warning" | "info" => {
            super::fmt::check_display(flat, args)?;
        }
        "finish" | "stop" | "force" | "release" => {}
        "writememh" | "writememb" => super::memfile::check_syscall(flat, name, args)?,
        "sva_assert" if args.len() == 1 => {}
        _ if name == FUNC_ENV_FINISH => {}
        "assert" => check_assert(flat, args)?,
        "report" => check_report(flat, args)?,
        _ => return Err(format!("syscall '{name}'")),
    }
    for a in args {
        check_expr(flat, a)?;
    }
    Ok(())
}

fn check_assert(flat: &Flat, args: &[Expr]) -> Result<(), String> {
    if let Some(msg) = args.get(1) {
        if super::expr::lit_string(msg).is_none()
            && super::fmt::dynamic_string_width(flat, msg).is_none()
        {
            return Err("dynamic assert message".into());
        }
    }
    Ok(())
}

fn check_report(flat: &Flat, args: &[Expr]) -> Result<(), String> {
    if args.is_empty() || args.len() > 2 {
        return Err("report arguments".into());
    }
    if super::expr::lit_string(&args[0]).is_none()
        && super::fmt::dynamic_string_width(flat, &args[0]).is_none()
    {
        return Err("dynamic report message".into());
    }
    let Some(severity) = args.get(1) else {
        return Ok(());
    };
    let Some(severity) = super::expr::lit_string(severity) else {
        return Err("dynamic report severity".into());
    };
    match severity.to_ascii_lowercase().as_str() {
        "note" | "warning" | "error" | "failure" => Ok(()),
        _ => Err("report severity".into()),
    }
}

/// Binary operators the AOT codegen emits. Anything else is rejected here
/// so unsupported designs fall back to the interpreter — gen_bin has no
/// safe catch-all (it previously emitted the left operand silently).
fn check_binop(op: BinOp) -> Result<(), String> {
    match op {
        BinOp::Add
        | BinOp::Sub
        | BinOp::Mul
        | BinOp::Pow
        | BinOp::Div
        | BinOp::Mod
        | BinOp::Rem
        | BinOp::Shl
        | BinOp::Shr
        | BinOp::Sar
        | BinOp::Rol
        | BinOp::Ror
        | BinOp::BAnd
        | BinOp::BOr
        | BinOp::BXor
        | BinOp::BNand
        | BinOp::BNor
        | BinOp::BXnor
        | BinOp::Eq
        | BinOp::Ne
        | BinOp::EqStrict
        | BinOp::NeStrict
        | BinOp::Lt
        | BinOp::Le
        | BinOp::Gt
        | BinOp::Ge
        | BinOp::LogAnd
        | BinOp::LogOr => Ok(()),
        _ => Err(format!("binop '{op:?}'")),
    }
}

fn check_signed_binop(op: BinOp) -> Result<(), String> {
    match op {
        BinOp::Add
        | BinOp::Sub
        | BinOp::Mul
        | BinOp::Pow
        | BinOp::Div
        | BinOp::Mod
        | BinOp::Rem
        | BinOp::Shl
        | BinOp::Shr
        | BinOp::Sar
        | BinOp::Rol
        | BinOp::Ror
        | BinOp::BAnd
        | BinOp::BOr
        | BinOp::BNand
        | BinOp::BNor
        | BinOp::BXor
        | BinOp::BXnor
        | BinOp::Lt
        | BinOp::Le
        | BinOp::Gt
        | BinOp::Ge
        | BinOp::Eq
        | BinOp::Ne
        | BinOp::EqStrict
        | BinOp::NeStrict
        | BinOp::LogAnd
        | BinOp::LogOr => Ok(()),
        _ => Err(format!("signed binop '{op:?}'")),
    }
}

/// Unary operators the AOT codegen emits (see check_binop for why).
fn check_unop(op: UnOp) -> Result<(), String> {
    match op {
        UnOp::Not
        | UnOp::BNot
        | UnOp::Neg
        | UnOp::Pos
        | UnOp::Abs
        | UnOp::RedAnd
        | UnOp::RedOr
        | UnOp::RedXor
        | UnOp::RedNand
        | UnOp::RedNor
        | UnOp::RedXnor => Ok(()),
    }
}

fn check_unexpr(flat: &Flat, op: UnOp, e: &Expr) -> Result<(), String> {
    // Real operands: only Neg/Pos/Abs are valid.
    if super::real::expr_is_real(flat, e) {
        if !super::real::is_real_unop(op) {
            return Err(format!("unop '{op:?}' on real operand"));
        }
        return check_expr(flat, e);
    }
    check_unop(op)?;
    check_expr(flat, e)?;
    if op == UnOp::Abs {
        if super::const_abs::fold(e).is_some() {
            return Ok(());
        }
        let width = super::expr::expr_width(flat, e);
        if width == 0 {
            return Err("wide abs".into());
        }
        if !expr_signed(flat, e) {
            return Err("abs operand not provably signed".into());
        }
    }
    Ok(())
}

fn check_bin_expr(flat: &Flat, op: BinOp, l: &Expr, r: &Expr) -> Result<(), String> {
    if matches!(
        op,
        BinOp::EqM | BinOp::NeM | BinOp::LtM | BinOp::LeM | BinOp::GtM | BinOp::GeM
    ) {
        return super::matching::check_bin(flat, op, l, r);
    }
    if op == BinOp::Sar && super::expr::expr_width(flat, l) > 128 {
        return Err("wide arithmetic shift".into());
    }
    // Real operands: only arithmetic, comparison, and power are valid.
    // Bitwise/shift/rotate ops on reals are undefined (matches interpreter).
    let l_real = super::real::expr_is_real(flat, l);
    let r_real = super::real::expr_is_real(flat, r);
    if l_real || r_real {
        if !super::real::is_real_arith(op) && !super::real::is_real_compare(op) {
            return Err(format!("binop '{op:?}' on real operand"));
        }
        check_expr(flat, l)?;
        check_expr(flat, r)?;
        return Ok(());
    }
    check_binop(op)?;
    if expr_signed(flat, l) || expr_signed(flat, r) {
        check_signed_binop(op)?;
    }
    check_expr(flat, l)?;
    check_expr(flat, r)
}

pub(super) fn check_expr(flat: &Flat, e: &Expr) -> Result<(), String> {
    if let Some(r) = super::wide::check_wide_access(flat, e, false) {
        return r;
    }
    if let Some(r) = super::const_mem::check_const_idx_sel(flat, e) {
        return r;
    }
    match e {
        Expr::Lit(_) | Expr::Sig(_) | Expr::Real(_) => Ok(()),
        Expr::SigAttr { sig, attr } => super::attrs::vector_length(flat, *sig, attr).map(|_| ()),
        Expr::Call { name, args, .. } if super::expr::is_current_time_call(name, args) => Ok(()),
        Expr::Call { name, args, .. } if name == FUNC_CONST_IDX && args.len() == 3 => {
            super::const_mem::check_const_idx_args(args)?;
            super::const_mem::check_const_idx_base_width(args)?;
            check_expr(flat, &args[1])
        }
        Expr::Un { op, e } => check_unexpr(flat, *op, e),
        Expr::Bin { op, l, r } => check_bin_expr(flat, *op, l, r),
        Expr::Signed(e) | Expr::ToInt(e) | Expr::Resize { e, .. } => check_expr(flat, e),
        Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) => super::edge::check_operand(flat, e),
        Expr::Cond { c, t, e } => {
            check_expr(flat, c)?;
            check_expr(flat, t)?;
            check_expr(flat, e)
        }
        Expr::Concat(parts) => {
            for p in parts {
                check_expr(flat, p)?;
            }
            Ok(())
        }
        Expr::Sel { e, msb, lsb } => {
            check_expr(flat, e)?;
            check_expr(flat, msb)?;
            check_expr(flat, lsb)?;
            super::select::select_width(flat, e, msb, lsb)
                .map(|_| ())
                .ok_or_else(|| "non-constant select width".into())
        }
        Expr::Idx { e, i } => check_expr(flat, e).and_then(|_| check_expr(flat, i)),
        Expr::Replicate { count, e } => {
            check_const_expr(count)?;
            check_expr(flat, e)
        }
        Expr::Stream { e, slice } => {
            check_expr(flat, e)?;
            super::stream::check_exact(flat, e, *slice)
        }
        _ => super::tostring::check(flat, e),
    }
}

pub(super) fn expr_signed(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::Signed(_) => true,
        Expr::Sig(s) => flat.signals[*s as usize].signed,
        Expr::Un { e, .. } => expr_signed(flat, e),
        Expr::Bin { op, l, r } => {
            if matches!(
                op,
                BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
            ) {
                expr_signed(flat, l)
            } else {
                expr_signed(flat, l) && expr_signed(flat, r)
            }
        }
        Expr::Resize { signed, e, .. } => *signed || expr_signed(flat, e),
        Expr::Stream { e, .. } => expr_signed(flat, e),
        _ => false,
    }
}

/// Check that an expression is a compile-time constant (literal or
/// constant-foldable binary/unary of literals). Required for part-select
/// indices and replication counts in AOT codegen.
pub(super) fn check_const_expr(e: &Expr) -> Result<(), String> {
    let root_abs = matches!(e, Expr::Un { op: UnOp::Abs, .. });
    let root_pow = matches!(e, Expr::Bin { op: BinOp::Pow, .. });
    if !root_abs && !root_pow && super::const_abs::contains_abs(e) {
        return Err("nested constant abs".into());
    }
    if !root_pow && super::const_pow::contains(e) {
        return Err("nested constant pow".into());
    }
    match e {
        Expr::Lit(_) => Ok(()),
        Expr::Un { op: UnOp::Abs, e } => {
            if super::const_abs::fold(e).is_some() {
                Ok(())
            } else {
                Err("inexact constant abs".into())
            }
        }
        Expr::Un { e, .. } => check_const_expr(e),
        Expr::Bin {
            op: BinOp::Pow,
            l,
            r,
        } => {
            if super::const_pow::fold(l, r).is_some() {
                Ok(())
            } else {
                Err("inexact constant pow".into())
            }
        }
        Expr::Bin { op, l, r } => super::matching::check_const_bin(*op, l, r),
        _ => Err("non-constant index/count".into()),
    }
}

fn check_lhs_offset(e: &Expr) -> Result<(), String> {
    if !super::const_abs::contains_abs(e) {
        return Ok(());
    }
    if let Expr::Un { op: UnOp::Abs, e } = e {
        if super::const_abs::fold(e).is_some() {
            return Ok(());
        }
    }
    Err("inexact abs in lhs".into())
}

/// Check that an LHS expression is supported: bare signal, part-select,
/// bit-select, or concatenation of those.
pub(super) fn check_lhs(flat: &Flat, e: &Expr) -> Result<(), String> {
    if let Some(r) = super::wide::check_wide_access(flat, e, true) {
        return r;
    }
    match e {
        Expr::Sig(sid) if super::const_mem::is_const_mem(flat, *sid) => Err(format!(
            "write to const memory '{}'",
            flat.signals[*sid as usize].name
        )),
        Expr::Sig(_) => Ok(()),
        Expr::Sel { e, msb, lsb } => {
            check_lhs(flat, e)?;
            check_lhs_offset(msb)?;
            check_lhs_offset(lsb)?;
            if matches!(&**e, Expr::Sig(_))
                && (super::expr::const_eval(msb).is_none()
                    || super::expr::const_eval(lsb).is_none())
            {
                check_expr(flat, msb)?;
                check_expr(flat, lsb)
            } else {
                check_const_expr(msb)?;
                check_const_expr(lsb)
            }
        }
        Expr::Idx { e, i } => {
            check_lhs(flat, e)?;
            check_lhs_offset(i)?;
            check_expr(flat, i)
        }
        Expr::Concat(parts) => {
            for p in parts {
                check_lhs(flat, p)?;
            }
            Ok(())
        }
        _ => Err("unsupported lhs".into()),
    }
}

/// Check a For loop: supported init/step and body forms.
fn check_for(
    flat: &Flat,
    init: &Stmt,
    cond: &Expr,
    step: &Stmt,
    body: &Stmt,
) -> Result<(), String> {
    if has_suspension(init) || has_suspension(step) {
        return Err("for init/step with suspension".into());
    }
    if has_loop_control(init) || has_loop_control(step) {
        return Err("for init/step with loop control".into());
    }
    check_stmt(flat, init)?;
    check_expr(flat, cond)?;
    check_stmt(flat, step)?;
    check_stmt(flat, body)
}

pub(super) fn has_loop_control(s: &Stmt) -> bool {
    match s {
        Stmt::Spanned { inner, .. } => has_loop_control(inner),
        Stmt::Block(ss) => ss.iter().any(has_loop_control),
        Stmt::If { then, els, .. } => {
            has_loop_control(then) || els.as_deref().is_some_and(has_loop_control)
        }
        Stmt::Case { items, default, .. } => {
            items.iter().any(|(_, body)| has_loop_control(body))
                || default.as_deref().is_some_and(has_loop_control)
        }
        Stmt::Delay { stmt, .. } => has_loop_control(stmt),
        Stmt::Wait { body, .. } | Stmt::Repeat { body, .. } => has_loop_control(body),
        Stmt::For {
            init, step, body, ..
        } => has_loop_control(init) || has_loop_control(step) || has_loop_control(body),
        Stmt::Break { .. } | Stmt::Continue { .. } => true,
        _ => false,
    }
}

/// Check a Case statement: constant conditions and supported bodies.
fn check_case(
    flat: &Flat,
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    matching: bool,
) -> Result<(), String> {
    if matching {
        return Err("matching case (case?)".into());
    }
    check_expr(flat, expr)?;
    for (conds, body) in items {
        for c in conds {
            check_const_expr(c)?;
        }
        check_stmt(flat, body)?;
    }
    if let Some(d) = default {
        check_stmt(flat, d)?;
    }
    Ok(())
}

/// Does this statement tree contain a Wait, WaitUntil, or Delay?
pub fn has_suspension(s: &Stmt) -> bool {
    match s {
        Stmt::Spanned { inner, .. } => has_suspension(inner),
        Stmt::Block(ss) => ss.iter().any(has_suspension),
        Stmt::If { then, els, .. } => {
            has_suspension(then) || els.as_deref().is_some_and(has_suspension)
        }
        Stmt::Case { items, default, .. } => {
            items.iter().any(|(_, body)| has_suspension(body))
                || default.as_deref().is_some_and(has_suspension)
        }
        Stmt::Delay { .. } | Stmt::Wait { .. } | Stmt::WaitUntil { .. } => true,
        Stmt::Repeat { body, .. } => has_suspension(body),
        Stmt::For {
            init, step, body, ..
        } => has_suspension(init) || has_suspension(step) || has_suspension(body),
        _ => false,
    }
}

/// Does this statement tree contain a suspension under control flow?
pub fn has_conditional_suspension(s: &Stmt) -> bool {
    match s {
        Stmt::Spanned { inner, .. } => has_conditional_suspension(inner),
        Stmt::Block(ss) => ss.iter().any(has_conditional_suspension),
        Stmt::If { .. } | Stmt::Case { .. } | Stmt::For { .. } => has_suspension(s),
        Stmt::Delay { stmt, .. } => has_conditional_suspension(stmt),
        Stmt::Wait { body, .. } | Stmt::Repeat { body, .. } => has_conditional_suspension(body),
        _ => false,
    }
}

/// Does this statement tree contain a WaitUntil suspension?
pub fn has_wait_until(s: &Stmt) -> bool {
    match s {
        Stmt::Spanned { inner, .. } => has_wait_until(inner),
        Stmt::Block(ss) => ss.iter().any(has_wait_until),
        Stmt::If { then, els, .. } => {
            has_wait_until(then) || els.as_deref().is_some_and(has_wait_until)
        }
        Stmt::Case { items, default, .. } => {
            items.iter().any(|(_, body)| has_wait_until(body))
                || default.as_deref().is_some_and(has_wait_until)
        }
        Stmt::WaitUntil { .. } => true,
        Stmt::Delay { stmt, .. } => has_wait_until(stmt),
        Stmt::Wait { body, .. } | Stmt::Repeat { body, .. } => has_wait_until(body),
        Stmt::For {
            init, step, body, ..
        } => has_wait_until(init) || has_wait_until(step) || has_wait_until(body),
        _ => false,
    }
}
