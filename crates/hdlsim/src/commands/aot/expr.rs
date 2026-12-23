//! Expression width, constant folding, and signed code generation.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::internal_names::{FUNC_CONST_IDX, FUNC_NOW};
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::Expr;

pub(super) fn const_eval(e: &Expr) -> Option<u128> {
    match e {
        Expr::Lit(v) => Some(super::codegen::value_to_u128(v)),
        Expr::Un { op, e } => {
            if *op == hdl_ir::value::UnOp::Abs {
                return super::const_abs::fold(e);
            }
            if super::const_pow::contains(e) {
                return None;
            }
            let val = const_eval(e)?;
            match op {
                hdl_ir::value::UnOp::BNot => Some(!val),
                hdl_ir::value::UnOp::Neg => Some(val.wrapping_neg()),
                hdl_ir::value::UnOp::Not => Some(u128::from(val == 0)),
                _ => Some(val),
            }
        }
        Expr::Bin { op, l, r } => {
            if *op == BinOp::Pow {
                return super::const_pow::fold(l, r);
            }
            if super::const_pow::contains(l) || super::const_pow::contains(r) {
                return None;
            }
            let lv = const_eval(l)?;
            let rv = const_eval(r)?;
            match op {
                BinOp::Add => Some(lv.wrapping_add(rv)),
                BinOp::Sub => Some(lv.wrapping_sub(rv)),
                BinOp::Mul => Some(lv.wrapping_mul(rv)),
                BinOp::BAnd => Some(lv & rv),
                BinOp::BOr => Some(lv | rv),
                BinOp::BXor => Some(lv ^ rv),
                BinOp::Eq | BinOp::EqStrict => Some(u128::from(lv == rv)),
                BinOp::Ne | BinOp::NeStrict => Some(u128::from(lv != rv)),
                BinOp::Lt => Some(u128::from(lv < rv)),
                BinOp::Le => Some(u128::from(lv <= rv)),
                BinOp::Gt => Some(u128::from(lv > rv)),
                BinOp::Ge => Some(u128::from(lv >= rv)),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(super) fn is_current_time_call(name: &str, args: &[Expr]) -> bool {
    args.is_empty() && (name == FUNC_NOW || name == "time" || name == "realtime")
}

/// Decode a string literal (ASCII bytes packed MSB-first) to a String.
pub(super) fn lit_string(e: &Expr) -> Option<String> {
    let Expr::Lit(v) = e else {
        return None;
    };
    let n = v.width() / 8;
    if n == 0 {
        return None;
    }
    if n > 16 {
        return Some(super::fmt::string_of(v));
    }
    let x = super::codegen::value_to_u128(v);
    let bytes = &x.to_be_bytes()[16 - n..];
    Some(
        String::from_utf8_lossy(bytes)
            .trim_end_matches('\0')
            .to_string(),
    )
}

pub(super) fn expr_width(flat: &Flat, e: &Expr) -> usize {
    // Real-typed expressions are 64-bit f64 (comparisons yield 1 bit).
    if super::real::expr_is_real(flat, e) {
        if let Expr::Bin { op, .. } = e {
            if super::real::is_real_compare(*op) {
                return 1;
            }
        }
        return 64;
    }
    match e {
        Expr::Sig(sid) => super::wide::expr_sig_width(flat, *sid),
        Expr::Lit(v) => v.width(),
        Expr::Real(_) => 64,
        Expr::Signed(e) | Expr::Prev(e) => expr_width(flat, e),
        Expr::Rising(_) | Expr::Falling(_) => 1,
        Expr::Un { e, .. } => expr_width(flat, e),
        Expr::Bin { op, l, r } => {
            let wl = expr_width(flat, l);
            let wr = expr_width(flat, r);
            if matches!(
                op,
                BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
            ) {
                wl.max(1)
            } else if *op == BinOp::Mul {
                wl.saturating_add(wr).saturating_add(1).max(1)
            } else {
                wl.max(wr).max(1)
            }
        }
        Expr::Cond { t, e, .. } => expr_width(flat, t).max(expr_width(flat, e)),
        Expr::ToInt(_) | Expr::SigAttr { .. } => 32,
        Expr::Resize { width, .. } => *width,
        Expr::Concat(parts) => parts.iter().map(|p| expr_width(flat, p)).sum(),
        Expr::Sel { e, msb, lsb } => super::select::select_width(flat, e, msb, lsb)
            .unwrap_or_else(|| expr_width(flat, e).max(1)),
        Expr::Idx { e, .. } => super::const_mem::idx_width(flat, e),
        Expr::Stream { e, .. } => expr_width(flat, e),
        Expr::Replicate { count, e } => match const_eval(count) {
            Some(n) => n as usize * expr_width(flat, e),
            None => 64,
        },
        Expr::Call { name, args, .. } if is_current_time_call(name, args) => 64,
        Expr::Call { name, args, .. } if name == FUNC_CONST_IDX && args.len() == 3 => {
            super::const_mem::const_idx_width(args)
        }
        _ => super::tostring::expr_width(flat, e).unwrap_or(64),
    }
}

pub(super) fn mask_width(ty: &str, code: String, width: usize) -> String {
    let ty_bits = if ty == "u64" { 64 } else { 128 };
    if width == 0 || width >= ty_bits {
        return code;
    }
    let mask = (1u128 << width) - 1;
    format!("(({code}) & {mask})")
}

fn cast_width(ty: &str, code: String, width: usize) -> String {
    if width >= 128 {
        return format!("(({code}) as u128) as {ty}");
    }
    let mask = (1u128 << width) - 1;
    format!("((({code}) as u128) & {mask}) as {ty}")
}

impl Codegen<'_> {
    pub(super) fn gen_bin_signed(
        &self,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        l_signed: bool,
        r_signed: bool,
    ) -> String {
        let ty = self.ty;
        let wl = self.expr_width(l);
        let wr = self.expr_width(r);
        let w = signed_result_width(op, wl, wr).min(128);
        let le = self.signed_operand(&self.gen_expr(l), wl, l_signed, w);
        let re = self.signed_operand(&self.gen_expr(r), wr, r_signed, w);
        let trunc = |code: String| cast_width(ty, code, w);
        match op {
            BinOp::Add => trunc(format!("({le}).wrapping_add({re})")),
            BinOp::Sub => trunc(format!("({le}).wrapping_sub({re})")),
            BinOp::Mul => trunc(format!("({le}).wrapping_mul({re})")),
            BinOp::Div => {
                self.uses_divrem.set(true);
                trunc(format!("self.hdl_sdiv({le}, {re})"))
            }
            BinOp::Rem => {
                self.uses_divrem.set(true);
                trunc(format!("self.hdl_srem({le}, {re})"))
            }
            BinOp::Mod => {
                self.uses_divrem.set(true);
                trunc(format!("self.hdl_smod({le}, {re})"))
            }
            BinOp::BAnd => trunc(format!("({le}) & ({re})")),
            BinOp::BOr => trunc(format!("({le}) | ({re})")),
            BinOp::BNand => trunc(format!("!(({le}) & ({re}))")),
            BinOp::BNor => trunc(format!("!(({le}) | ({re}))")),
            BinOp::BXor => trunc(format!("({le}) ^ ({re})")),
            BinOp::BXnor => trunc(format!("!(({le}) ^ ({re}))")),
            BinOp::Lt => format!("{ty}::from({le} < {re})"),
            BinOp::Le => format!("{ty}::from({le} <= {re})"),
            BinOp::Gt => format!("{ty}::from({le} > {re})"),
            BinOp::Ge => format!("{ty}::from({le} >= {re})"),
            BinOp::Eq | BinOp::EqStrict => format!("{ty}::from({le} == {re})"),
            BinOp::Ne | BinOp::NeStrict => format!("{ty}::from({le} != {re})"),
            _ => unreachable!("signed binop rejected by check_signed_binop: {op:?}"),
        }
    }

    fn signed_operand(&self, code: &str, own_w: usize, signed: bool, w: usize) -> String {
        let from = own_w.min(w).min(128);
        let masked = if from >= 128 {
            code.to_string()
        } else {
            let mask = (1u128 << from) - 1;
            format!("(({code}) & {mask})")
        };
        if !signed && from < w {
            return format!("({masked}) as i128");
        }
        let sign_from = if signed { from } else { w.min(128) };
        if sign_from >= 128 {
            format!("({masked}) as i128")
        } else {
            let sh = 128 - sign_from;
            format!("((({masked}) as u128) << {sh}) as i128 >> {sh}")
        }
    }

    pub(super) fn gen_resize(&self, e: &Expr, width: usize, signed: bool) -> String {
        if width == 0 {
            return format!("0{}", self.ty);
        }
        let code = self.gen_expr(e);
        let from = self.expr_width(e);
        if signed && from < width {
            let extended = self.signed_operand(&code, from, true, width);
            return cast_width(self.ty, extended, width);
        }
        mask_width(self.ty, code, from.min(width))
    }
}

fn signed_result_width(op: BinOp, wl: usize, wr: usize) -> usize {
    if op == BinOp::Mul {
        wl.saturating_add(wr).saturating_add(1).max(1)
    } else {
        wl.max(wr).max(1)
    }
}

pub(super) fn max_design_width(flat: &Flat) -> usize {
    let mut max = flat
        .signals
        .iter()
        .enumerate()
        .map(|(i, _)| super::wide::expr_sig_width(flat, i as hdl_ir::SigId))
        .max()
        .unwrap_or(1);
    for a in &flat.assigns {
        max_expr_width(flat, &a.lhs, &mut max);
        max_expr_width(flat, &a.rhs, &mut max);
    }
    for proc in &flat.procs {
        if let hdl_ir::Sens::List(edges) = &proc.sens {
            max_edges_width(flat, edges, &mut max);
        }
        max_stmt_width(flat, &proc.body, &mut max);
    }
    max
}

fn max_edges_width(flat: &Flat, edges: &[hdl_ir::Edge], max: &mut usize) {
    for edge in edges {
        if let Some(iff) = &edge.iff {
            max_expr_width(flat, iff, max);
        }
    }
}

fn max_stmt_width(flat: &Flat, s: &hdl_ir::Stmt, max: &mut usize) {
    use hdl_ir::Stmt;
    match s {
        Stmt::Spanned { inner, .. } => max_stmt_width(flat, inner, max),
        Stmt::Block(ss) => {
            for s in ss {
                max_stmt_width(flat, s, max);
            }
        }
        Stmt::Assign { lhs, rhs, .. }
        | Stmt::AssignDelayed { lhs, rhs, .. }
        | Stmt::ProcContAssign { lhs, rhs } => {
            max_expr_width(flat, lhs, max);
            max_expr_width(flat, rhs, max);
        }
        Stmt::Delay { stmt, .. } => max_stmt_width(flat, stmt, max),
        Stmt::Wait { sens, body } => {
            max_edges_width(flat, sens, max);
            max_stmt_width(flat, body, max);
        }
        Stmt::Return(e) => max_expr_width(flat, e, max),
        Stmt::Deassign { lhs } => max_expr_width(flat, lhs, max),
        _ => max_compound_stmt_width(flat, s, max),
    }
}

fn max_compound_stmt_width(flat: &Flat, s: &hdl_ir::Stmt, max: &mut usize) {
    use hdl_ir::Stmt;
    match s {
        Stmt::If { cond, then, els } => {
            max_expr_width(flat, cond, max);
            max_stmt_width(flat, then, max);
            if let Some(e) = els {
                max_stmt_width(flat, e, max);
            }
        }
        Stmt::Case { .. } => max_case_stmt_width(flat, s, max),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => {
            max_edges_width(flat, sens, max);
            if let Some(c) = cond {
                max_expr_width(flat, c, max);
            }
            if let Some(t) = timeout {
                max_expr_width(flat, t, max);
            }
        }
        Stmt::Repeat { count, body } => {
            max_expr_width(flat, count, max);
            max_stmt_width(flat, body, max);
        }
        Stmt::For { .. } => max_for_stmt_width(flat, s, max),
        Stmt::SysCall { .. } => max_syscall_width(flat, s, max),
        _ => {}
    }
}

fn max_case_stmt_width(flat: &Flat, s: &hdl_ir::Stmt, max: &mut usize) {
    let hdl_ir::Stmt::Case {
        expr,
        items,
        default,
        ..
    } = s
    else {
        return;
    };
    max_expr_width(flat, expr, max);
    for (conds, body) in items {
        for c in conds {
            max_expr_width(flat, c, max);
        }
        max_stmt_width(flat, body, max);
    }
    if let Some(d) = default {
        max_stmt_width(flat, d, max);
    }
}

fn max_for_stmt_width(flat: &Flat, s: &hdl_ir::Stmt, max: &mut usize) {
    let hdl_ir::Stmt::For {
        init,
        cond,
        step,
        body,
    } = s
    else {
        return;
    };
    max_stmt_width(flat, init, max);
    max_expr_width(flat, cond, max);
    max_stmt_width(flat, step, max);
    max_stmt_width(flat, body, max);
}

fn max_syscall_width(flat: &Flat, s: &hdl_ir::Stmt, max: &mut usize) {
    let hdl_ir::Stmt::SysCall { args, .. } = s else {
        return;
    };
    for a in args {
        if let Expr::Lit(v) = a {
            if v.width() > 64 {
                continue;
            }
        }
        max_expr_width(flat, a, max);
    }
}

fn max_expr_width(flat: &Flat, e: &Expr, max: &mut usize) {
    *max = (*max).max(expr_width(flat, e));
    match e {
        Expr::Signed(e) | Expr::Un { e, .. } | Expr::Stream { e, .. } => {
            max_expr_width(flat, e, max)
        }
        Expr::Bin { l, r, .. } => {
            max_expr_width(flat, l, max);
            max_expr_width(flat, r, max);
        }
        Expr::Cond { c, t, e } => {
            max_expr_width(flat, c, max);
            max_expr_width(flat, t, max);
            max_expr_width(flat, e, max);
        }
        Expr::Concat(parts) => {
            for p in parts {
                max_expr_width(flat, p, max);
            }
        }
        Expr::Sel { e, msb, lsb } => {
            max_expr_width(flat, e, max);
            max_expr_width(flat, msb, max);
            max_expr_width(flat, lsb, max);
        }
        Expr::Idx { e, i } => {
            max_expr_width(flat, e, max);
            max_expr_width(flat, i, max);
        }
        Expr::Replicate { count, e } => {
            max_expr_width(flat, count, max);
            max_expr_width(flat, e, max);
        }
        Expr::Rising(e) | Expr::Falling(e) | Expr::Prev(e) | Expr::ToInt(e) => {
            max_expr_width(flat, e, max)
        }
        Expr::Resize { e, .. } => max_expr_width(flat, e, max),
        Expr::Call { name, args, .. } if name == FUNC_CONST_IDX && args.len() == 3 => {
            if let Expr::Lit(v) = &args[0] {
                *max = (*max).max(v.width().min(128));
            }
            max_expr_width(flat, &args[1], max);
        }
        _ => {}
    }
}

impl Codegen<'_> {
    pub(super) fn gen_bin_pow(&self, l: &Expr, r: &Expr) -> String {
        let width = self.bin_width(BinOp::Pow, l, r).max(1);
        let operand = |e: &Expr| {
            let code = self.gen_expr(e);
            let own_width = self.expr_width(e);
            if own_width < width {
                self.signed_operand(
                    &code,
                    own_width,
                    super::check::expr_signed(self.flat, e),
                    width,
                )
            } else {
                code
            }
        };
        let lhs = operand(l);
        let rhs = operand(r);
        let mask = if width >= 64 {
            "u64::MAX".to_string()
        } else {
            format!("((1u64 << {width}) - 1)")
        };
        let code = format!(
            "{{ let mut result = 1u64; let mut base = (({lhs}) as u64) & {mask}; let mut exponent = (({rhs}) as u64) & {mask}; while exponent != 0 {{ if exponent & 1 != 0 {{ result = result.wrapping_mul(base) & {mask}; }} base = base.wrapping_mul(base) & {mask}; exponent >>= 1; }} result }}"
        );
        cast_width(self.ty, code, width)
    }

    pub(super) fn gen_bin_arith(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let lhs = self.gen_expr(l);
        let rhs = self.gen_expr(r);
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => {
                let code = match op {
                    BinOp::Add => format!("{lhs}.wrapping_add({rhs})"),
                    BinOp::Sub => format!("{lhs}.wrapping_sub({rhs})"),
                    _ => format!("{lhs}.wrapping_mul({rhs})"),
                };
                mask_width(self.ty, code, self.bin_width(op, l, r))
            }
            // Div/rem by zero stops the sim like the interpreter (math
            // fault); the helpers are emitted by emit_math_helpers.
            BinOp::Div => {
                self.uses_divrem.set(true);
                format!("self.hdl_div({lhs}, {rhs})")
            }
            BinOp::Rem | BinOp::Mod => {
                self.uses_divrem.set(true);
                format!("self.hdl_rem({lhs}, {rhs})")
            }
            _ => unreachable!("not an arithmetic binop: {op:?}"),
        }
    }

    pub(super) fn gen_bin_shift(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let lhs = self.gen_expr(l);
        let rhs = self.gen_expr(r);
        let ty = self.ty;
        // A huge shift amount must not truncate when cast to u32.
        let amount_rhs = if ty == "u128" {
            format!("({rhs}) as u64")
        } else {
            rhs
        };
        let amount = format!("u32::try_from({amount_rhs}).unwrap_or(u32::MAX)");
        if op == BinOp::Shl {
            let code = format!("({lhs}).checked_shl({amount}).unwrap_or(0{ty})");
            mask_width(ty, code, self.expr_width(l))
        } else {
            format!("({lhs}).checked_shr({amount}).unwrap_or(0{ty})")
        }
    }

    pub(super) fn gen_bin_sar(&self, l: &Expr, r: &Expr) -> String {
        let lhs = self.gen_expr(l);
        let rhs = self.gen_expr(r);
        let width = self.expr_width(l).max(1);
        if width > 64 {
            return self.gen_bin_sar_wide(&lhs, &rhs, width);
        }
        let extension = if width == 64 {
            "value".to_string()
        } else {
            let sign = 1u64 << (width - 1);
            let fill = u64::MAX << width;
            format!("if value & {sign} != 0 {{ value | {fill} }} else {{ value }}")
        };
        let code = format!(
            "{{ let value = {lhs}; let amount = (({rhs}) as u32) % 64; let extended = {extension}; ((extended as i64) >> amount) as u64 }}"
        );
        cast_width(self.ty, code, width)
    }

    fn gen_bin_sar_wide(&self, lhs: &str, rhs: &str, width: usize) -> String {
        let mask = if width == 128 {
            u128::MAX
        } else {
            (1u128 << width) - 1
        };
        let sign = 1u128 << (width - 1);
        let high_fill = if width == 128 { 0 } else { u128::MAX << width };
        let code = format!(
            "{{ let value = ({lhs}) & {mask}u128; let amount = ({rhs}) as u64; let negative = value & {sign}u128 != 0; if amount >= {width}u64 {{ if negative {{ {mask}u128 }} else {{ 0u128 }} }} else {{ let extended = if negative {{ value | {high_fill}u128 }} else {{ value }}; ((extended as i128) >> (amount as u32)) as u128 & {mask}u128 }} }}"
        );
        cast_width(self.ty, code, width)
    }

    pub(super) fn gen_bin_rotate(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let lhs = self.gen_expr(l);
        let rhs = self.gen_expr(r);
        let width = self.expr_width(l).max(1);
        let modulus = width.min(64);
        let amount = format!("((({rhs}) as u32) % {modulus})");
        let code = if width >= 64 {
            let method = if op == BinOp::Rol {
                "rotate_left"
            } else {
                "rotate_right"
            };
            format!("((({lhs}) as u64).{method}({amount}))")
        } else {
            let mask = (1u64 << width) - 1;
            let (first, second) = if op == BinOp::Rol {
                ("value << amount", format!("value >> ({width} - amount)"))
            } else {
                ("value >> amount", format!("value << ({width} - amount)"))
            };
            format!(
                "{{ let value = (({lhs}) as u64) & {mask}; let amount = {amount}; if amount == 0 {{ value }} else {{ (({first}) | ({second})) & {mask} }} }}"
            )
        };
        cast_width(self.ty, code, width)
    }

    pub(super) fn gen_bin_bitwise(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let lhs = self.gen_expr(l);
        let rhs = self.gen_expr(r);
        let ty = self.ty;
        match op {
            BinOp::BAnd => format!("{lhs} & {rhs}"),
            BinOp::BOr => format!("{lhs} | {rhs}"),
            BinOp::BXor => format!("{lhs} ^ {rhs}"),
            BinOp::BNand | BinOp::BNor | BinOp::BXnor => {
                let w = self.expr_width(l).max(self.expr_width(r));
                let inner = match op {
                    BinOp::BNand => format!("!({lhs} & {rhs})"),
                    BinOp::BNor => format!("!({lhs} | {rhs})"),
                    _ => format!("!({lhs} ^ {rhs})"),
                };
                mask_width(ty, inner, w)
            }
            _ => unreachable!("not a bitwise binop: {op:?}"),
        }
    }

    pub(super) fn gen_bin_compare(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let lhs = self.gen_expr(l);
        let rhs = self.gen_expr(r);
        let ty = self.ty;
        match op {
            BinOp::Eq | BinOp::EqStrict => format!("{ty}::from({lhs} == {rhs})"),
            BinOp::Ne | BinOp::NeStrict => format!("{ty}::from({lhs} != {rhs})"),
            BinOp::Lt => format!("{ty}::from({lhs} < {rhs})"),
            BinOp::Le => format!("{ty}::from({lhs} <= {rhs})"),
            BinOp::Gt => format!("{ty}::from({lhs} > {rhs})"),
            BinOp::Ge => format!("{ty}::from({lhs} >= {rhs})"),
            BinOp::LogAnd => format!("{ty}::from({lhs} != 0 && {rhs} != 0)"),
            BinOp::LogOr => format!("{ty}::from({lhs} != 0 || {rhs} != 0)"),
            _ => unreachable!("not a comparison binop: {op:?}"),
        }
    }

    fn bin_width(&self, op: BinOp, l: &Expr, r: &Expr) -> usize {
        let wl = self.expr_width(l);
        let wr = self.expr_width(r);
        if op == BinOp::Mul {
            wl.saturating_add(wr).saturating_add(1)
        } else {
            wl.max(wr)
        }
    }

    /// Generate an f64 expression for any operand (real or integer).
    /// Real-typed operands decode their bit pattern; integer operands
    /// convert as signed at their own width (matching the interpreter's
    /// `operand_f64_flagged`).
    pub(super) fn gen_operand_f64(&self, e: &Expr) -> String {
        match e {
            Expr::Real(x) => format!("{}_f64", x),
            Expr::Sig(sid) if super::real::sig_is_real(self.flat, *sid) => {
                format!("f64::from_bits(self.sig[{sid}])")
            }
            Expr::Bin { op, l, r } if super::real::expr_is_real(self.flat, e) => {
                self.gen_bin_real(*op, l, r)
            }
            Expr::Un { op, e: inner } if super::real::expr_is_real(self.flat, e) => {
                self.gen_un_real(*op, inner)
            }
            Expr::Cond { c, t, e: els } if super::real::expr_is_real(self.flat, e) => {
                let c_code = self.gen_expr(c);
                let t_code = self.gen_operand_f64(t);
                let e_code = self.gen_operand_f64(els);
                format!("if ({c_code}) != 0 {{ {t_code} }} else {{ {e_code} }}")
            }
            Expr::Signed(inner) | Expr::Stream { e: inner, .. } => self.gen_operand_f64(inner),
            Expr::Resize { e: inner, .. } if super::real::expr_is_real(self.flat, inner) => {
                self.gen_operand_f64(inner)
            }
            _ => {
                let code = self.gen_expr(e);
                let width = self.expr_width(e);
                self.gen_int_to_f64(&code, width)
            }
        }
    }

    /// Convert an integer expression to f64, decoding as signed at the
    /// given width (matching the interpreter's sign-aware conversion).
    fn gen_int_to_f64(&self, code: &str, width: usize) -> String {
        if width == 0 || width > 64 {
            return format!("({code} as i64) as f64");
        }
        if width < 64 {
            let shift = 64 - width;
            format!("((({code}) << {shift}) as i64 >> {shift}) as f64")
        } else {
            format!("({code} as i64) as f64")
        }
    }

    /// Generate f64 code for a real-typed binary arithmetic operation.
    /// Returns an f64 expression (caller wraps with `.to_bits()`).
    pub(super) fn gen_bin_real(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        self.uses_real.set(true);
        let lhs = self.gen_operand_f64(l);
        let rhs = self.gen_operand_f64(r);
        match op {
            BinOp::Add => format!("hdl_ftz({lhs} + {rhs})"),
            BinOp::Sub => format!("hdl_ftz({lhs} - {rhs})"),
            BinOp::Mul => format!("hdl_ftz({lhs} * {rhs})"),
            BinOp::Div => format!("hdl_ftz({lhs} / {rhs})"),
            BinOp::Mod | BinOp::Rem => format!("hdl_ftz({lhs} % {rhs})"),
            BinOp::Pow => format!("hdl_ftz({lhs}.powf({rhs}))"),
            _ => format!("0.0_f64"),
        }
    }

    /// Generate code for a comparison with real operands.
    /// Returns a `u64` expression (0 or 1), matching the interpreter's
    /// 1-bit comparison result.
    pub(super) fn gen_bin_real_compare(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        let ty = self.ty;
        let lhs = self.gen_operand_f64(l);
        let rhs = self.gen_operand_f64(r);
        match op {
            BinOp::Eq | BinOp::EqStrict => format!("{ty}::from({lhs} == {rhs})"),
            BinOp::Ne | BinOp::NeStrict => format!("{ty}::from({lhs} != {rhs})"),
            BinOp::Lt => format!("{ty}::from({lhs} < {rhs})"),
            BinOp::Le => format!("{ty}::from({lhs} <= {rhs})"),
            BinOp::Gt => format!("{ty}::from({lhs} > {rhs})"),
            BinOp::Ge => format!("{ty}::from({lhs} >= {rhs})"),
            _ => format!("0{ty}"),
        }
    }

    /// Generate f64 code for a real-typed unary operation.
    /// Returns an f64 expression (caller wraps with `.to_bits()`).
    pub(super) fn gen_un_real(&self, op: UnOp, e: &Expr) -> String {
        let inner = self.gen_operand_f64(e);
        match op {
            UnOp::Neg => format!("(-{inner})"),
            UnOp::Pos => inner,
            UnOp::Abs => format!("{inner}.abs()"),
            _ => format!("0.0_f64"),
        }
    }
}
