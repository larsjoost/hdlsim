//! The expression compiler: `Expr` tree → flat `Op` stream (see
//! `sim/bytecode.rs`). Split into small per-shape emitters to stay under the
//! standards line limit; they all recurse through [`Simulator::emit_expr`].
//!
//! Child module of `sim::bytecode` so it can read the kernel's private
//! fields, the same pattern as `sim/ckpt.rs`.

use super::{ExprCode, Op};
use crate::sim::Simulator;
use hdl_ir::value::Value;
use hdl_ir::Expr;

/// Per-compile scratch: the op stream plus the constant/attribute pools.
#[derive(Default)]
pub(super) struct Pools {
    pub(super) ops: Vec<Op>,
    pub(super) consts: Vec<Value>,
    pub(super) strs: Vec<String>,
    pub(super) lits: Vec<Vec<String>>,
}

impl Simulator {
    /// Emit the ops for `e`; false when a `Call` is met (abort: tree walk).
    pub(super) fn emit_expr(&self, e: &Expr, locals_len: Option<usize>, p: &mut Pools) -> bool {
        match e {
            Expr::Lit(_) | Expr::Real(_) | Expr::Sig(_) | Expr::SigAttr { .. } => {
                self.emit_leaf(e, p)
            }
            // Resolved to Sig at elaboration; if one survives, abort the
            // tree walk (interpreter fallback).
            Expr::Hier(_) => false,
            Expr::Bin { .. } | Expr::Un { .. } => self.emit_arith(e, locals_len, p),
            Expr::Cond { .. } => self.emit_cond(e, locals_len, p),
            Expr::Concat(_) | Expr::Stream { .. } | Expr::Replicate { .. } => {
                self.emit_compound(e, locals_len, p)
            }
            Expr::Resize { .. } | Expr::Signed(_) => self.emit_resize(e, locals_len, p),
            Expr::Sel { .. } | Expr::Idx { .. } => self.emit_select(e, locals_len, p),
            Expr::Rising(_) | Expr::Falling(_) | Expr::Prev(_) => self.emit_edge(e, locals_len, p),
            Expr::ToInt(_) | Expr::ToString { .. } => self.emit_convert(e, locals_len, p),
            // Calls take `&[Expr]` args + shape binds — not compiled.
            Expr::Call { .. } => false,
        }
    }

    /// Leaves: literals, reals, signal reads, attribute reads.
    fn emit_leaf(&self, e: &Expr, p: &mut Pools) -> bool {
        match e {
            Expr::Lit(v) => {
                p.consts.push(v.clone());
                p.ops.push(Op::Const(p.consts.len() as u32 - 1));
            }
            Expr::Real(x) => p.ops.push(Op::RealConst(*x)),
            Expr::Sig(s) => p.ops.push(Op::Sig(*s)),
            Expr::SigAttr { sig, attr } => {
                p.strs.push(attr.to_string());
                p.ops.push(Op::SigAttr(*sig, p.strs.len() as u32 - 1));
            }
            _ => return false,
        }
        true
    }

    /// Binary and unary operators (flags baked per operand).
    fn emit_arith(&self, e: &Expr, locals_len: Option<usize>, p: &mut Pools) -> bool {
        match e {
            Expr::Bin { op, l, r } => {
                if !self.emit_expr(l, locals_len, p) || !self.emit_expr(r, locals_len, p) {
                    return false;
                }
                let (lr, ls) = self.compute_expr_flags_len(l, locals_len);
                let (rr, rs) = self.compute_expr_flags_len(r, locals_len);
                let flags = (lr as u8) | ((ls as u8) << 1) | ((rr as u8) << 2) | ((rs as u8) << 3);
                p.ops.push(Op::Bin(*op, flags));
            }
            Expr::Un { op, e } => {
                if !self.emit_expr(e, locals_len, p) {
                    return false;
                }
                p.ops
                    .push(Op::Un(*op, self.compute_expr_flags_len(e, locals_len).0));
            }
            _ => return false,
        }
        true
    }

    /// The ternary: c, Jz(else), t, Jmp(end), else: e (targets patched).
    fn emit_cond(&self, e: &Expr, locals_len: Option<usize>, p: &mut Pools) -> bool {
        let Expr::Cond { c, t, e } = e else {
            return false;
        };
        if !self.emit_expr(c, locals_len, p) {
            return false;
        }
        let jz = p.ops.len();
        p.ops.push(Op::Jz(0));
        if !self.emit_expr(t, locals_len, p) {
            return false;
        }
        let jmp = p.ops.len();
        p.ops.push(Op::Jmp(0));
        p.ops[jz] = Op::Jz(p.ops.len());
        if !self.emit_expr(e, locals_len, p) {
            return false;
        }
        p.ops[jmp] = Op::Jmp(p.ops.len());
        true
    }

    /// Concat / stream / replicate.
    fn emit_compound(&self, e: &Expr, locals_len: Option<usize>, p: &mut Pools) -> bool {
        match e {
            Expr::Concat(parts) => {
                for part in parts {
                    if !self.emit_expr(part, locals_len, p) {
                        return false;
                    }
                }
                p.ops.push(Op::Concat(parts.len() as u32));
            }
            Expr::Stream { e, slice } => {
                if !self.emit_expr(e, locals_len, p) {
                    return false;
                }
                p.ops.push(Op::Stream(*slice));
            }
            Expr::Replicate { count, e } => {
                // The count evaluates first, then the operand.
                if !self.emit_expr(count, locals_len, p) || !self.emit_expr(e, locals_len, p) {
                    return false;
                }
                p.ops.push(Op::Replicate);
            }
            _ => return false,
        }
        true
    }

    /// Resize and the transparent `signed()` marker.
    fn emit_resize(&self, e: &Expr, locals_len: Option<usize>, p: &mut Pools) -> bool {
        match e {
            Expr::Resize { e, width, signed } => {
                if !self.emit_expr(e, locals_len, p) {
                    return false;
                }
                p.ops.push(Op::Resize(*width, *signed));
            }
            Expr::Signed(inner) => {
                // Pure marker: the value is unchanged.
                if !self.emit_expr(inner, locals_len, p) {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    /// Bit-select and element reads (address first; memory base baked).
    fn emit_select(&self, e: &Expr, locals_len: Option<usize>, p: &mut Pools) -> bool {
        match e {
            Expr::Sel { e, msb, lsb } => {
                // Evaluation order: e, then msb, then lsb.
                if !self.emit_expr(e, locals_len, p)
                    || !self.emit_expr(msb, locals_len, p)
                    || !self.emit_expr(lsb, locals_len, p)
                {
                    return false;
                }
                // A real-typed record field keeps its IEEE-754 marker: the
                // interpreted path marks the slice in `eval_sel`; the
                // compiled path needs the flag baked as a distinct op.
                if self.sel_real_len(e, msb, lsb, locals_len) {
                    p.ops.push(Op::SelReal);
                } else {
                    p.ops.push(Op::Sel);
                }
            }
            Expr::Idx { e, i } => {
                if !self.emit_expr(i, locals_len, p) {
                    return false;
                }
                match &**e {
                    Expr::Sig(s) => {
                        // Frame slots shadow flat signals (matching
                        // `eval_sig_read`): a slot id below the frame length
                        // is never a memory word read, or a slot colliding
                        // with a memory-backed flat signal id reads the
                        // wrong word.
                        let is_slot = (*s as usize) < locals_len.unwrap_or(0);
                        if !is_slot && self.is_mem.get(*s as usize).copied().unwrap_or(false) {
                            p.ops.push(Op::IdxMem(*s))
                        } else if !self.emit_expr(e, locals_len, p) {
                            return false;
                        } else {
                            p.ops.push(Op::IdxBit);
                        }
                    }
                    _ => {
                        if !self.emit_expr(e, locals_len, p) {
                            return false;
                        }
                        p.ops.push(Op::IdxBit);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// Edge probes (`rising_edge`/`falling_edge`/`'last_value`).
    fn emit_edge(&self, e: &Expr, locals_len: Option<usize>, p: &mut Pools) -> bool {
        let (inner, op) = match e {
            Expr::Rising(inner) => (inner, OpTag::Rising),
            Expr::Falling(inner) => (inner, OpTag::Falling),
            Expr::Prev(inner) => (inner, OpTag::Prev),
            _ => return false,
        };
        if !self.emit_expr(inner, locals_len, p) {
            return false;
        }
        let sig = match &**inner {
            Expr::Sig(s) => *s,
            _ => u32::MAX,
        };
        match op {
            OpTag::Rising => p.ops.push(Op::Edge(true, sig)),
            OpTag::Falling => p.ops.push(Op::Edge(false, sig)),
            OpTag::Prev => p.ops.push(Op::Prev(sig)),
        }
        true
    }

    /// `to_integer` / `to_string` conversions (flags baked).
    fn emit_convert(&self, e: &Expr, locals_len: Option<usize>, p: &mut Pools) -> bool {
        let (inner, is_string, boolean, lits_i) = match e {
            Expr::ToInt(inner) => (inner, false, false, u32::MAX),
            Expr::ToString {
                e,
                boolean,
                enum_lits,
            } => {
                let i = if enum_lits.is_empty() {
                    u32::MAX
                } else {
                    let i = p.lits.len().min(u32::MAX as usize - 1) as u32;
                    p.lits.push(enum_lits.clone());
                    i
                };
                (e, true, *boolean, i)
            }
            _ => return false,
        };
        if !self.emit_expr(inner, locals_len, p) {
            return false;
        }
        let (r, s) = self.compute_expr_flags_len(inner, locals_len);
        let flags = (r as u8) | ((s as u8) << 1);
        if is_string {
            p.ops.push(Op::ToString(boolean, flags, lits_i));
        } else {
            p.ops.push(Op::ToInt(flags));
        }
        true
    }
}

/// Which edge probe an `emit_edge` arm is compiling (keeps the fn small).
enum OpTag {
    Rising,
    Falling,
    Prev,
}

/// Re-export so the root can build an `ExprCode` from the pools.
impl Pools {
    pub(super) fn into_code(self) -> ExprCode {
        ExprCode {
            ops: self.ops,
            consts: self.consts,
            strs: self.strs,
            lits: self.lits,
        }
    }
}
