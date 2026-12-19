//! IR statements and expressions: the `Stmt` and `Expr` trees shared by
//! the VHDL and Verilog lowerers (plus their small doc helpers). Split
//! out of `ir.rs` to keep the module at its standards baseline; re-exported
//! from `ir.rs` so every existing `use crate::ir::*` keeps working.

use super::*;

#[derive(Clone, Debug, Serialize)]
pub enum Stmt {
    Block(Vec<Stmt>),
    If {
        cond: Expr,
        then: Box<Stmt>,
        els: Option<Box<Stmt>>,
    },
    Case {
        expr: Expr,
        items: Vec<(Vec<Expr>, Stmt)>,
        default: Option<Box<Stmt>>,
        /// VHDL-2008 matching case (`case?`): choice bits of `VDASH` ('-')
        /// are wildcards instead of literal values.
        matching: bool,
    },
    /// Procedural assignment; `nba` = non-blocking (`<=`).
    Assign {
        lhs: Expr,
        rhs: Expr,
        nba: bool,
    },
    /// VHDL delayed signal assignment (`s <= v after t;`): the RHS and the
    /// delay are evaluated when the statement executes, but the signal update
    /// happens at now + delay (femtoseconds) without suspending the process.
    AssignDelayed {
        lhs: Expr,
        rhs: Expr,
        delay: Expr,
        /// `transport` delay mechanism: skips inertial pulse rejection
        /// (only deletes pending transactions at/after the new time).
        transport: bool,
    },
    /// `#delay stmt` — delay in femtoseconds (timescale applied at lowering).
    Delay {
        time_fs: u64,
        stmt: Box<Stmt>,
    },
    /// `@(edge...) stmt` — suspend the process until a listed edge occurs.
    Wait {
        sens: Vec<Edge>,
        body: Box<Stmt>,
    },
    /// VHDL `wait until cond [for T]` — park on `sens` edges; resume when
    /// `cond` holds at an edge, or when the timeout expires (femtoseconds,
    /// evaluated once when the wait executes). `cond: None` is a pure edge
    /// wait (`wait until rising_edge(clk)`): the edge kind encodes the check,
    /// no condition re-evaluation.
    WaitUntil {
        cond: Option<Expr>,
        sens: Vec<Edge>,
        timeout: Option<Expr>,
    },
    SysCall {
        name: String,
        args: Vec<Expr>,
        /// Per-formal shape bindings for the callee's unconstrained 1-D
        /// formals (see [`ShapeBind`]); empty when none apply.
        shapes: Vec<ShapeBind>,
    },
    For {
        init: Box<Stmt>,
        cond: Expr,
        step: Box<Stmt>,
        body: Box<Stmt>,
    },
    /// `repeat (count) body` — count is evaluated once when the loop is entered.
    Repeat {
        count: Expr,
        body: Box<Stmt>,
    },
    ExprStmt(Expr),
    /// `return expr;` inside a function — set the return slot and stop the
    /// function body (unlike a plain assign to the function-name slot, which
    /// falls through).
    Return(Box<Expr>),
    /// Procedural continuous assignment `assign lhs = rhs;` (LRM 9.2.2):
    /// drives `lhs` continuously from here on, until a `deassign lhs;`.
    ProcContAssign {
        lhs: Expr,
        rhs: Expr,
    },
    /// `deassign lhs;` — stop the procedural continuous assignment on `lhs`;
    /// it keeps the value it held (LRM 9.2.2).
    Deassign {
        lhs: Expr,
    },
    /// `break;` — exit the innermost loop (depth 1). VHDL `EXIT lbl;` from
    /// inside nested loops carries the enclosing-loop distance: 2 exits the
    /// immediately enclosing loop, 3 the one above it, … (the lowerer counts
    /// from the exit site; 1 is always the innermost).
    Break {
        depth: u32,
    },
    /// `continue;` — jump to the innermost loop's step/next iteration
    /// (depth 1); VHDL `NEXT lbl;` first exits the `depth - 1` loops above
    /// the named one.
    Continue {
        depth: u32,
    },
    Null,
    /// Source-span wrapper attached by the lowerers to every statement — used
    /// for line/branch coverage, never changes semantics.
    Spanned {
        #[serde(serialize_with = "serde_span::span")]
        span: Span,
        inner: Box<Stmt>,
    },
}

#[derive(Clone, Debug, Serialize)]
pub enum Expr {
    Lit(Value),
    /// Real (floating-point) literal, e.g. Verilog `1.5`, VHDL `1.5`.
    Real(f64),
    Sig(SigId),
    Bin {
        op: BinOp,
        l: Box<Expr>,
        r: Box<Expr>,
    },
    Un {
        op: UnOp,
        e: Box<Expr>,
    },
    Cond {
        c: Box<Expr>,
        t: Box<Expr>,
        e: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
        /// Per-formal shape bindings for the callee's unconstrained 1-D
        /// formals (see [`ShapeBind`]); empty when none apply.
        shapes: Vec<ShapeBind>,
    },
    /// `{a, b, ...}` — parts[0] is most significant.
    Concat(Vec<Expr>),
    /// SV streaming operator `{>>{e}}` / `{<<W{e}}` (LRM 11.4.14): the
    /// operand's value re-streamed in `slice`-wide chunks; `>>` is the
    /// identity, `<<` reverses the chunk order (LSB-first chunking). The
    /// kernel applies the reversal at runtime.
    Stream {
        e: Box<Expr>,
        slice: u32,
    },
    Replicate {
        count: Box<Expr>,
        e: Box<Expr>,
    },
    /// `e[msb:lsb]`.
    Sel {
        e: Box<Expr>,
        msb: Box<Expr>,
        lsb: Box<Expr>,
    },
    /// `e[i]`.
    Idx {
        e: Box<Expr>,
        i: Box<Expr>,
    },
    /// VHDL `rising_edge(sig)` — true when the signal had a 0→1 edge at the
    /// current simulation time (evaluated against prev/current values).
    Rising(Box<Expr>),
    /// VHDL `falling_edge(sig)`.
    Falling(Box<Expr>),
    /// VHDL `sig'last_value` — the signal's value before the current delta.
    Prev(Box<Expr>),
    /// VHDL `to_integer(x)` — unsigned numeric value as a 32-bit integer.
    ToInt(Box<Expr>),
    /// VHDL `t'image(x)` — value as ASCII bytes; with `boolean`, 1-bit
    /// values spell `true`/`false` (wider operands keep the decimal form).
    /// `enum_lits` is the prefix enumeration type's literal list in
    /// declaration order (identifier literals spelled lowercase, the form
    /// `TypeInfo::Enum` stores): non-empty, the value indexes the list —
    /// `t'image` of an enum names the literal, never prints its position.
    ToString {
        e: Box<Expr>,
        boolean: bool,
        enum_lits: Vec<String>,
    },
    /// Resize to a fixed width: `to_unsigned(x, n)` / `resize(x, n)`.
    /// `signed` selects sign-extension (truncation keeps the low bits).
    Resize {
        e: Box<Expr>,
        width: usize,
        signed: bool,
    },
    /// `signed(x)` — pure signedness marker: same bits/width, but signed
    /// semantics for arithmetic and comparisons.
    Signed(Box<Expr>),
    /// `sig'length`/`sig'high`/… where the width is only known after port
    /// connection (unconstrained array ports) — evaluated at runtime from
    /// the (possibly aliased) flat signal.
    SigAttr {
        sig: SigId,
        attr: &'static str,
    },
    /// Hierarchical reference by path (`dut.cnt`): lowered from Verilog
    /// `inst.signal` names; elaboration's remap resolves the dotted path to
    /// the flat instance signal of the same name (`Expr::Sig`).
    Hier(String),
}
