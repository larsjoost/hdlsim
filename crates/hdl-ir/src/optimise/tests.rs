use super::*;
use crate::elab::{FlatSig, Scope};
use crate::ir::{EdgeKind, ProcKind, SigKind};
use crate::value::Value;
use std::collections::HashMap;

fn sig(name: &str) -> FlatSig {
    FlatSig {
        name: name.to_string(),
        width: 1,
        kind: SigKind::Wire,
        init: Some(Value::from_bit(crate::value::V0)),
        mem: None,
        scope: 0,
        signed: false,
        real_ranges: Vec::new(),
        res_fn: None,
        dims: Vec::new(),
        is_vhdl: false,
        origin: crate::ir::SignalOrigin::Normal,
    }
}

fn assign(w: SigId, r: SigId) -> Stmt {
    Stmt::Assign {
        lhs: Expr::Sig(w),
        rhs: Expr::Sig(r),
        nba: false,
    }
}

fn proc(label: &str, sens: SigId, body: Stmt) -> FlatProc {
    FlatProc {
        kind: ProcKind::Always,
        sens: Sens::List(vec![Edge {
            sig: sens,
            kind: EdgeKind::Any,
            iff: None,
        }]),
        body,
        label: label.into(),
        origin: label.into(),
        scope: "tb".into(),
        initial: false,
    }
}

/// clk(0) -> q(1) live through the watch on q; dead(2) written only by
/// a dead process; unused(3) referenced by nothing; internal(4) kept by
/// its `Hidden` origin; assign 0 drives q from clk, assign 1 drives unused.
fn sample_flat() -> Flat {
    let mut internal = sig("__objmem_c");
    internal.origin = crate::ir::SignalOrigin::Hidden;
    Flat {
        elem_dims: HashMap::new(),
        index_enums: HashMap::new(),
        proc_dyn_locals: Vec::new(),
        signals: vec![
            sig("tb.clk"),
            sig("tb.q"),
            sig("tb.dead"),
            sig("tb.unused"),
            internal,
        ],
        procs: vec![
            proc("main", 0, assign(1, 0)),
            proc("dead_mon", 2, assign(2, 2)),
        ],
        assigns: vec![
            FlatAssign {
                lhs: Expr::Sig(1),
                rhs: Expr::Sig(0),
                at: None,
            },
            FlatAssign {
                lhs: Expr::Sig(3),
                rhs: Expr::Sig(2),
                at: None,
            },
        ],
        functions: Vec::new(),
        scopes: vec![Scope {
            name: "tb".into(),
            parent: None,
        }],
        top_scope: 0,
        time_precision_fs: 1_000_000,
    }
}

#[test]
fn prunes_unread_signals_and_dead_processes_but_keeps_watched() {
    let mut flat = sample_flat();
    let report = optimise(&mut flat, &["q".to_string()]);
    let names: Vec<&str> = flat.signals.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["tb.clk", "tb.q", "__objmem_c"], "{names:?}");
    assert_eq!(report.removed_signals, vec!["tb.dead", "tb.unused"]);
    assert_eq!(report.removed_procs, vec!["tb.dead_mon"]);
    assert_eq!(report.removed_assigns, vec!["tb.unused"]);
    assert_eq!(report.kept_signals, 3);
    assert_eq!(report.kept_procs, 1);
    // The surviving process was remapped: sens clk 0->0, body q 1->1.
    match &flat.procs[0].sens {
        Sens::List(es) => assert_eq!(es[0].sig, 0),
        _ => panic!("sens list expected"),
    }
    match &flat.procs[0].body {
        Stmt::Assign { lhs, rhs, .. } => {
            assert!(matches!(lhs, Expr::Sig(1)));
            assert!(matches!(rhs, Expr::Sig(0)));
        }
        _ => panic!("assign expected"),
    }
    assert_eq!(flat.assigns.len(), 1);
}

#[test]
fn watched_process_survives_and_keeps_its_signals() {
    let mut flat = sample_flat();
    // Watch the dead process by its display name: it survives together
    // with the signals it references; main drives only unread q, so it
    // is still removed.
    let report = optimise(&mut flat, &["dead_mon".to_string()]);
    let names: Vec<&str> = flat.signals.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"tb.dead"), "{names:?}");
    assert!(!report.removed_procs.contains(&"tb.dead_mon".to_string()));
    assert_eq!(report.removed_procs, vec!["tb.main"]);
    assert_eq!(report.kept_procs, 1);
}

#[test]
fn side_effect_process_survives_without_watched_target() {
    let mut flat = sample_flat();
    flat.procs[1].body = Stmt::SysCall {
        name: "$display".into(),
        args: vec![Expr::Lit(Value::from_bit(crate::value::V1))],
        shapes: Vec::new(),
    };
    let report = optimise(&mut flat, &[]);
    // dead_mon has a syscall: kept; kept code references tb.dead, so the
    // signal stays too.
    assert!(!report.removed_procs.contains(&"tb.dead_mon".to_string()));
    assert!(flat.signals.iter().any(|s| s.name == "tb.dead"));
}

#[test]
fn nothing_watched_removes_everything_unread() {
    let mut flat = sample_flat();
    let report = optimise(&mut flat, &[]);
    // q is written by main but never read/watched: main is dead too.
    assert!(report.removed_signals.contains(&"tb.q".to_string()));
    assert!(report.removed_procs.contains(&"tb.main".to_string()));
    assert_eq!(flat.signals.len(), 1, "only the internal signal stays");
    assert_eq!(flat.signals[0].name, "__objmem_c");
    assert!(flat.procs.is_empty());
    assert!(flat.assigns.is_empty());
}

#[test]
fn proc_display_names_match_watch_namespace() {
    let flat = sample_flat();
    let names = proc_display_names(&flat.procs);
    assert_eq!(names, vec!["tb.main", "tb.dead_mon"]);
}
