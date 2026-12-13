//! The bytecode runner: one dispatch loop over the op stream with a value
//! stack (see `sim/bytecode.rs`). Split into small per-op-group handlers to
//! stay under the standards line limit.
//!
//! Child module of `sim::bytecode` so it can read the kernel's private
//! fields, the same pattern as `sim/ckpt.rs`.

use super::{ExprCode, Op};
use crate::sim::image;
use crate::sim::value_util::{pack_str_value, sign_extend, truthy};
use crate::sim::Simulator;
use hdl_ir::value::{Value, V0, V1, VX};
use hdl_ir::verilog_lower::stream_reverse;
use hdl_ir::UnOp;
use std::rc::Rc;

impl Simulator {
    /// Run a compiled expression. The stack borrows the kernel's scratch
    /// buffer; if an op ever re-enters evaluation (none do today), the
    /// fallback local keeps the RefCell from double-borrowing.
    pub(crate) fn run_code(&self, code: &Rc<ExprCode>, locals: Option<&Vec<Value>>) -> Value {
        let mut stack_ref = self.code_stack.try_borrow_mut();
        let mut fallback;
        let stack: &mut Vec<Value> = match &mut stack_ref {
            Ok(b) => {
                b.clear();
                b
            }
            Err(_) => {
                fallback = Vec::new();
                &mut fallback
            }
        };
        let mut pc = 0usize;
        while pc < code.ops.len() {
            pc = self.run_op(code, &code.ops[pc], stack, locals, pc);
        }
        stack.pop().unwrap_or_else(|| Value::x(1))
    }

    /// Execute one op; returns the next pc (jumps override it).
    fn run_op(
        &self,
        code: &Rc<ExprCode>,
        op: &Op,
        stack: &mut Vec<Value>,
        locals: Option<&Vec<Value>>,
        pc: usize,
    ) -> usize {
        match op {
            Op::Jz(target) => {
                let c = stack.pop().unwrap_or_else(|| Value::x(1));
                if !truthy(&c) {
                    return *target;
                }
            }
            Op::Jmp(target) => return *target,
            Op::Const(_) | Op::RealConst(_) | Op::Sig(_) | Op::SigAttr(..) => {
                self.run_push(code, op, stack, locals)
            }
            Op::Bin(..) | Op::Un(..) => self.run_arith(op, stack),
            Op::Concat(_) | Op::Replicate | Op::Resize(..) | Op::Sel | Op::SelReal => {
                self.run_shape(op, stack)
            }
            Op::IdxMem(_) | Op::IdxBit | Op::Stream(_) => self.run_index(op, stack),
            Op::Edge(..) | Op::Prev(_) | Op::ToInt(_) | Op::ToString(..) => {
                self.run_probe(code, op, stack)
            }
        }
        pc + 1
    }

    /// Constant / signal / attribute pushes.
    fn run_push(
        &self,
        code: &Rc<ExprCode>,
        op: &Op,
        stack: &mut Vec<Value>,
        locals: Option<&Vec<Value>>,
    ) {
        match op {
            Op::Const(i) => stack.push(code.consts[*i as usize].clone()),
            Op::RealConst(x) => stack.push(Value::from_f64(*x)),
            Op::Sig(s) => stack.push(self.eval_sig_read(*s, locals)),
            Op::SigAttr(s, a) => {
                let attr = code.strs[*a as usize].clone();
                stack.push(self.eval_sig_attr(*s, &attr, locals));
            }
            _ => {}
        }
    }

    /// Binary/unary ops with baked flags.
    fn run_arith(&self, op: &Op, stack: &mut Vec<Value>) {
        match op {
            Op::Bin(bop, flags) => {
                let rv = stack.pop().unwrap_or_else(|| Value::x(1));
                let lv = stack.pop().unwrap_or_else(|| Value::x(1));
                let real = lv.real || rv.real || flags & 0b0101 != 0;
                if real {
                    stack.push(self.eval_bin_real_v(
                        *bop,
                        flags & 1 != 0,
                        flags & 4 != 0,
                        &lv,
                        &rv,
                    ));
                } else if flags & 0b1010 != 0 {
                    stack.push(self.eval_bin_signed(
                        *bop,
                        &lv,
                        &rv,
                        flags & 0b10 != 0,
                        flags & 0b1000 != 0,
                    ));
                } else {
                    stack.push(lv.binop(*bop, &rv));
                }
            }
            Op::Un(uop, real) => {
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                if *real || v.real {
                    // A REAL never carries a metavalue: unknown bits yield
                    // the numeric 0.0, not an X result.
                    let x = v.to_f64().unwrap_or(0.0);
                    let r = match *uop {
                        UnOp::Neg => Value::from_f64(-x),
                        UnOp::Pos => Value::from_f64(x),
                        UnOp::Abs => Value::from_f64(x.abs()),
                        _ => Value::x(64),
                    };
                    stack.push(r);
                } else {
                    stack.push(v.unop(*uop));
                }
            }
            _ => {}
        }
    }

    /// Concat / replicate / resize / slice.
    fn run_shape(&self, op: &Op, stack: &mut Vec<Value>) {
        match op {
            Op::Concat(n) => {
                let n = *n as usize;
                let len = stack.len();
                let r = Value::concat(&stack[len - n..]);
                stack.truncate(len - n);
                stack.push(r);
            }
            Op::Replicate => {
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                let count = stack.pop().unwrap_or_else(|| Value::x(1));
                let n = count.to_u64().unwrap_or(0) as usize;
                stack.push(Value::concat(&vec![v; n]));
            }
            Op::Resize(width, signed) => {
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                let r = if *signed && v.width() < *width {
                    sign_extend(&v, *width)
                } else {
                    v.resize(*width)
                };
                stack.push(r);
            }
            Op::Sel => {
                let lsb = stack.pop().unwrap_or_else(|| Value::x(1));
                let msb = stack.pop().unwrap_or_else(|| Value::x(1));
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                let m = msb.to_u64().unwrap_or(0) as usize;
                let l = lsb.to_u64().unwrap_or(0) as usize;
                let mut r = v.slice(m, l);
                // Value-level fallback for a slice the type side cannot
                // fold (Op::SelReal is emitted only when the select's
                // range resolves statically): a whole f64 word sliced from
                // a real-marked blob (array-of-real element read) is an
                // f64 element, not its raw bit pattern.
                if v.real && r.width() == 64 {
                    r.real = true;
                }
                stack.push(r);
            }
            Op::SelReal => {
                let lsb = stack.pop().unwrap_or_else(|| Value::x(1));
                let msb = stack.pop().unwrap_or_else(|| Value::x(1));
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                let m = msb.to_u64().unwrap_or(0) as usize;
                let l = lsb.to_u64().unwrap_or(0) as usize;
                let mut r = v.slice(m, l);
                r.real = true;
                stack.push(r);
            }
            _ => {}
        }
    }

    /// Memory word / bit reads and the streaming operator.
    fn run_index(&self, op: &Op, stack: &mut Vec<Value>) {
        match op {
            Op::IdxMem(sig) => {
                let addr = stack.pop().unwrap_or_else(|| Value::x(1));
                let s = *sig as usize;
                match addr.to_u64() {
                    Some(a) => {
                        let r = self.mems[s]
                            .get(a as usize)
                            .cloned()
                            .unwrap_or_else(|| Value::x(self.flat.signals[s].width.max(1)));
                        stack.push(r);
                    }
                    None => stack.push(Value::x(1)),
                }
            }
            Op::IdxBit => {
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                let addr = stack.pop().unwrap_or_else(|| Value::x(1));
                match addr.to_u64() {
                    Some(a) => stack.push(Value::from_bit(v.bit(a as usize))),
                    None => stack.push(Value::x(1)),
                }
            }
            Op::Stream(slice) => {
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                stack.push(stream_reverse(&v, *slice));
            }
            _ => {}
        }
    }

    /// Edge / prev / to_integer / to_string probes.
    fn run_probe(&self, code: &ExprCode, op: &Op, stack: &mut Vec<Value>) {
        match op {
            Op::Edge(rising, sig) => {
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                if *sig == u32::MAX {
                    stack.push(Value::x(1));
                } else {
                    let i = *sig as usize;
                    let cur = v.bit(0);
                    let prev = if i < self.prev.len() {
                        self.prev[i].bit(0)
                    } else {
                        VX
                    };
                    let hit = if *rising {
                        cur == V1 && prev == V0
                    } else {
                        cur == V0 && prev == V1
                    };
                    stack.push(Value::from_u64(1, (self.edge_current(i) && hit) as u64));
                }
            }
            Op::Prev(sig) => {
                let v = stack.pop().unwrap_or_else(|| Value::x(1));
                let i = *sig as usize;
                if *sig != u32::MAX && i < self.prev.len() {
                    stack.push(self.prev[i].clone());
                } else {
                    stack.push(v);
                }
            }
            Op::ToInt(flags) => {
                let r = self.to_int_op(stack, *flags);
                stack.push(r);
            }
            Op::ToString(..) => self.to_string_op(code, op, stack),
            _ => {}
        }
    }

    /// The `to_string` op body: pops the operand, resolves the enum literal
    /// table from the code's literal pool, and pushes the packed string.
    fn to_string_op(&self, code: &ExprCode, op: &Op, stack: &mut Vec<Value>) {
        let Op::ToString(boolean, flags, lits_i) = op else {
            return;
        };
        let v = stack.pop().unwrap_or_else(|| Value::x(1));
        let lits: &[String] = if *lits_i == u32::MAX {
            &[]
        } else {
            code.lits[*lits_i as usize].as_slice()
        };
        let s = image::format_image(
            &v,
            *flags & 1 != 0 || v.real,
            *flags & 2 != 0,
            *boolean,
            lits,
        );
        stack.push(pack_str_value(&s));
    }

    /// The `to_integer` op body (flags: bit0 real, bit1 signed).
    fn to_int_op(&self, stack: &mut Vec<Value>, flags: u8) -> Value {
        let v = stack.pop().unwrap_or_else(|| Value::x(1));
        if flags & 1 != 0 || v.real {
            return match v.to_f64() {
                Some(f) => Value::from_u64(32, (f.round() as i64) as u64),
                None => Value::x(32),
            };
        }
        match v.to_u64() {
            Some(n) => {
                if flags & 2 != 0 {
                    let w = v.width();
                    let x = if w < 64 && (n >> (w - 1)) & 1 == 1 {
                        (n | (u64::MAX << w)) as i64
                    } else {
                        n as i64
                    };
                    Value::from_u64(32, x as u64)
                } else {
                    Value::from_u64(32, n)
                }
            }
            None => Value::x(32),
        }
    }
}
