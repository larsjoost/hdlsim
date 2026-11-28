//! Constraint expression and spec types for `$rand_solve`: the operator
//! and expression AST (`CBinOp`, `CUnOp`, `CExpr`), the variable domains
//! (`Domain`), and the parsed spec (`Spec`). Pure move from `rand.rs`.

use std::collections::HashMap;

/// Binary operator in a constraint expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CBinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

/// Unary operator in a constraint expression.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CUnOp {
    Neg,
    Not,
}

/// A constraint expression over named integer variables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CExpr {
    Int(i64),
    Var(String),
    Bin {
        op: CBinOp,
        l: Box<CExpr>,
        r: Box<CExpr>,
    },
    Un {
        op: CUnOp,
        e: Box<CExpr>,
    },
}

impl CExpr {
    /// Variables referenced by this expression.
    pub fn vars(&self, out: &mut Vec<String>) {
        match self {
            CExpr::Int(_) => {}
            CExpr::Var(v) => out.push(v.clone()),
            CExpr::Bin { l, r, .. } => {
                l.vars(out);
                r.vars(out);
            }
            CExpr::Un { e, .. } => e.vars(out),
        }
    }

    /// Evaluate with the given bindings; `None` on an unbound variable or
    /// division by zero. Arithmetic wraps (never panics).
    pub fn eval(&self, env: &HashMap<String, i64>) -> Option<i64> {
        match self {
            CExpr::Int(v) => Some(*v),
            CExpr::Var(v) => env.get(v).copied(),
            CExpr::Un { op, e } => {
                let v = e.eval(env)?;
                Some(match op {
                    CUnOp::Neg => v.wrapping_neg(),
                    CUnOp::Not => (v == 0) as i64,
                })
            }
            CExpr::Bin { op, l, r } => {
                let a = l.eval(env)?;
                let b = r.eval(env)?;
                Some(match op {
                    CBinOp::Add => a.wrapping_add(b),
                    CBinOp::Sub => a.wrapping_sub(b),
                    CBinOp::Mul => a.wrapping_mul(b),
                    CBinOp::Div => {
                        if b == 0 {
                            return None;
                        }
                        a.wrapping_div(b)
                    }
                    CBinOp::Rem => {
                        if b == 0 {
                            return None;
                        }
                        a.wrapping_rem(b)
                    }
                    CBinOp::Eq => (a == b) as i64,
                    CBinOp::Ne => (a != b) as i64,
                    CBinOp::Lt => (a < b) as i64,
                    CBinOp::Le => (a <= b) as i64,
                    CBinOp::Gt => (a > b) as i64,
                    CBinOp::Ge => (a >= b) as i64,
                    CBinOp::And => ((a != 0) && (b != 0)) as i64,
                    CBinOp::Or => ((a != 0) || (b != 0)) as i64,
                })
            }
        }
    }
}

/// A `$rand_solve` variable domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Domain {
    /// Inclusive range `lo..=hi`.
    Range(i64, i64),
    /// Explicit set of values.
    Set(Vec<i64>),
}

/// A parsed constraint spec: variable domains plus constraints that must all
/// evaluate to nonzero.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spec {
    pub domains: Vec<(String, Domain)>,
    pub constraints: Vec<CExpr>,
}
