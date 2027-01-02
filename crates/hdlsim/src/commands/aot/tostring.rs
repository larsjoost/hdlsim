use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::internal_names::FUNC_REAL_IMAGE;
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, Stmt};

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

pub(super) fn is_image_call(name: &str) -> bool {
    name == FUNC_REAL_IMAGE
}

fn radix(name: &str) -> Option<u32> {
    match name {
        "to_hstring" => Some(16),
        "to_ostring" => Some(8),
        "to_bstring" => Some(2),
        _ => None,
    }
}

pub(super) fn is_radix_call(name: &str) -> bool {
    radix(name).is_some()
}

pub(super) fn string_shape(e: &Expr) -> bool {
    match e {
        Expr::Lit(_) => super::expr::lit_string(e).is_some(),
        Expr::ToString { .. } => true,
        Expr::Call { name, .. } => is_image_call(name),
        Expr::Concat(parts) => parts.iter().all(string_shape),
        Expr::Signed(inner) | Expr::Resize { e: inner, .. } => string_shape(inner),
        Expr::Sel { .. } => true,
        _ => false,
    }
}

fn dynamic_image(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::ToString {
            e: inner,
            boolean,
            enum_lits,
        } => fixed_width(flat, inner, *boolean, enum_lits).is_none(),
        Expr::Call { name, .. } => is_image_call(name),
        Expr::Signed(inner) | Expr::Resize { e: inner, .. } => dynamic_image(flat, inner),
        Expr::Concat(parts) => parts.iter().any(|part| dynamic_image(flat, part)),
        _ => false,
    }
}

fn dynamic_comparison(flat: &Flat, op: BinOp, l: &Expr, r: &Expr) -> bool {
    matches!(
        op,
        BinOp::Eq | BinOp::Ne | BinOp::EqStrict | BinOp::NeStrict
    ) && (dynamic_image(flat, l) || dynamic_image(flat, r))
}

fn exact_x_operand(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::Lit(v) => v.width() <= 128,
        Expr::Sig(sid) => {
            !super::wide::is_wide(flat, *sid) && !super::const_mem::is_const_mem(flat, *sid)
        }
        Expr::Signed(inner) | Expr::Resize { e: inner, .. } | Expr::Stream { e: inner, .. } => {
            exact_x_operand(flat, inner)
        }
        Expr::Sel { e, msb, lsb } => {
            exact_x_operand(flat, e) && exact_x_operand(flat, msb) && exact_x_operand(flat, lsb)
        }
        Expr::Idx { e, i } => exact_x_operand(flat, e) && exact_x_operand(flat, i),
        Expr::Un { op: UnOp::BNot, e } => exact_x_operand(flat, e),
        Expr::Bin { op, l, r } => match op {
            BinOp::EqStrict | BinOp::NeStrict | BinOp::EqM | BinOp::NeM => true,
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::BAnd
            | BinOp::BOr
            | BinOp::BXor => exact_x_operand(flat, l) && exact_x_operand(flat, r),
            _ => false,
        },
        Expr::Replicate { count, e } => {
            super::expr::const_eval(count).is_some() && exact_x_operand(flat, e)
        }
        _ => false,
    }
}

fn known_rhs(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::Real(_) => true,
        Expr::Lit(v) => v.is_known(),
        Expr::Un {
            op: UnOp::Neg | UnOp::Pos | UnOp::Abs,
            e: inner,
        } if super::real::expr_is_real(flat, inner) => known_rhs(flat, inner),
        Expr::Signed(inner) | Expr::Resize { e: inner, .. }
            if super::real::expr_is_real(flat, inner) =>
        {
            known_rhs(flat, inner)
        }
        _ => super::const_x::const_eval_x(e).is_some_and(|(_, x_mask)| x_mask == 0),
    }
}

fn known_2state_design(flat: &Flat) -> bool {
    if !flat
        .signals
        .iter()
        .all(|sig| sig.init.as_ref().is_some_and(|v| v.is_known()))
    {
        return false;
    }
    let mut known = true;
    let mut check_stmt = |stmt: &Stmt| {
        if let Stmt::Assign { rhs, .. }
        | Stmt::AssignDelayed { rhs, .. }
        | Stmt::ProcContAssign { rhs, .. } = stmt
        {
            known &= known_rhs(flat, rhs);
        }
    };
    for proc in &flat.procs {
        super::delayed::walk_stmt(&proc.body, &mut check_stmt);
    }
    for function in flat.functions.iter().filter(|f| !f.uplevel.is_empty()) {
        super::delayed::walk_stmt(&function.body, &mut check_stmt);
    }
    for assign in &flat.assigns {
        known &= known_rhs(flat, &assign.rhs);
    }
    known
}

fn known_2state_operand(flat: &Flat, e: &Expr) -> bool {
    match e {
        Expr::Sig(_) => known_2state_design(flat),
        Expr::Signed(inner)
        | Expr::Resize { e: inner, .. }
        | Expr::Stream { e: inner, .. }
        | Expr::ToInt(inner)
        | Expr::Un { e: inner, .. } => known_2state_operand(flat, inner),
        Expr::Bin { op, l, r } => known_2state_bin(flat, *op, l, r),
        Expr::Cond { c, t, e } => {
            known_2state_operand(flat, c)
                && known_2state_operand(flat, t)
                && known_2state_operand(flat, e)
        }
        Expr::Concat(parts) => parts.iter().all(|part| known_2state_operand(flat, part)),
        Expr::Replicate { count, e } => {
            known_2state_operand(flat, count) && known_2state_operand(flat, e)
        }
        _ => known_rhs(flat, e),
    }
}

fn known_2state_bin(flat: &Flat, op: BinOp, l: &Expr, r: &Expr) -> bool {
    if !known_2state_operand(flat, l) || !known_2state_operand(flat, r) {
        return false;
    }
    match op {
        BinOp::Div | BinOp::Mod | BinOp::Rem => {
            super::expr::const_eval(r).is_some_and(|value| value != 0)
        }
        BinOp::Rol | BinOp::Ror => super::expr::const_eval(r).is_some(),
        BinOp::Add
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
        | BinOp::LogAnd
        | BinOp::LogOr => true,
        BinOp::BAnd | BinOp::BOr | BinOp::BXor | BinOp::BNand | BinOp::BNor | BinOp::BXnor => {
            super::expr::expr_width(flat, l) == super::expr::expr_width(flat, r)
        }
        _ => false,
    }
}

fn operand_x_supported(flat: &Flat, e: &Expr) -> bool {
    known_2state_operand(flat, e)
        || (crate::commands::run_options().aot_4state && exact_x_operand(flat, e))
}

fn image_operand(flat: &Flat, e: &Expr, boolean: bool, enum_lits: &[String]) -> Result<(), String> {
    let width = super::expr::expr_width(flat, e);
    if crate::commands::run_options().aot_4state && width == 1 && !boolean && enum_lits.is_empty() {
        return Err("unsupported tostring expr".into());
    }
    check_report_operand(flat, e)
}

pub(super) fn check_report_operand(flat: &Flat, e: &Expr) -> Result<(), String> {
    let width = super::expr::expr_width(flat, e);
    if width == 0 || width > 128 {
        return Err("unsupported tostring expr".into());
    }
    super::check::check_expr(flat, e)?;
    if operand_x_supported(flat, e) {
        Ok(())
    } else {
        Err("unsupported tostring expr".into())
    }
}

pub(super) fn check_image_call(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    if !is_image_call(name) || args.len() != 1 {
        return Err("unsupported tostring expr".into());
    }
    check_report_operand(flat, &args[0])
}

pub(super) fn check_report_call(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    if is_image_call(name) {
        return check_image_call(flat, name, args);
    }
    if !is_radix_call(name) || args.len() != 1 {
        return Err("unsupported tostring expr".into());
    }
    check_report_operand(flat, &args[0])
}

fn string_operand(flat: &Flat, e: &Expr) -> Result<(), String> {
    match e {
        Expr::Lit(_) if super::expr::lit_string(e).is_some() => Ok(()),
        Expr::ToString {
            e: inner,
            boolean,
            enum_lits,
        } => image_operand(flat, inner, *boolean, enum_lits),
        Expr::Call { name, args, .. } => check_image_call(flat, name, args),
        Expr::Concat(parts) => parts.iter().try_for_each(|part| string_operand(flat, part)),
        Expr::Signed(inner) | Expr::Resize { e: inner, .. } => string_operand(flat, inner),
        _ => Err("unsupported tostring expr".into()),
    }
}

pub(super) fn check_string_comparison(
    flat: &Flat,
    op: BinOp,
    l: &Expr,
    r: &Expr,
) -> Option<Result<(), String>> {
    dynamic_comparison(flat, op, l, r)
        .then(|| string_operand(flat, l).and_then(|()| string_operand(flat, r)))
}

impl Codegen<'_> {
    pub(super) fn gen_tostring_char(&self, e: &Expr) -> String {
        let value = self.gen_expr(e);
        let ty = self.ty;
        format!("({ty}::from(0x30u8) + (({value}) & 1))")
    }

    pub(super) fn gen_string_comparison(&self, op: BinOp, l: &Expr, r: &Expr) -> Option<String> {
        if !dynamic_comparison(self.flat, op, l, r) {
            return None;
        }
        let lhs = self.report_message_code(l);
        let rhs = self.report_message_code(r);
        let ty = self.ty;
        let code = match op {
            BinOp::Eq | BinOp::EqStrict => format!("{ty}::from({lhs} == {rhs})"),
            BinOp::Ne | BinOp::NeStrict => format!("{ty}::from({lhs} != {rhs})"),
            _ => return None,
        };
        Some(code)
    }

    pub(super) fn gen_real_image_call(&self, args: &[Expr]) -> String {
        let Some(arg) = args.first() else {
            return "\"x\".to_string()".to_string();
        };
        let value = self.gen_expr(arg);
        let x_mask = if self.aot_4state() {
            self.gen_expr_x(arg)
        } else {
            format!("0{}", self.ty)
        };
        self.uses_image.set(true);
        format!("Self::hdl_real_image(({value}) as u128, ({x_mask}) as u128)")
    }

    pub(super) fn gen_radix_call(&self, name: &str, args: &[Expr]) -> String {
        let (Some(arg), Some(radix)) = (args.first(), radix(name)) else {
            return "\"x\".to_string()".to_string();
        };
        let value = self.gen_expr(arg);
        let x_mask = if self.aot_4state() {
            self.gen_expr_x(arg)
        } else {
            format!("0{}", self.ty)
        };
        let width = self.expr_width(arg);
        self.uses_radix.set(true);
        format!("Self::hdl_radix_string(({value}) as u128, ({x_mask}) as u128, {width}, {radix})")
    }
}
