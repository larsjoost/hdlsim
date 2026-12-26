//! Tests for the suspension call-graph contract: transitive answers over
//! the registered designators, cycle safety, O(1) queries against the
//! built graph, and the incremental refresh a registry mutation drives.

use super::*;
use crate::ir::ArgMode;

/// One overload with a body that calls `calls` in order and, when
/// `suspends`, ends in a `wait until`.
fn fn_ir(name: &str, calls: &[&str], suspends: bool) -> FuncIr {
    let mut body: Vec<Stmt> = calls
        .iter()
        .map(|c| {
            Stmt::ExprStmt(Expr::Call {
                name: (*c).to_string(),
                args: Vec::new(),
                shapes: Vec::new(),
            })
        })
        .collect();
    if suspends {
        body.push(Stmt::WaitUntil {
            cond: None,
            sens: Vec::new(),
            timeout: None,
        });
    }
    FuncIr {
        name: name.to_string(),
        ret_width: 1,
        ret_ty: String::new(),
        args: Vec::new(),
        formal_enums: Vec::new(),
        arg_real_ranges: Vec::new(),
        local_real_ranges: Vec::new(),
        defaults: Vec::new(),
        modes: vec![ArgMode::In; calls.len()],
        classes: vec![FormalClass::Constant; calls.len()],
        locals: Vec::new(),
        dyn_locals: Vec::new(),
        uplevel: Vec::new(),
        hidden: Vec::new(),
        body: Stmt::Block(body),
    }
}

fn funcs_of(list: &[FuncIr]) -> FuncMap {
    let mut m = FuncMap::new();
    for f in list {
        m.entry(f.name.to_ascii_lowercase())
            .or_default()
            .push(f.clone());
    }
    m
}

/// Build the graph over `funcs` and query the call `name`.
fn reach(funcs: &FuncMap, name: &str) -> bool {
    let funcs_ce = CeMap::new();
    let mut graph = SuspGraph::default();
    graph.ensure_built(funcs, &funcs_ce);
    graph.can_reach(name)
}

/// Build over `base`, apply `mutate` to a copy of the registry (the
/// caller models `register_func`'s later change), note the mutation for
/// `changed`, and query `name`.
fn reach_after_mutation(
    base: &FuncMap,
    changed: &str,
    name: &str,
    mutate: impl Fn(&mut FuncMap),
) -> bool {
    let mut graph = SuspGraph::default();
    let funcs_ce = CeMap::new();
    graph.ensure_built(base, &funcs_ce);
    let mut registry = base.clone();
    mutate(&mut registry);
    SuspGraph::note_mutation(&mut graph, changed, &registry, &funcs_ce);
    graph.can_reach(name)
}

#[test]
fn suspends_through_a_call_chain() {
    // a -> b -> c, c suspends: the query at a reaches c through b.
    let funcs = funcs_of(&[
        fn_ir("a", &["b"], false),
        fn_ir("b", &["c"], false),
        fn_ir("c", &[], true),
    ]);
    for n in ["a", "b", "c"] {
        assert!(reach(&funcs, n), "{n} reaches the suspender");
    }
}

#[test]
fn pure_chains_stay_clean() {
    // p -> q -> r, nobody suspends.
    let funcs = funcs_of(&[
        fn_ir("p", &["q"], false),
        fn_ir("q", &["r"], false),
        fn_ir("r", &[], false),
    ]);
    for n in ["p", "q", "r"] {
        assert!(!reach(&funcs, n), "{n} must stay clean");
    }
}

#[test]
fn mutual_recursion_finds_the_suspender_and_terminates() {
    // x -> y -> x (cycle), y suspends: both designators reach it, and
    // the graph build terminates on the cycle.
    let funcs = funcs_of(&[fn_ir("x", &["y"], false), fn_ir("y", &["x"], true)]);
    for n in ["x", "y"] {
        assert!(reach(&funcs, n), "{n} reaches the suspender");
    }
}

#[test]
fn self_recursion_finds_the_suspender() {
    let funcs = funcs_of(&[fn_ir("r", &["r"], true), fn_ir("a", &["r"], false)]);
    assert!(reach(&funcs, "a"));
    assert!(reach(&funcs, "r"));
}

#[test]
fn unregistered_call_is_not_a_suspender() {
    // A call to a designator with no registered overload answers false —
    // the forward reference has no body to suspend in.
    let funcs = funcs_of(&[fn_ir("a", &["ghost"], false)]);
    assert!(!reach(&funcs, "a"));
    assert!(!reach(&funcs, "ghost"));
}

#[test]
fn a_stub_body_does_not_suspend_until_registered() {
    // The registered stub has a bodiless body; the query at the caller
    // stays clean. Registering the real body (suspend) flips the caller.
    let mut stub = fn_ir("s", &[], false);
    stub.body = Stmt::Block(Vec::new()); // bodiless: no statements
    let funcs = funcs_of(&[fn_ir("a", &["s"], false), stub]);
    assert!(!reach(&funcs, "a"), "the stub alone cannot suspend");

    let funcs = funcs_of(&[fn_ir("a", &["s"], false)]);
    let flipped = reach_after_mutation(&funcs, "s", "a", |reg: &mut FuncMap| {
        reg.entry("s".to_string())
            .or_default()
            .push(fn_ir("s", &[], true));
    });
    assert!(flipped, "the registered body flips the caller");
}

#[test]
fn a_late_registration_flips_only_its_callers() {
    // clean -> ghost (unregistered), dirty -> susp: registering susp
    // must flip dirty and not clean.
    let funcs = funcs_of(&[
        fn_ir("clean", &["ghost"], false),
        fn_ir("dirty", &["susp"], false),
    ]);
    let dirty = reach_after_mutation(&funcs, "susp", "dirty", |reg: &mut FuncMap| {
        reg.entry("susp".to_string())
            .or_default()
            .push(fn_ir("susp", &[], true));
    });
    assert!(dirty, "dirty reaches the new suspender");
    let clean = reach_after_mutation(&funcs, "susp", "clean", |reg: &mut FuncMap| {
        reg.entry("susp".to_string())
            .or_default()
            .push(fn_ir("susp", &[], true));
    });
    assert!(!clean, "clean must stay clean");
}

#[test]
fn a_procedure_call_in_a_body_counts_as_suspension() {
    // A statement-position call the body executor would drop (a non-$
    // SysCall) is a direct suspender; report/assert are deferrable.
    let mut proc_caller = fn_ir("p", &[], false);
    proc_caller.body = Stmt::Block(vec![Stmt::SysCall {
        name: "math_randomize".to_string(),
        args: Vec::new(),
        shapes: Vec::new(),
    }]);
    let funcs = funcs_of(&[proc_caller]);
    assert!(reach(&funcs, "p"), "a user procedure call suspends");

    let mut reporter = fn_ir("q", &[], false);
    reporter.body = Stmt::Block(vec![Stmt::SysCall {
        name: "report".to_string(),
        args: Vec::new(),
        shapes: Vec::new(),
    }]);
    let funcs = funcs_of(&[reporter]);
    assert!(!reach(&funcs, "q"), "report is deferrable, not suspension");
}
