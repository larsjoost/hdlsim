use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::Expr;

fn fixed_width(flat: &Flat, e: &Expr, boolean: bool, enum_lits: &[String]) -> Option<usize> {
    if boolean || !enum_lits.is_empty() || super::expr::expr_width(flat, e) != 1 {
        return None;
    }
    Some(8)
}

pub(super) fn expr_width(flat: &Flat, e: &Expr) -> Option<usize> {
    let Expr::ToString {
        e,
        boolean,
        enum_lits,
    } = e
    else {
        return None;
    };
    fixed_width(flat, e, *boolean, enum_lits)
}

pub(super) fn check(flat: &Flat, e: &Expr) -> Result<(), String> {
    let Expr::ToString {
        e,
        boolean,
        enum_lits,
    } = e
    else {
        return Err("unsupported expr".into());
    };
    if fixed_width(flat, e, *boolean, enum_lits).is_none() {
        return Err("unsupported tostring expr".into());
    }
    super::check::check_expr(flat, e)
}

impl Codegen<'_> {
    pub(super) fn gen_tostring_char(&self, e: &Expr) -> String {
        let value = self.gen_expr(e);
        let ty = self.ty;
        format!("({ty}::from(0x30u8) + (({value}) & 1))")
    }
}
