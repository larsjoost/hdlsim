//! The LRM 1076 §8.1 short-circuit discriminator: which `and`/`or`
//! expressions lower as `LogAnd`/`LogOr` (the kernel's short-circuit
//! control forms) instead of the eager bitwise `BAnd`/`BOr` — predefined
//! operators on BOOLEAN/BIT operands only.

use super::*;

/// Operators whose predefined result is BOOLEAN (the comparison family
/// plus the short-circuit logical forms) — one arm of the §8.1
/// short-circuit operand classification.
fn is_boolean_result_op(op: &BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::EqM
            | BinOp::NeM
            | BinOp::LtM
            | BinOp::LeM
            | BinOp::GtM
            | BinOp::GeM
            | BinOp::LogAnd
            | BinOp::LogOr
    )
}

impl<'a> Lower<'a> {
    /// The LRM 1076 §8.1 short-circuit discriminator: the predefined
    /// `and`/`or` on BOOLEAN or BIT operands is a short-circuit control
    /// form — the right operand must not be evaluated when the left
    /// decides the result. Lowered as `LogAnd`/`LogOr` (the kernel's
    /// value-level logical op) so both evaluators can skip the right
    /// operand; a concurrent-assign condition calling an out-of-domain
    /// function in its right operand (`rdy='1' and b*log(a)<log(high)`
    /// with rdy unknown) fired the disk's LOG assert on every sweep
    /// otherwise. The logic-table operators (std_ulogic operands,
    /// vectors, `nand`/`nor`/`xor`/`xnor`) stay bitwise `BAnd`/`BOr` —
    /// user-defined overloads never short-circuit.
    pub(super) fn short_circuit_logical(
        &self,
        op: BinOp,
        op_text: &str,
        l: &Expr,
        r: &Expr,
    ) -> BinOp {
        if !matches!(op, BinOp::BAnd | BinOp::BOr)
            || !(op_text.eq_ignore_ascii_case("and") || op_text.eq_ignore_ascii_case("or"))
        {
            return op;
        }
        let lb = self.sc_operand_boolean(l);
        let rb = self.sc_operand_boolean(r);
        // One side resolving boolean makes a literal (unresolvable) other
        // side boolean too — VHDL type rules leave no other reading; both
        // unresolvable or any logic-typed side keeps the eager form.
        let boolean = matches!(
            (lb, rb),
            (Some(true), Some(true)) | (Some(true), None) | (None, Some(true))
        );
        if boolean {
            if op == BinOp::BAnd {
                BinOp::LogAnd
            } else {
                BinOp::LogOr
            }
        } else {
            op
        }
    }

    /// Operand classification for the short-circuit discriminator:
    /// `Some(true)` = definitely BOOLEAN/BIT (a comparison or logical
    /// result, an object or function result of that mark), `Some(false)`
    /// = definitely a logic type (std_ulogic and the vectors), `None` =
    /// unresolvable here (literals, unrecorded operators).
    fn sc_operand_boolean(&self, e: &Expr) -> Option<bool> {
        match e {
            Expr::Bin { op, .. } if is_boolean_result_op(op) => Some(true),
            Expr::Sig(s) => {
                let tm = self.sig_type.get(s).cloned().unwrap_or_default();
                if tm.is_empty() {
                    None
                } else {
                    Some(matches!(tm.as_str(), "boolean" | "bit"))
                }
            }
            Expr::Call { name, .. } => {
                // A ret-specialization suffix (`key#ret_ty`) names the
                // return type directly.
                if let Some(mark) = name.rsplit('#').next() {
                    if matches!(mark.to_ascii_lowercase().as_str(), "boolean" | "bit") {
                        return Some(true);
                    }
                }
                let base = name.split('#').next().unwrap_or(name);
                let (_, cands) = self.func_cands(base)?;
                if cands.is_empty() {
                    return None;
                }
                let all_bool = cands
                    .iter()
                    .all(|f| matches!(f.ret_ty.to_ascii_lowercase().as_str(), "boolean" | "bit"));
                let any_bool = cands
                    .iter()
                    .any(|f| matches!(f.ret_ty.to_ascii_lowercase().as_str(), "boolean" | "bit"));
                if all_bool {
                    Some(true)
                } else if any_bool {
                    None
                } else {
                    Some(false)
                }
            }
            _ => None,
        }
    }
}
