//! Read-only constant-array support for AOT: `$const_idx` folded-literal
//! element reads and `__const_<name>` materialized memory signals.
//!
//! VHDL array-typed constants lower in two ways, both read-only:
//! - `$const_idx(val, i, w)` — element `i` (MSB-first) of a flat folded
//!   literal `val` with element width `w`; the index may be dynamic.
//! - `Idx(Sig(__const_<name>), i)` — a word read on a hidden memory signal
//!   materialized by `materialize_const_array`; emitted here as a plain
//!   Rust array initialized once at construction.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId};
use std::fmt::Write as _;

/// True when any dot-separated component of a flat hierarchical signal
/// name carries the `__const_` prefix. Flat names are `{instance_path}.
/// {module_name}`; the hidden const prefix sits on the module-level name
/// (the leaf, or an intermediate component when `hidden_const_name`
/// embeds a generate path), not at the start of the full path.
fn has_const_prefix(name: &str) -> bool {
    name.split('.')
        .any(|part| part.starts_with(hdl_ir::internal_names::CONST_MEM_PREFIX))
}

/// True for read-only materialized-constant memories (`__const_<name>`).
pub(super) fn is_const_mem(flat: &Flat, sid: SigId) -> bool {
    let sig = &flat.signals[sid as usize];
    sig.mem.is_some() && has_const_prefix(&sig.name)
}

/// True for any memory-backed signal (const or read-write).
pub(super) fn is_mem(flat: &Flat, sid: SigId) -> bool {
    flat.signals[sid as usize].mem.is_some()
}

/// True for a read-write (non-`__const_`) memory signal.
pub(super) fn is_rw_mem(flat: &Flat, sid: SigId) -> bool {
    let sig = &flat.signals[sid as usize];
    sig.mem.is_some() && !has_const_prefix(&sig.name)
}

/// Total flat width of a signal: element width × depth for memories,
/// plain width otherwise.
pub(super) fn mem_flat_width(flat: &Flat, sid: SigId) -> usize {
    let sig = &flat.signals[sid as usize];
    match sig.mem {
        Some(depth) => sig.width.saturating_mul(depth.max(1)),
        None => sig.width,
    }
}

/// Effective width of a signal for AOT type-checking and width limits.
/// Const memories are stored as Rust arrays `[ty; depth]`, so only the
/// element width matters — their total flat width is unbounded. All
/// other signals (including read-write memories stored flat in
/// `self.sig[sid]`) use the total flat width.
pub(super) fn aot_sig_width(flat: &Flat, sid: SigId) -> usize {
    let sig = &flat.signals[sid as usize];
    if is_const_mem(flat, sid) {
        sig.width.max(1)
    } else {
        mem_flat_width(flat, sid)
    }
}

/// Validate the base literal width of a `$const_idx(val, i, w)` call.
/// The base is emitted as a single Rust literal, so it must fit in u128.
pub(super) fn check_const_idx_base_width(args: &[Expr]) -> Result<(), String> {
    if let Expr::Lit(v) = &args[0] {
        if v.width() > 128 {
            return Err(format!("$const_idx base is {} bits (>128)", v.width()));
        }
    }
    Ok(())
}

/// Code string for the element-width bit mask of a memory word.
pub(super) fn mem_elem_mask(ty: &str, elem_w: usize) -> String {
    if elem_w >= 128 {
        format!("{ty}::MAX")
    } else {
        format!("{}{ty}", (1u128 << elem_w) - 1)
    }
}

/// Validate a `$const_idx(val, i, w)` call's arguments: the base and element
/// width must be literals; the index may be any supported expression.
pub(super) fn check_const_idx_args(args: &[Expr]) -> Result<(), String> {
    if !matches!(&args[0], Expr::Lit(_)) || !matches!(&args[2], Expr::Lit(_)) {
        return Err("non-constant $const_idx base/width".into());
    }
    Ok(())
}

/// Static width of a `$const_idx` call: the element width from the third
/// argument (a literal at every lowering site), matching the interpreter.
pub(super) fn const_idx_width(args: &[Expr]) -> usize {
    match &args[2] {
        Expr::Lit(wv) => super::codegen::value_to_u128(wv).max(1) as usize,
        _ => 64,
    }
}

/// Static width of an `Idx` read: the element width for a memory word
/// read (const or read-write), 1 for a plain bit-select.
pub(super) fn idx_width(flat: &Flat, e: &Expr) -> usize {
    match e {
        Expr::Sig(sid) if is_mem(flat, *sid) => flat.signals[*sid as usize].width.max(1),
        _ => 1,
    }
}

/// Collect the const memories of a design as (sig_id, field_name, depth,
/// elem_width) for struct emission.
pub(super) fn collect_const_mems(flat: &Flat) -> Vec<(SigId, String, usize, usize)> {
    flat.signals
        .iter()
        .enumerate()
        .filter(|(_, s)| s.mem.is_some() && has_const_prefix(&s.name))
        .map(|(i, s)| {
            (
                i as SigId,
                format!("const_mem_{i}"),
                s.mem.unwrap_or(0),
                s.width.max(1),
            )
        })
        .collect()
}

impl Codegen<'_> {
    /// Field name of the Rust array backing a const memory, if `sid` is one.
    pub(super) fn const_mem_field(&self, sid: SigId) -> Option<&str> {
        self.const_mems
            .iter()
            .find(|(id, _, _, _)| *id == sid)
            .map(|(_, name, _, _)| name.as_str())
    }

    /// Per-word init value for a const memory: word `w` is sliced from the
    /// flat init `Value` exactly like the interpreter's `init_mems` (word 0
    /// is the most-significant element). Returns 0 when there is no init.
    pub(super) fn const_mem_word_init(&self, sid: SigId, word: usize) -> u128 {
        let sig = &self.flat.signals[sid as usize];
        let Some(depth) = sig.mem else {
            return 0;
        };
        let w = sig.width.max(1);
        let Some(v) = &sig.init else {
            return 0;
        };
        if v.width() < w * depth {
            return 0;
        }
        let total = v.width();
        super::codegen::value_to_u128(&v.slice(total - 1 - word * w, total - (word + 1) * w))
    }

    /// `$const_idx(val, i, w)`: element `i` (MSB-first) of a flat constant
    /// array with element width `w`. `val` and `w` are literals (validated
    /// by check_caps); `i` may be dynamic. Matches the interpreter's
    /// `eval_const_idx`: element `a` is `v.slice(total-1-a*w, total-(a+1)*w)`,
    /// out-of-range reads return X (0 in 2-state AOT).
    pub(super) fn gen_const_idx(&self, args: &[Expr]) -> String {
        let ty = self.ty;
        let Expr::Lit(v) = &args[0] else {
            return format!("0{ty}");
        };
        let Expr::Lit(wv) = &args[2] else {
            return format!("0{ty}");
        };
        let i = &args[1];
        let total = v.width();
        let elem_w = super::codegen::value_to_u128(wv).max(1) as usize;
        if elem_w == 0 || total < elem_w {
            return format!("0{ty}");
        }
        let num_elems = total / elem_w;
        let val_u128 = super::codegen::value_to_u128(v);
        let mask = if elem_w >= 128 {
            format!("{ty}::MAX")
        } else {
            format!("{}{ty}", (1u128 << elem_w) - 1)
        };
        match self.const_eval(i) {
            Some(idx) => {
                let idx = idx as usize;
                if idx >= num_elems {
                    return format!("0{ty}");
                }
                let shift = total - (idx + 1) * elem_w;
                if shift == 0 {
                    format!("({val_u128}{ty} & {mask})")
                } else {
                    format!("(({val_u128}{ty} >> {shift}) & {mask})")
                }
            }
            None => {
                let idx_code = self.gen_expr(i);
                format!(
                    "(if ({idx_code}) < {num_elems}{ty} {{ (({val_u128}{ty} >> ({total}{ty} - (({idx_code}) + 1) * {elem_w}{ty}))) & {mask} }} else {{ 0{ty} }})"
                )
            }
        }
    }

    /// Emit the struct fields for all const memories.
    pub(super) fn emit_const_mem_fields(&mut self) {
        let ty = self.ty;
        for (_, name, depth, _) in &self.const_mems {
            writeln!(self.out, "    {name}: [{ty}; {depth}],")
                .expect("write to String is infallible");
        }
    }

    /// Emit the constructor initializers for all const memories.
    pub(super) fn emit_const_mem_ctor(&mut self) {
        let ty = self.ty;
        for (sid, name, depth, _) in &self.const_mems {
            let inits: Vec<String> = (0..*depth)
                .map(|w| format!("{}{ty}", self.const_mem_word_init(*sid, w)))
                .collect();
            writeln!(self.out, "            {name}: [{}],", inits.join(", "))
                .expect("write to String is infallible");
        }
    }

    /// Index read: a word read on a read-only const memory emits an array
    /// index; a word read on a read-write memory emits a part-select from
    /// the flat `self.sig[sid]` value (element `k` is MSB-first at shift
    /// `(depth - 1 - k) * elem_width`); anything else is a plain
    /// bit-select. The interpreter bounds-checks the index (out-of-range
    /// reads return X); AOT is 2-state so clamp to 0.
    pub(super) fn gen_idx(&self, e: &Expr, i: &Expr) -> String {
        let ty = self.ty;
        if let Expr::Sig(sid) = e {
            if let Some(widx) = self.wide_index(*sid) {
                if let Some(idx) = self.const_eval(i) {
                    return format!("self.wide_read({widx}, {idx}, 1)");
                }
            }
            if let Some(field) = self.const_mem_field(*sid) {
                let depth = self.flat.signals[*sid as usize].mem.unwrap_or(0);
                let idx = self.gen_expr(i);
                return format!(
                    "(if ({idx}) < {depth}{ty} {{ self.{field}[({idx}) as usize] }} else {{ 0{ty} }})"
                );
            }
            if is_rw_mem(self.flat, *sid) {
                return self.gen_rw_mem_idx(*sid, i);
            }
        }
        let inner = self.gen_expr(e);
        match self.const_eval(i) {
            Some(idx) => format!("(({inner} >> {idx}) & 1{ty})"),
            None => format!("(({inner} >> {}) & 1{ty})", self.gen_expr(i)),
        }
    }

    /// Word read on a read-write memory: part-select from the flat
    /// `self.sig[sid]` value. Element `k` (MSB-first) sits at bit offset
    /// `(depth - 1 - k) * elem_width`.
    fn gen_rw_mem_idx(&self, sid: SigId, i: &Expr) -> String {
        let ty = self.ty;
        let sig = &self.flat.signals[sid as usize];
        let elem_w = sig.width.max(1);
        let depth = sig.mem.unwrap_or(0).max(1);
        let mask = mem_elem_mask(ty, elem_w);
        match self.const_eval(i) {
            Some(idx) => {
                let idx = idx as usize;
                if idx >= depth {
                    return format!("0{ty}");
                }
                let shift = (depth - 1 - idx) * elem_w;
                if shift == 0 {
                    format!("(self.sig[{sid}] & {mask})")
                } else {
                    format!("((self.sig[{sid}] >> {shift}) & {mask})")
                }
            }
            None => {
                let idx = self.gen_expr(i);
                format!(
                    "(if ({idx}) < {depth}{ty} {{ ((self.sig[{sid}] >> (({depth}{ty} - 1 - ({idx})) * {elem_w}{ty})) & {mask}) }} else {{ 0{ty} }})"
                )
            }
        }
    }
}
