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
use super::const_shift::is_shift;
use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::value::{BinOp, UnOp};
use hdl_ir::{Expr, ShapeBind, SigId, Value};
use std::fmt::Write as _;

pub(super) mod body;
pub(super) mod check;
pub(super) mod dynlocal;
pub(super) mod dynlocal_growth;
pub(super) mod lookup;
pub(super) mod proc;
pub(super) mod real;
pub(super) mod reject;
pub(super) mod syscall_ok;
pub(super) mod uplevel;
pub(super) mod wide;
pub(super) mod write;

pub(super) use check::{
    call_width, check_fallback, expr_is_real, supported_function, supported_procedure,
};
pub(super) use lookup::find_function;
pub(super) use reject::take_cause;

fn is_reduction(op: UnOp) -> bool {
    matches!(
        op,
        UnOp::RedAnd | UnOp::RedOr | UnOp::RedXor | UnOp::RedNand | UnOp::RedNor | UnOp::RedXnor
    )
}

pub(super) fn is_unit_result(op: UnOp) -> bool {
    op == UnOp::Not || is_reduction(op)
}

pub(super) fn is_comparison(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq
            | BinOp::Ne
            | BinOp::EqStrict
            | BinOp::NeStrict
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
    )
}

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
    let hidden = check::hidden_slot_ids(f);
    let uplevel = uplevel_slots(f);
    let write_up = proc::write_uplevel_slots(cg, f);
    writeln!(cg.out, "impl Sim {{").expect("write to String is infallible");
    writeln!(cg.out, "    #[allow(unused_assignments)]").expect("write to String is infallible");
    write!(cg.out, "    fn func{idx}(&self").expect("write to String is infallible");
    for i in 0..f.arity {
        write!(cg.out, ", arg{i}: {ty}").expect("write to String is infallible");
    }
    // Hidden shape slots ride as extra parameters, seeded from the call's
    // shape binds (gen_call) — the interpreter's fill_hidden binding.
    for &sid in &hidden {
        write!(cg.out, ", {}: {ty}", names[sid as usize]).expect("write to String is infallible");
    }
    emit_uplevel_params(cg, &names, &uplevel, &write_up);
    writeln!(cg.out, ") -> {ty} {{").expect("write to String is infallible");
    for (slot, name) in names.iter().enumerate() {
        if slot == 0
            || (slot > f.arity
                && !hidden.contains(&(slot as SigId))
                && !uplevel.contains(&(slot as SigId)))
        {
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

fn emit_uplevel_params(
    cg: &mut Codegen,
    names: &[String],
    uplevel: &[SigId],
    write_up: &[(SigId, SigId)],
) {
    let ty = cg.ty;
    for &sid in uplevel {
        if write_up.iter().any(|&(shadow, _)| shadow == sid) {
            write!(cg.out, ", mut {}: {ty}", names[sid as usize])
                .expect("write to String is infallible");
        } else {
            write!(cg.out, ", {}: {ty}", names[sid as usize])
                .expect("write to String is infallible");
        }
    }
}

/// Map each slot to a Rust variable name: slot 0 → `ret`, arguments →
/// `arg{i}`, hidden shape slots → `shape{slot}` (extra call parameters),
/// Shadow slot IDs of all uplevel references, in ascending slot order.
/// Written shadows are mutable frame cells; none writes back to flat state.
pub(super) fn uplevel_slots(f: &FlatFunc) -> Vec<SigId> {
    let mut slots: Vec<SigId> = f.uplevel.iter().map(|&(shadow, _)| shadow).collect();
    slots.sort_unstable();
    slots
}

/// Uplevel (shadow slot, enclosing flat id) pairs in parameter order.
pub(super) fn uplevel_pairs(f: &FlatFunc) -> Vec<(SigId, SigId)> {
    let mut pairs = f.uplevel.clone();
    pairs.sort_by_key(|&(shadow, _)| shadow);
    pairs
}

/// other locals → `slot{n}`. Uplevel shadow slots → `uplevel{slot}`
/// (extra call parameters seeded from the enclosing flat signal).
pub(super) fn slot_names(f: &FlatFunc) -> Vec<String> {
    let hidden = check::hidden_slot_ids(f);
    let uplevel = uplevel_slots(f);
    (0..f.slots.len())
        .map(|slot| {
            if slot == 0 {
                "ret".to_string()
            } else if slot <= f.arity {
                format!("arg{}", slot - 1)
            } else if hidden.contains(&(slot as SigId)) {
                format!("shape{slot}")
            } else if uplevel.contains(&(slot as SigId)) {
                format!("uplevel{slot}")
            } else {
                format!("slot{slot}")
            }
        })
        .collect()
}

/// Generate a call to a supported function, masking each argument to its
/// formal width. Shape-bound formals pass the actual unmasked (the
/// interpreter keeps the actual at its full width — the slot is a lower
/// bound, never a truncation); the callee's hidden shape slots follow as
/// extra arguments seeded from the call's shape binds (or the recorded
/// fallback), mirroring the interpreter's `fill_hidden`.
pub(super) fn gen_call(cg: &Codegen, idx: usize, args: &[Expr], shapes: &[ShapeBind]) -> String {
    let f = &cg.flat.functions[idx];
    let mut call = format!("self.func{idx}(");
    let mut first = true;
    for i in 0..f.arity {
        if !first {
            call.push_str(", ");
        }
        first = false;
        // Omitted trailing actuals seed from the formals' interface
        // defaults (the interpreter's binding: the stored default,
        // resized to the slot — the check gates defaults to known
        // values that fit, so masking matches).
        let code = match args.get(i) {
            Some(arg) => cg.gen_expr(arg),
            None => default_seed(f.defaults.get(i)),
        };
        if check::is_shape_bound(f, i) {
            call.push_str(&code);
            continue;
        }
        let formal_width = f.slots[i + 1];
        if formal_width < 128 {
            let mask = (1u128 << formal_width) - 1;
            call.push_str(&format!("(({code}) & {mask})"));
        } else {
            call.push_str(&code);
        }
    }
    // Hidden shape slots, in slot order, seeded from the call's binds.
    for (_, expr) in hidden_slot_values(f, shapes) {
        if !first {
            call.push_str(", ");
        }
        first = false;
        call.push_str(&cg.gen_expr(&expr));
    }
    // Uplevel shadow slots, in slot order, seeded from the enclosing flat
    // signals — mirrors the kernel's call-time shadow seed.
    for &(_, enclosing) in &uplevel_pairs(f) {
        if !first {
            call.push_str(", ");
        }
        first = false;
        call.push_str(&format!("self.sig[{enclosing}]"));
    }
    call.push(')');
    format!("self.call_guard(|| {call})")
}

/// The (slot, value-expression) pairs for a callee's hidden shape slots
/// at one call site, in ascending slot order. Each shape-bound formal
/// contributes its lo/asc/per-dim slots; a missing bind (or a missing
/// per-dim entry) takes the formal's recorded fallback, mirroring the
/// interpreter's `fill_hidden`. Slots shared between lo and dims[0].lo
/// are emitted once.
pub(super) fn hidden_slot_values(f: &FlatFunc, shapes: &[ShapeBind]) -> Vec<(SigId, Expr)> {
    let mut values: Vec<(SigId, Expr)> = Vec::new();
    fn push(sid: SigId, e: Expr, values: &mut Vec<(SigId, Expr)>) {
        if !values.iter().any(|&(s, _)| s == sid) {
            values.push((sid, e));
        }
    }
    for h in &f.hidden {
        let bind = shapes.iter().find(|b| b.formal == h.formal);
        let fb_lo = || Expr::Lit(Value::from_u64(32, h.fb_lo.max(0) as u64));
        push(
            h.lo,
            bind.map(|b| b.lo.clone()).unwrap_or_else(fb_lo),
            &mut values,
        );
        push(
            h.asc,
            bind.map(|b| b.asc.clone())
                .unwrap_or_else(|| Expr::Lit(Value::from_u64(32, h.fb_asc as u64))),
            &mut values,
        );
        for (d, &(lod, nd)) in h.dims.iter().enumerate() {
            let (lo_e, n_e) = match bind.and_then(|b| b.dims.get(d)) {
                Some((lo, n)) => (lo.clone(), n.clone()),
                None => (fb_lo(), Expr::Lit(Value::from_u64(32, 1))),
            };
            push(lod, lo_e, &mut values);
            push(nd, n_e, &mut values);
        }
    }
    values.sort_by_key(|&(sid, _)| sid);
    values
}

/// Bits literal for an omitted actual's interface default; `0` is
/// unreachable when the capability check passed (every omitted formal
/// carries a known default), kept defensive for direct codegen calls.
pub(super) fn default_seed(default: Option<&Option<Value>>) -> String {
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
/// comparisons return one bit; everything else takes the wider operand.
fn bin_width(
    op: BinOp,
    l: &Expr,
    r: &Expr,
    widths: &[usize],
    flat: Option<(&Flat, usize)>,
) -> usize {
    let wl = func_expr_width(l, widths, flat);
    let wr = func_expr_width(r, widths, flat);
    if is_comparison(op) {
        1
    } else if is_shift(op) {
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
        Expr::Un { op, .. } if is_unit_result(*op) => 1,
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
    pub fn gen_user_call(&self, name: &str, args: &[Expr], shapes: &[ShapeBind]) -> String {
        let arg_real = |arg: &Expr| self.expr_is_real(arg);
        let callee = if let Some(caller) = self.func_call_index {
            lookup::find_callee(self.flat, name, args, &arg_real, caller)
        } else {
            find_function(self.flat, name, args, &arg_real)
        };
        match callee {
            Some(idx) => gen_call(self, idx, args, shapes),
            None => format!("0{}", self.ty),
        }
    }
}
