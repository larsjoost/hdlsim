//! Constant evaluation and Rust code generation for expressions:
//! IR expression nodes → Rust code strings.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::Expr;

/// Replicate counts must be exactly emittable: the codegen folds the count
/// at compile time, so a count its folder cannot evaluate, cannot represent
/// at the expression width (unmasked wraps the kernel truncates), or that
/// folds to zero (the interpreter yields X, which the AOT subset cannot
/// represent) keeps the explicit interpreter fallback instead of emitting a
/// wrong value.
/// Effective replicate count: the 2-state const_eval result, or in
/// 4-state mode the X-aware evaluation — a constant expression whose
/// value has X bits yields count 0 (the interpreter's to_u64() returns
/// None and unwrap_or(0) applies); a known value yields that value.
pub(super) fn effective_count(count: &Expr) -> Option<u128> {
    if let Some(n) = super::expr::const_eval(count) {
        return Some(n);
    }
    if crate::commands::run_options().aot_4state {
        if let Some((val, x_mask)) = super::const_x::const_eval_x(count) {
            return Some(if x_mask == 0 { val } else { 0 });
        }
    }
    None
}

pub(super) fn check_replicate_count(flat: &Flat, count: &Expr, inner: &Expr) -> Result<(), String> {
    let Some(n) = effective_count(count) else {
        return Err("inexact replicate count".into());
    };
    let four_state = crate::commands::run_options().aot_4state;
    if (n == 0 && !four_state) || super::expr::expr_width(flat, inner) == 0 {
        return Err("zero replicate count".into());
    }
    let w = super::expr::expr_width(flat, count);
    if w < 128 && n >= (1u128 << w) {
        return Err("inexact replicate count".into());
    }
    Ok(())
}

impl Codegen<'_> {
    /// Evaluate a constant expression to a u128 value. Returns None if
    /// the expression is not compile-time constant.
    pub fn const_eval(&self, e: &Expr) -> Option<u128> {
        super::expr::const_eval(e)
    }

    pub fn gen_expr(&self, e: &Expr) -> String {
        let ty = self.ty;
        if let Some(code) = self.try_gen_expr_real(e) {
            return code;
        }
        // Compound expressions are wrapped in parens so every interpolation
        // site (gen_bin operands, assign RHS, concat parts, …) is safe:
        // without this, `~(a & b)` emitted `(!a & b)` — the operator bound
        // only to the first token of the inner expression.
        let code = match e {
            Expr::Lit(v) => return format!("{}{ty}", super::codegen::value_to_u128(v)),
            Expr::Sig(sid) => return self.gen_sig_ref(*sid),
            Expr::SigAttr { sig, attr } => return self.gen_sig_attr(*sig, attr),
            Expr::Call { name, args, shapes } => {
                if let Some(code) = self.gen_builtin_call(name, args) {
                    return code;
                }
                if name == hdl_ir::internal_names::FUNC_CONST_IDX && args.len() == 3 {
                    return self.gen_const_idx(args);
                }
                return self.gen_user_call(name, args, shapes);
            }
            Expr::Un { op, e } => self.gen_un(*op, e),
            Expr::Bin { op, l, r } => self.gen_bin(*op, l, r),
            Expr::Signed(e) => self.gen_expr(e),
            Expr::ToString { e, .. } => self.gen_tostring_char(e),
            Expr::Rising(e) => self.gen_edge(e, true),
            Expr::Falling(e) => self.gen_edge(e, false),
            Expr::Prev(e) => self.gen_prev(e),
            Expr::ToInt(e) => self.gen_to_int(e),
            Expr::Resize { e, width, signed } => self.gen_resize(e, *width, *signed),
            Expr::Cond { c, t, e } => self.gen_cond(c, t, e),
            Expr::Concat(parts) => self.gen_concat(parts),
            Expr::Sel { e, msb, lsb } => self.gen_sel(e, msb, lsb),
            Expr::Idx { e, i } => self.gen_idx(e, i),
            Expr::Replicate { count, e } => self.gen_replicate(count, e),
            Expr::Stream { e, slice } => self.gen_stream(e, *slice),
            _ => return format!("0{ty}"),
        };
        format!("({code})")
    }

    fn gen_to_int(&self, e: &Expr) -> String {
        if self.expr_is_real(e) {
            // integer(r): round to the nearest integer, ties away from zero
            // (VHDL LRM) — the interpreter's `eval_to_int` contract. The
            // operand's gen_expr is its u64 IEEE-754 pattern.
            format!(
                "((f64::from_bits(({}) as u64).round() as i64) as u64)",
                self.gen_operand_f64(e)
            )
        } else {
            let signed = self.expr_signed(e);
            self.gen_resize(e, 32, signed)
        }
    }

    fn gen_cond(&self, c: &Expr, t: &Expr, e: &Expr) -> String {
        let cond = self.gen_expr(c);
        let then = self.gen_expr(t);
        let els = self.gen_expr(e);
        format!("if {cond} != 0 {{ {then} }} else {{ {els} }}")
    }

    /// Generate code for a builtin system-function call. Returns `None` when
    /// the call is not a recognized builtin (caller falls through to
    /// user-function handling). Extracted from `gen_expr` to keep that
    /// function under the 50-line split standard.
    fn gen_builtin_call(&self, name: &str, args: &[Expr]) -> Option<String> {
        let ty = self.ty;
        if super::expr::is_current_time_call(name, args) {
            return Some(format!("self.time as {ty}"));
        }
        if super::expr::is_random_call(name, args) {
            self.uses_rng.set(true);
            return Some(format!("self.next_random() as {ty}"));
        }
        if super::expr::is_clog2_call(name, args) {
            let n = self.gen_expr(&args[0]);
            return Some(format!(
                "{{ let n = ({n}) as u64; if n <= 1 {{ 0{ty} }} else {{ (64 - (n - 1).leading_zeros()) as {ty} }} }}"
            ));
        }
        if super::expr::is_urandom_range_call(name, args) {
            self.uses_rng.set(true);
            let (lo, hi) = if args.len() == 1 {
                (
                    "0i64".to_string(),
                    format!("({}) as i64", self.gen_expr(&args[0])),
                )
            } else {
                (
                    format!("({}) as i64", self.gen_expr(&args[0])),
                    format!("({}) as i64", self.gen_expr(&args[1])),
                )
            };
            return Some(format!(
                "(self.urandom_range({lo}, {hi}).unwrap_or(0) as u32) as {ty}"
            ));
        }
        None
    }

    fn gen_concat(&self, parts: &[Expr]) -> String {
        let ty = self.ty;
        let mut result = String::new();
        let widths: Vec<usize> = parts.iter().map(|p| self.expr_width(p)).collect();
        for (i, part) in parts.iter().enumerate() {
            let code = self.gen_expr(part);
            let shift: usize = widths[i + 1..].iter().sum();
            if i == 0 {
                result = if shift == 0 {
                    code
                } else {
                    format!("({code} << {shift})")
                };
            } else if shift == 0 {
                result = format!("{result} | {code}");
            } else {
                result = format!("{result} | ({code} << {shift})");
            }
        }
        if result.is_empty() {
            format!("0{ty}")
        } else {
            result
        }
    }

    /// Division/remainder codegen. A constant non-zero divisor cannot
    /// fault — plain `/`/`%` matches the interpreter exactly and needs no
    /// `&mut self` helper (function-body methods are `&self`, so the
    /// faulting `hdl_div`/`hdl_rem` helpers are unreachable there).
    pub(super) fn gen_divrem(&self, op: BinOp, r: &Expr, lhs: &str, rhs: &str) -> String {
        let (p, h) = match op {
            BinOp::Div => ("/", "hdl_div"),
            _ => ("%", "hdl_rem"),
        };
        if self.const_eval(r).is_some_and(|d| d != 0) {
            format!("({lhs} {p} {rhs})")
        } else {
            self.uses_divrem.set(true);
            format!("self.{h}({lhs}, {rhs})")
        }
    }

    /// The width expression a dynamic `hdl_sel` clamps against. A
    /// shape-bound formal's value width is runtime-determined (hidden
    /// size slot × element width) — emit the same expression
    /// `gen_sig_attr` produces for 'length. Anything else keeps the
    /// static width as a `{ty}` literal.
    fn sel_base_width(&self, e: &Expr) -> String {
        let ty = self.ty;
        if self.func_slot_widths.is_some() {
            if let Expr::Sig(sid) = e {
                let idx = *sid as usize;
                if let Some(fi) = self.func_call_index {
                    let f = &self.flat.functions[fi];
                    if idx >= 1 && idx <= f.arity {
                        let formal = idx - 1;
                        if super::funcall::check::is_shape_bound(f, formal) {
                            return self.gen_sig_attr(*sid, "length");
                        }
                    }
                }
            }
        }
        format!("{}{ty}", self.expr_width(e))
    }

    pub(super) fn gen_sel(&self, e: &Expr, msb: &Expr, lsb: &Expr) -> String {
        let ty = self.ty;
        // Signal-storage paths key on flat.signals; a function-body slot
        // id is a frame local, not a signal — skip them there.
        if self.func_slot_widths.is_none() {
            if let Some(code) = self.gen_signal_sel(e, msb, lsb) {
                return code;
            }
        }
        let inner = self.gen_expr(e);
        match (self.const_eval(msb), self.const_eval(lsb)) {
            (Some(m), Some(l)) => {
                // Clamp the bounds like the kernel's Value::slice (and the
                // dynamic hdl_sel helper): m = min(m, w-1), l = min(l, m).
                // Unclamped, a position out-of-range constant select emits
                // a shift past the storage word, which rustc rejects.
                let bits = if ty == "u64" { 64 } else { 128 };
                let w = self.expr_width(e).min(bits).max(1) as u128;
                let m = m.min(w - 1);
                let l = l.min(m);
                let width = m - l + 1;
                if width >= 128 {
                    format!("({inner} >> {l})")
                } else {
                    let mask = (1u128 << width) - 1;
                    format!("(({inner} >> {l}) & {mask}{ty})")
                }
            }
            _ => {
                self.uses_dynamic_sel.set(true);
                let msb = self.gen_expr(msb);
                let lsb = self.gen_expr(lsb);
                // A shape-bound formal's value width is runtime-determined
                // (hidden size slot × element width) — pass the width
                // expression so hdl_sel clamps against the actual's width,
                // not the element-width placeholder. Anything else keeps
                // the static width as a literal.
                let inner_width = self.sel_base_width(e);
                format!("self.hdl_sel({inner}, {msb}, {lsb}, {inner_width})")
            }
        }
    }

    /// The signal-storage part-select paths of `gen_sel`: constant-indexed
    /// memory reads, wide memory word selects, and wide whole-signal
    /// part reads — all keyed on `flat.signals`, so they apply only
    /// outside function bodies. `None` falls through to expression-level
    /// codegen.
    fn gen_signal_sel(&self, e: &Expr, msb: &Expr, lsb: &Expr) -> Option<String> {
        if let Some(code) = self.gen_const_idx_sel(e, msb, lsb) {
            return Some(code);
        }
        if let Expr::Idx { e: idx_e, i } = e {
            if let Expr::Sig(sid) = &**idx_e {
                if let Some(code) = self.gen_wide_const_mem_sel(*sid, i, msb, lsb) {
                    return Some(code);
                }
            }
        }
        if let Expr::Sig(sid) = e {
            if let Some(widx) = self.wide_index(*sid) {
                if let (Some(m), Some(l)) = (self.const_eval(msb), self.const_eval(lsb)) {
                    let width = m - l + 1;
                    return Some(format!("self.wide_read({widx}, {l}, {width})"));
                }
            }
        }
        None
    }

    fn gen_replicate(&self, count: &Expr, e: &Expr) -> String {
        let ty = self.ty;
        let inner = self.gen_expr(e);
        let w = self.expr_width(e);
        match effective_count(count) {
            Some(n) if n > 0 && w > 0 => {
                let n = n as usize;
                let mut result = format!("({inner})");
                for i in 1..n {
                    result = format!("{result} | (({inner}) << {})", i * w);
                }
                result
            }
            _ => format!("0{ty}"),
        }
    }

    fn gen_un(&self, op: UnOp, e: &Expr) -> String {
        let inner = self.gen_expr(e);
        let ty = self.ty;
        match op {
            UnOp::BNot => {
                let width = self.expr_width(e);
                if width >= 128 {
                    format!("!{inner}")
                } else {
                    format!("(!{inner}) & {}{ty}", (1u128 << width) - 1)
                }
            }
            UnOp::Neg => super::expr::mask_width(
                self.ty,
                format!("({inner}).wrapping_neg()"),
                self.expr_width(e),
            ),
            UnOp::Not => format!("{ty}::from({inner} == 0)"),
            UnOp::Pos => inner,
            UnOp::Abs => self.gen_abs(e, &inner),
            UnOp::RedAnd
            | UnOp::RedNand
            | UnOp::RedOr
            | UnOp::RedNor
            | UnOp::RedXor
            | UnOp::RedXnor => self.gen_reduction(op, &inner, self.expr_width(e)),
        }
    }

    fn gen_abs(&self, e: &Expr, inner: &str) -> String {
        let ty = self.ty;
        let width = self.expr_width(e).max(1);
        if width > 64 {
            let code = format!(
                "{{ let value = ({inner}) as u64; (value as i64).unsigned_abs() as u128 }}"
            );
            return super::expr::mask_width(ty, code, width);
        }
        let mask = if width == 64 && ty == "u64" {
            "u64::MAX".to_string()
        } else {
            format!("{}{ty}", (1u128 << width) - 1)
        };
        let sign = format!("{}{ty}", 1u128 << (width - 1));
        format!(
            "{{ let value = ({inner}) & {mask}; if value & {sign} != 0 {{ value.wrapping_neg() & {mask} }} else {{ value }} }}"
        )
    }

    /// Reduction operators (`&sig`, `|sig`, `^sig` and inverses). The
    /// operand is masked to its expression width first: intermediate
    /// values can carry garbage above their nominal width.
    fn gen_reduction(&self, op: UnOp, inner: &str, width: usize) -> String {
        let ty = self.ty;
        let (masked, full) = if width >= 128 {
            (inner.to_string(), format!("{ty}::MAX"))
        } else {
            let mask = (1u128 << width) - 1;
            (format!("({inner}) & {mask}{ty}"), format!("{mask}{ty}"))
        };
        match op {
            UnOp::RedAnd => format!("{ty}::from({masked} == {full})"),
            UnOp::RedNand => format!("{ty}::from({masked} != {full})"),
            UnOp::RedOr => format!("{ty}::from({masked} != 0)"),
            UnOp::RedNor => format!("{ty}::from({masked} == 0)"),
            UnOp::RedXor => format!("{ty}::from(({masked}).count_ones() % 2 == 1)"),
            UnOp::RedXnor => format!("{ty}::from(({masked}).count_ones() % 2 == 0)"),
            _ => unreachable!("not a reduction op: {op:?}"),
        }
    }

    /// Matching relational (<?, <=?, >?, >=?) dispatch. In 4-state mode
    /// the interpreter's compare_ord_m propagates X identically to regular
    /// relational, so route through gen_compare_x. Otherwise use the
    /// literal-choice matching path.
    fn gen_matching_rel_x(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        if self.aot_4state() {
            let regular = match op {
                BinOp::LtM => BinOp::Lt,
                BinOp::LeM => BinOp::Le,
                BinOp::GtM => BinOp::Gt,
                BinOp::GeM => BinOp::Ge,
                _ => unreachable!(),
            };
            let lhs = self.gen_expr(l);
            let rhs = self.gen_expr(r);
            return self.gen_compare_x(regular, l, r, &lhs, &rhs);
        }
        self.gen_matching_rel(op, l, r)
    }

    fn gen_bin(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        if let Some(code) = self.gen_string_comparison(op, l, r) {
            return code;
        }
        self.gen_bin_numeric(op, l, r)
    }

    fn gen_bin_numeric(&self, op: BinOp, l: &Expr, r: &Expr) -> String {
        if let Some(code) = self.try_gen_bin_real_compare(op, l, r) {
            return code;
        }
        if matches!(op, BinOp::EqM | BinOp::NeM) {
            return self.gen_matching_eq(op, l, r);
        }
        if matches!(op, BinOp::LtM | BinOp::LeM | BinOp::GtM | BinOp::GeM) {
            return self.gen_matching_rel_x(op, l, r);
        }
        if matches!(op, BinOp::LogAnd | BinOp::LogOr) {
            return self.gen_bin_compare(op, l, r);
        }
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            return self.gen_bin_shift(op, l, r);
        }
        if op == BinOp::Sar {
            return self.gen_bin_sar(l, r);
        }
        if matches!(op, BinOp::Rol | BinOp::Ror) {
            return self.gen_bin_rotate(op, l, r);
        }
        if op == BinOp::Pow {
            return self.gen_bin_pow(l, r);
        }
        let l_signed = self.expr_signed(l);
        let r_signed = self.expr_signed(r);
        if l_signed || r_signed {
            return self.gen_bin_signed(op, l, r, l_signed, r_signed);
        }
        match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem | BinOp::Mod => {
                self.gen_bin_arith(op, l, r)
            }
            BinOp::Shl | BinOp::Shr => self.gen_bin_shift(op, l, r),
            BinOp::BAnd | BinOp::BOr | BinOp::BXor | BinOp::BNand | BinOp::BNor | BinOp::BXnor => {
                self.gen_bin_bitwise(op, l, r)
            }
            BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::LogAnd
            | BinOp::LogOr => self.gen_bin_compare(op, l, r),
            _ => unreachable!("binop rejected by check_binop: {op:?}"),
        }
    }

    /// Resize a shift amount to the left operand's width, matching the
    /// interpreter's `eval_bin_signed`: when either operand is signed,
    /// both are resized to the result width (left width for shifts)
    /// before the binop — the shift amount is sign-extended (signed) or
    /// zero-extended/truncated (unsigned) to the left width.
    pub(super) fn resize_shift_amount(&self, l: &Expr, r: &Expr, rhs: &str) -> String {
        let l_signed = self.expr_signed(l);
        let r_signed = self.expr_signed(r);
        if !l_signed && !r_signed {
            return rhs.to_string();
        }
        let ty = self.ty;
        let lhs_w = self.expr_width(l).max(1);
        let rhs_w = self.expr_width(r).max(1);
        let mask = if lhs_w >= 128 {
            format!("{ty}::MAX")
        } else {
            format!("{}{ty}", (1u128 << lhs_w) - 1)
        };
        if r_signed && rhs_w < lhs_w {
            let sign_bit = format!("(({rhs}) >> {}) & 1{ty}", rhs_w - 1);
            let fill = if lhs_w >= 128 {
                format!("{ty}::MAX")
            } else {
                format!("{}{ty}", ((1u128 << lhs_w) - 1) ^ ((1u128 << rhs_w) - 1))
            };
            format!("((({rhs}) & {mask}) | (({sign_bit}) * {fill}))")
        } else {
            format!("(({rhs}) & {mask})")
        }
    }
}
