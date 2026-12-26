//! Tests for the continuous-assign worklist index (`super::depend`):
//! dependence extraction, purity classification of call trees, kernel
//! builtin allowlisting, and the PCA wavefront selection.

use super::*;
use hdl_ir::elab::{Flat, FlatAssign, FlatFunc, FlatSig, Scope};
use hdl_ir::ir::{ArgMode, SigKind};
use hdl_ir::value::Value;
use hdl_ir::{BinOp, Stmt};
use std::collections::HashMap;
use std::sync::Arc;

fn sig(name: &str, width: usize) -> FlatSig {
    FlatSig {
        name: name.to_string(),
        width,
        kind: SigKind::Wire,
        init: None,
        mem: None,
        scope: 0,
        signed: false,
        real_ranges: Vec::new(),
        res_fn: None,
        dims: Vec::new(),
        is_vhdl: false,
        origin: hdl_ir::ir::SignalOrigin::Normal,
    }
}

fn func(name: &str, arity: usize, body: Stmt) -> FlatFunc {
    FlatFunc {
        name: name.to_string(),
        ret_width: 32,
        ret_ty: String::new(),
        arity,
        slots: vec![32; arity],
        formal_types: vec![String::new(); arity],
        formal_enums: Vec::new(),
        arg_real_ranges: vec![Vec::new(); arity],
        local_real_ranges: Vec::new(),
        local_kinds: Vec::new(),
        defaults: vec![None; arity],
        modes: vec![ArgMode::In; arity],
        classes: vec![hdl_ir::FormalClass::Constant; arity],
        hidden: Vec::new(),
        dyn_locals: Vec::new(),
        uplevel: Vec::new(),
        body: Arc::new(body),
    }
}

fn sim_with(functions: Vec<FlatFunc>, assigns: Vec<FlatAssign>) -> Simulator {
    let flat = Flat {
        elem_dims: HashMap::new(),
        index_enums: HashMap::new(),
        proc_dyn_locals: Vec::new(),
        signals: (0..8).map(|i| sig(&format!("s{i}"), 32)).collect(),
        procs: Vec::new(),
        assigns,
        functions,
        scopes: vec![Scope {
            name: String::new(),
            parent: None,
        }],
        top_scope: 0,
        time_precision_fs: 1_000_000,
    };
    Simulator::new(flat)
}

fn call(name: &str, args: Vec<Expr>) -> Expr {
    Expr::Call {
        name: name.to_string(),
        args,
        shapes: Vec::new(),
    }
}

fn add(l: Expr, r: Expr) -> Expr {
    Expr::Bin {
        op: BinOp::Add,
        l: Box::new(l),
        r: Box::new(r),
    }
}

#[test]
fn pure_call_assign_is_indexed() {
    // f(x) = x + 1 — reads only its formal slot, no globals: pure.
    let f = func(
        "f",
        1,
        Stmt::Return(Box::new(add(
            Expr::Sig(0),
            Expr::Lit(Value::from_u64(32, 1)),
        ))),
    );
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("f", vec![Expr::Sig(1)]),
        at: None,
    };
    let mut sim = sim_with(vec![f], vec![a]);
    sim.ensure_assign_index();
    assert!(sim.assign_eager.is_empty());
    assert_eq!(sim.sig_dependents[1], vec![0]);
}

#[test]
fn impure_call_assign_stays_eager() {
    // g calls $random (unknown to the function registry): impure.
    let g = func("g", 0, Stmt::Return(Box::new(call("random", vec![]))));
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("g", vec![]),
        at: None,
    };
    let mut sim = sim_with(vec![g], vec![a]);
    sim.ensure_assign_index();
    assert_eq!(sim.assign_eager, vec![0]);
    assert!(sim.sig_dependents[1].is_empty());
}

#[test]
fn reporting_function_is_classifiable() {
    // f REPORTs then returns x + 1: the transcript side effect fires
    // when the equivalent process runs (LRM 11.6) — exactly the
    // worklist's read-signal wake rule — so it must not force the
    // eager classification.
    let f = func(
        "f",
        1,
        Stmt::Block(vec![
            Stmt::SysCall {
                name: "report".to_string(),
                args: vec![],
                shapes: Vec::new(),
            },
            Stmt::Return(Box::new(add(
                Expr::Sig(0),
                Expr::Lit(Value::from_u64(32, 1)),
            ))),
        ]),
    );
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("f", vec![Expr::Sig(1)]),
        at: None,
    };
    let mut sim = sim_with(vec![f], vec![a]);
    sim.ensure_assign_index();
    assert!(sim.assign_eager.is_empty());
    assert_eq!(sim.sig_dependents[1], vec![0]);
}

#[test]
fn assert_with_impure_message_call_stays_eager() {
    // g calls $random (unknown to the registry): an assert whose
    // message calls g keeps the callee purity check alive — only
    // transcript-only syscalls are value-inert.
    let g = func("g", 0, Stmt::Return(Box::new(call("random", vec![]))));
    let f = func(
        "f",
        0,
        Stmt::Block(vec![Stmt::SysCall {
            name: "assert".to_string(),
            args: vec![call("g", vec![])],
            shapes: Vec::new(),
        }]),
    );
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("f", vec![]),
        at: None,
    };
    let mut sim = sim_with(vec![g, f], vec![a]);
    sim.ensure_assign_index();
    assert_eq!(sim.assign_eager, vec![0]);
}

#[test]
fn transitive_impurity_stays_eager() {
    // h calls g, g calls $random → h is impure through the call edge.
    let g = func("g", 0, Stmt::Return(Box::new(call("random", vec![]))));
    let h = func("h", 0, Stmt::Return(Box::new(call("g", vec![]))));
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("h", vec![]),
        at: None,
    };
    let mut sim = sim_with(vec![g, h], vec![a]);
    sim.ensure_assign_index();
    assert_eq!(sim.assign_eager, vec![0]);
}

#[test]
fn kernel_builtin_call_keeps_function_pure() {
    // g = $const_idx(f0): a kernel-internal constant-array read is a
    // value computation — g stays pure and the assign is indexed on the
    // argument signal instead of re-evaluating every wavefront.
    let g = func(
        "g",
        1,
        Stmt::Return(Box::new(call("$const_idx", vec![Expr::Sig(0)]))),
    );
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("g", vec![Expr::Sig(1)]),
        at: None,
    };
    let mut sim = sim_with(vec![g], vec![a]);
    sim.ensure_assign_index();
    assert!(sim.assign_eager.is_empty());
    assert_eq!(sim.sig_dependents[1], vec![0]);
}

#[test]
fn kernel_builtin_deep_in_call_chain_keeps_purity() {
    // h = $const_idx(f0, f0); g = h(f0): the purity fixpoint must see
    // through the chain — the census math_real ARCTAN → CORDIC path
    // reads its constant tables exactly this way.
    let h = func(
        "h",
        1,
        Stmt::Return(Box::new(call(
            "$const_idx",
            vec![Expr::Sig(0), Expr::Sig(0)],
        ))),
    );
    let g = func(
        "g",
        1,
        Stmt::Return(Box::new(call("h", vec![Expr::Sig(0)]))),
    );
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("g", vec![Expr::Sig(1)]),
        at: None,
    };
    let mut sim = sim_with(vec![g, h], vec![a]);
    sim.ensure_assign_index();
    assert!(sim.assign_eager.is_empty());
    assert_eq!(sim.sig_dependents[1], vec![0]);
}

#[test]
fn kernel_builtin_in_assign_rhs_is_indexed_on_args() {
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("$real_image", vec![Expr::Sig(3)]),
        at: None,
    };
    let mut sim = sim_with(Vec::new(), vec![a]);
    sim.ensure_assign_index();
    assert!(sim.assign_eager.is_empty());
    assert_eq!(sim.sig_dependents[3], vec![0]);
}

#[test]
fn non_listed_kernel_builtin_stays_eager() {
    // $now is kernel-internal but time-varying — outside the pure
    // allowlist, so the conservative eager classification holds.
    let g = func("g", 0, Stmt::Return(Box::new(call("$now", vec![]))));
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("g", vec![]),
        at: None,
    };
    let mut sim = sim_with(vec![g], vec![a]);
    sim.ensure_assign_index();
    assert_eq!(sim.assign_eager, vec![0]);
}

#[test]
fn global_reading_function_adds_dependence() {
    // f(x) = x + s5 — s5 (id 5 >= slots.len()=1) is a global read.
    let f = func(
        "f",
        1,
        Stmt::Return(Box::new(add(Expr::Sig(0), Expr::Sig(5)))),
    );
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("f", vec![Expr::Sig(1)]),
        at: None,
    };
    let mut sim = sim_with(vec![f], vec![a]);
    sim.ensure_assign_index();
    assert!(sim.assign_eager.is_empty());
    assert_eq!(sim.sig_dependents[1], vec![0]);
    assert_eq!(sim.sig_dependents[5], vec![0]);
}

#[test]
fn signal_writing_function_is_impure() {
    let f = func(
        "f",
        1,
        Stmt::Block(vec![Stmt::Assign {
            lhs: Expr::Sig(5),
            rhs: Expr::Sig(0),
            nba: false,
        }]),
    );
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: call("f", vec![Expr::Sig(1)]),
        at: None,
    };
    let mut sim = sim_with(vec![f], vec![a]);
    sim.ensure_assign_index();
    assert_eq!(sim.assign_eager, vec![0]);
}

#[test]
fn sigattr_assign_is_indexed_on_the_signal() {
    let a = FlatAssign {
        lhs: Expr::Sig(7),
        rhs: Expr::SigAttr {
            sig: 3,
            attr: "length",
        },
        at: None,
    };
    let mut sim = sim_with(Vec::new(), vec![a]);
    sim.ensure_assign_index();
    assert!(sim.assign_eager.is_empty());
    assert_eq!(sim.sig_dependents[3], vec![0]);
}

#[test]
fn pca_wavefront_uses_dependence() {
    let mut sim = sim_with(Vec::new(), Vec::new());
    sim.register_pca(6, &Expr::Sig(6), &add(Expr::Sig(1), Expr::Sig(2)), 0);
    let mut out = Vec::new();
    sim.fill_pca_wavefront(&[], true, &mut out);
    assert_eq!(out, vec![0]); // first settle: everything
    sim.fill_pca_wavefront(&[1], false, &mut out);
    assert_eq!(out, vec![0]); // dep s1 dirty
    sim.fill_pca_wavefront(&[4], false, &mut out);
    assert!(out.is_empty()); // unrelated signal: idle PCA skipped
    sim.fill_pca_wavefront(&[6], false, &mut out);
    assert_eq!(out, vec![0]); // target written externally: re-drive
    sim.remove_pca(6);
    sim.fill_pca_wavefront(&[1, 6], false, &mut out);
    assert!(out.is_empty()); // deassigned
}

#[test]
fn impure_pca_stays_eager() {
    let mut sim = sim_with(Vec::new(), Vec::new());
    sim.register_pca(6, &Expr::Sig(6), &call("random", vec![]), 0);
    let mut out = Vec::new();
    sim.fill_pca_wavefront(&[4], false, &mut out);
    assert_eq!(out, vec![0]); // unclassifiable: every wavefront
}
