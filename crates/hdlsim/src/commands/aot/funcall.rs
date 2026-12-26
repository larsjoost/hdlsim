//! Runtime function call support for AOT codegen.
//!
//! User-defined functions whose bodies stay within a simple subset (slot
//! assignments, proven bit/part-select writes, if/else, plain case, blocks,
//! returns, and proven nested calls) are emitted as Rust methods on `Sim`
//! and called directly from generated code, instead of falling back to the
//! interpreter. `check` is the capability-analysis half of this module —
//! what gets accepted, and how call sites resolve; everything here is the
//! emission half.
//!
//! Slot layout in a `FlatFunc` body: slot 0 is the return value, slots
//! 1..=arity are the input arguments, slots arity+1.. are locals. When
//! generating a function body, `Codegen.func_slot_names` maps each slot id
//! to its Rust variable name so `Expr::Sig(slot)` reads/writes locals
//! rather than `self.sig[...]`.

use super::codegen::Codegen;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::value::BinOp;
use hdl_ir::{Expr, SigId, Value};
use std::fmt::Write as _;

pub(super) mod body;
pub(super) mod check;
pub(super) mod dynlocal;
pub(super) mod lookup;
pub(super) mod real;
pub(super) mod reject;
pub(super) mod wide;
pub(super) mod write;

pub(super) use check::{call_width, check_fallback, expr_is_real, supported_function};
pub(super) use lookup::find_function;
pub(super) use reject::take_cause;

/// Emit all supported function definitions as `impl Sim` methods.
pub(super) fn emit_functions(cg: &mut Codegen) {
    let indices: Vec<usize> = cg
        .flat
        .functions
        .iter()
        .enumerate()
        .filter(|(idx, _)| supported_function(cg.flat, *idx))
        .map(|(i, _)| i)
        .collect();
    for idx in indices {
        emit_function(cg, idx);
    }
}

fn emit_function(cg: &mut Codegen, idx: usize) {
    let f = &cg.flat.functions[idx];
    let ty = cg.ty;
    let names = slot_names(f);
    writeln!(cg.out, "impl Sim {{").expect("write to String is infallible");
    writeln!(cg.out, "    #[allow(unused_assignments)]").expect("write to String is infallible");
    write!(cg.out, "    fn func{idx}(&self").expect("write to String is infallible");
    for i in 0..f.arity {
        write!(cg.out, ", arg{i}: {ty}").expect("write to String is infallible");
    }
    writeln!(cg.out, ") -> {ty} {{").expect("write to String is infallible");
    for (slot, name) in names.iter().enumerate() {
        if slot == 0 || slot > f.arity {
            writeln!(cg.out, "        let mut {name}: {ty} = 0;")
                .expect("write to String is infallible");
        }
    }
    cg.func_slot_names = Some(names.clone());
    cg.func_slot_widths = Some(f.slots.clone());
    cg.func_call_index = Some(idx);
    cg.emit_stmt(&f.body, 2);
    cg.func_slot_names = None;
    cg.func_slot_widths = None;
    cg.func_call_index = None;
    writeln!(cg.out, "        {}", names[0]).expect("write to String is infallible");
    writeln!(cg.out, "    }}").expect("write to String is infallible");
    writeln!(cg.out, "}}").expect("write to String is infallible");
    writeln!(cg.out).expect("write to String is infallible");
}

/// Map each slot to a Rust variable name: slot 0 → `ret`, arguments →
/// `arg{i}`, locals → `slot{n}`.
fn slot_names(f: &FlatFunc) -> Vec<String> {
    (0..f.slots.len())
        .map(|slot| {
            if slot == 0 {
                "ret".to_string()
            } else if slot <= f.arity {
                format!("arg{}", slot - 1)
            } else {
                format!("slot{slot}")
            }
        })
        .collect()
}

/// Generate a call to a supported function, masking each argument to its
/// formal width.
pub(super) fn gen_call(cg: &Codegen, idx: usize, args: &[Expr]) -> String {
    let f = &cg.flat.functions[idx];
    let mut call = format!("self.func{idx}(");
    for i in 0..f.arity {
        if i > 0 {
            call.push_str(", ");
        }
        // Omitted trailing actuals seed from the formals' interface
        // defaults (the interpreter's binding: the stored default,
        // resized to the slot — the check gates defaults to known
        // values that fit, so masking matches).
        let code = match args.get(i) {
            Some(arg) => cg.gen_expr(arg),
            None => default_seed(f.defaults.get(i)),
        };
        let formal_width = f.slots[i + 1];
        if formal_width < 128 {
            let mask = (1u128 << formal_width) - 1;
            call.push_str(&format!("(({code}) & {mask})"));
        } else {
            call.push_str(&code);
        }
    }
    call.push(')');
    call
}

/// Bits literal for an omitted actual's interface default; `0` is
/// unreachable when the capability check passed (every omitted formal
/// carries a known default), kept defensive for direct codegen calls.
fn default_seed(default: Option<&Option<Value>>) -> String {
    default
        .and_then(|d| d.as_ref())
        .and_then(|v| v.to_u64())
        .map(|val| val.to_string())
        .unwrap_or_else(|| "0".to_string())
}

/// In function-body context, resolve `Expr::Sig(slot)` to a local
/// variable name. Returns `None` outside function-body codegen.
pub(super) fn gen_slot_ref(cg: &Codegen, sid: SigId) -> Option<String> {
    let names = cg.func_slot_names.as_ref()?;
    let idx = sid as usize;
    Some(
        names
            .get(idx)
            .cloned()
            .unwrap_or_else(|| format!("0{}", cg.ty)),
    )
}

/// In function-body context, emit an assignment to a slot local.
/// Returns `None` outside function-body codegen or for non-slot LHS.
pub(super) fn emit_slot_assign(cg: &mut Codegen, sid: SigId, rhs_code: &str, pad: &str) -> bool {
    let Some(names) = cg.func_slot_names.clone() else {
        return false;
    };
    let Some(widths) = cg.func_slot_widths.clone() else {
        return false;
    };
    let idx = sid as usize;
    if idx >= names.len() {
        return false;
    }
    let Some(width) = widths.get(idx) else {
        return false;
    };
    let rhs_code = super::expr::mask_width(cg.ty, rhs_code.to_string(), *width);
    writeln!(cg.out, "{pad}{} = {rhs_code};", names[idx]).expect("write to String is infallible");
    true
}

/// In function-body context, emit a `return` statement.
/// Returns `None` outside function-body codegen.
pub(super) fn emit_func_return(cg: &mut Codegen, e: &Expr, pad: &str) -> bool {
    if cg.func_slot_names.is_none() {
        return false;
    }
    let Some(widths) = cg.func_slot_widths.clone() else {
        return false;
    };
    let Some(width) = widths.first() else {
        return false;
    };
    let code = cg.gen_expr(e);
    let code = super::expr::mask_width(cg.ty, code, *width);
    let ret = cg.func_slot_names.as_ref().expect("checked above")[0].clone();
    writeln!(cg.out, "{pad}{ret} = {code};").expect("write to String is infallible");
    writeln!(cg.out, "{pad}return {ret};").expect("write to String is infallible");
    true
}

/// Expression width in function-body context: `Expr::Sig(slot)` reads the
/// width from the function's slot table rather than `flat.signals`.
/// A known literal bound as u128, for width computations.
fn lit_bound(expr: &Expr) -> Option<u128> {
    let Expr::Lit(v) = expr else {
        return None;
    };
    if !v.is_known() || v.width() > 64 {
        return None;
    }
    Some(u128::from(v.to_u64()?))
}

/// Width of a binary expression: shifts keep the left operand's width,
/// a multiply grows by the sum of the widths (plus one carry bit),
/// everything else takes the wider operand.
fn bin_width(
    op: BinOp,
    l: &Expr,
    r: &Expr,
    widths: &[usize],
    flat: Option<(&Flat, usize)>,
) -> usize {
    let wl = func_expr_width(l, widths, flat);
    let wr = func_expr_width(r, widths, flat);
    if matches!(
        op,
        BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
    ) {
        wl.max(1)
    } else if op == BinOp::Mul {
        wl.saturating_add(wr).saturating_add(1).max(1)
    } else {
        wl.max(wr).max(1)
    }
}

pub(super) fn func_expr_width(e: &Expr, widths: &[usize], flat: Option<(&Flat, usize)>) -> usize {
    if let Some((flat, caller)) = flat {
        if let Some(f) = flat.functions.get(caller) {
            if let Some(w) = real::expr_width_if_real(Some((flat, caller)), f, e) {
                return w;
            }
        }
    }
    match e {
        Expr::Lit(v) => v.width(),
        Expr::Sig(slot) => widths.get(*slot as usize).copied().unwrap_or(1).max(1),
        Expr::Signed(e) | Expr::Prev(e) => func_expr_width(e, widths, flat),
        Expr::Rising(_) | Expr::Falling(_) => 1,
        Expr::Un { e, .. } => func_expr_width(e, widths, flat),
        Expr::Bin { op, l, r } => bin_width(*op, l, r, widths, flat),
        Expr::Cond { t, e, .. } => {
            func_expr_width(t, widths, flat).max(func_expr_width(e, widths, flat))
        }
        Expr::ToInt(_) => 32,
        Expr::Resize { width, .. } => *width,
        Expr::Replicate { count, e } => {
            let w = func_expr_width(e, widths, flat);
            let n = match count.as_ref() {
                Expr::Lit(v) if v.width() <= 64 => v.to_u64(),
                _ => return 0,
            };
            w.saturating_mul(n.unwrap_or(1).max(1) as usize).max(1)
        }
        Expr::Concat(parts) => parts.iter().map(|p| func_expr_width(p, widths, flat)).sum(),
        Expr::Sel { e, msb, lsb } => {
            // A field select's value width is the field's, not the base
            // slot's: the interpreter reads `slice(msb, lsb)` (len =
            // msb-lsb+1 bits) and the codegen extracts the same range.
            // Literal in-range bounds give the exact width; anything
            // else stays at the base width (conservative).
            let base = func_expr_width(e, widths, flat);
            match (lit_bound(msb), lit_bound(lsb)) {
                (Some(m), Some(l)) if l <= m && m < base as u128 => (m - l + 1) as usize,
                _ => base.max(1),
            }
        }
        Expr::Idx { e, .. } | Expr::Stream { e, .. } => func_expr_width(e, widths, flat).max(1),
        Expr::Call { name, args, .. } => flat
            .and_then(|(flat, caller)| {
                let caller_f = &flat.functions[caller];
                let arg_real = |arg: &Expr| {
                    super::funcall::real::expr_is_real(Some((flat, caller)), caller_f, arg)
                };
                lookup::find_callee(flat, name, args, &arg_real, caller)
                    .map(|idx| flat.functions[idx].ret_width.max(1))
            })
            .unwrap_or(64),
        _ => 64,
    }
}

/// Expression signedness in function-body context: slot references are
/// locals and treated as unsigned in the AOT function subset.
fn func_expr_signed(e: &Expr) -> bool {
    match e {
        Expr::Signed(_) => true,
        Expr::Sig(_) => false,
        Expr::Un { e, .. } => func_expr_signed(e),
        Expr::Bin { op, l, r } => {
            if matches!(
                op,
                BinOp::Shl | BinOp::Shr | BinOp::Sar | BinOp::Rol | BinOp::Ror
            ) {
                func_expr_signed(l)
            } else {
                func_expr_signed(l) && func_expr_signed(r)
            }
        }
        Expr::Resize { signed, e, .. } => *signed || func_expr_signed(e),
        Expr::Stream { e, .. } => func_expr_signed(e),
        _ => false,
    }
}

impl Codegen<'_> {
    /// Compute the bit width of an expression for masking purposes.
    /// In function-body context, `Expr::Sig(slot)` widths come from the
    /// function's slot widths rather than `flat.signals`.
    pub fn expr_width(&self, e: &Expr) -> usize {
        if let Some(widths) = &self.func_slot_widths {
            let context = self.func_call_index.map(|caller| (self.flat, caller));
            return func_expr_width(e, widths, context);
        }
        super::expr::expr_width(self.flat, e)
    }

    /// Signedness of an expression. In function-body context, slot
    /// references are locals (treated as unsigned in the AOT subset)
    /// rather than global signals.
    pub fn expr_signed(&self, e: &Expr) -> bool {
        if self.func_slot_widths.is_some() {
            return func_expr_signed(e);
        }
        super::check::expr_signed(self.flat, e)
    }

    /// Generate a signal reference, handling function-body slot context.
    pub fn gen_sig_ref(&self, sid: SigId) -> String {
        let ty = self.ty;
        if let Some(code) = gen_slot_ref(self, sid) {
            return code;
        }
        if super::wide::is_wide(self.flat, sid) {
            return format!("0{ty}");
        }
        format!("self.sig[{sid}]")
    }

    /// Generate a user function call, or `0{ty}` when unsupported.
    pub fn gen_user_call(&self, name: &str, args: &[Expr]) -> String {
        let arg_real = |arg: &Expr| self.expr_is_real(arg);
        let callee = if let Some(caller) = self.func_call_index {
            lookup::find_callee(self.flat, name, args, &arg_real, caller)
        } else {
            find_function(self.flat, name, args, &arg_real)
        };
        match callee {
            Some(idx) => gen_call(self, idx, args),
            None => format!("0{}", self.ty),
        }
    }
}
