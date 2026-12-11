//! Tests for the suspend-walk memoization contract: which sub-walks
//! memoize, what their dependence sets contain, and what a cycle taints.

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
        arg_real_ranges: Vec::new(),
        local_real_ranges: Vec::new(),
        defaults: Vec::new(),
        modes: vec![ArgMode::In; calls.len()],
        locals: Vec::new(),
        dyn_locals: Vec::new(),
        hidden: Vec::new(),
        body: Stmt::Block(body),
    }
}

fn call(name: &str) -> Expr {
    Expr::Call {
        name: name.to_string(),
        args: Vec::new(),
        shapes: Vec::new(),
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

fn scan(ex: &Expr, funcs: &FuncMap, cache: &mut SuspCache) -> bool {
    let funcs_ce = CeMap::new();
    let mut visited = HashSet::new();
    let mut consulted = HashSet::new();
    let mut dfs = DfsPath::default();
    expr_suspends_in(
        ex,
        funcs,
        &funcs_ce,
        cache,
        &mut visited,
        &mut consulted,
        &mut dfs,
    )
}

fn entry(cache: &SuspCache, name: &str) -> Option<(bool, HashSet<String>)> {
    cache.get(name).map(|e| (e.found, e.consulted.clone()))
}

#[test]
fn nested_complete_subwalks_are_memoized() {
    // a -> b -> c, c suspends; one outermost scan walks all three, and
    // every sub-walk is back-edge-free, so all three memoize — a later
    // query at any depth hits the cache instead of re-walking.
    let funcs = funcs_of(&[
        fn_ir("a", &["b"], false),
        fn_ir("b", &["c"], false),
        fn_ir("c", &[], true),
    ]);
    let mut cache = SuspCache::new();
    assert!(scan(&call("a"), &funcs, &mut cache));
    for n in ["a", "b", "c"] {
        let (found, _) = entry(&cache, n).unwrap_or_else(|| panic!("{n} memoized"));
        assert!(found, "{n}'s answer found");
    }
}

#[test]
fn cycle_taints_only_below_the_back_edge_target() {
    // x -> y -> x (cycle), y suspends. Scanning x: y's sub-walk is
    // truncated at the back-edge to x, so y stays uncached; x is
    // untainted (the target is x's own frame) and memoizes. A second
    // scan of y alone hits x's entry, sees no back-edge, and memoizes.
    let funcs = funcs_of(&[fn_ir("x", &["y"], false), fn_ir("y", &["x"], true)]);
    let mut cache = SuspCache::new();
    assert!(scan(&call("x"), &funcs, &mut cache));
    assert_eq!(entry(&cache, "x").map(|(f, _)| f), Some(true), "x memoized");
    assert!(!cache.contains_key("y"), "truncated y not memoized");
    assert!(scan(&call("y"), &funcs, &mut cache));
    assert_eq!(
        entry(&cache, "y").map(|(f, _)| f),
        Some(true),
        "y memoized on the clean second walk"
    );
}

#[test]
fn self_recursive_designator_memoizes_when_nested() {
    // a -> r, r -> r (self-recursion), r suspends. Scanning a: r's
    // nested sub-walk hits only the self back-edge (target = r's own
    // frame), so r is complete and memoizes with found=true.
    let funcs = funcs_of(&[fn_ir("a", &["r"], false), fn_ir("r", &["r"], true)]);
    let mut cache = SuspCache::new();
    assert!(scan(&call("a"), &funcs, &mut cache));
    assert_eq!(
        entry(&cache, "r"),
        Some((true, ["r"].iter().map(|s| s.to_string()).collect())),
        "r memoized despite the self back-edge"
    );
}

#[test]
fn tainted_answer_is_never_memoized_even_when_true() {
    // y2 -> x2 -> y2, and x2's suspension is only reachable through the
    // cycle (x2 -> y2 -> x2 -> ...); y2's truncated view must not land
    // in the cache in any walk where a back-edge targets its ancestor.
    // y2 suspends directly here, so its own first walk (outermost) is
    // clean and memoizes — the tainted case is the nested x2 below it.
    let funcs = funcs_of(&[fn_ir("x2", &["y2"], false), fn_ir("y2", &["x2"], true)]);
    let mut cache = SuspCache::new();
    assert!(scan(&call("y2"), &funcs, &mut cache));
    // Outermost y2: complete, memoized. x2 was truncated against y2.
    assert_eq!(entry(&cache, "y2").map(|(f, _)| f), Some(true));
    assert!(!cache.contains_key("x2"), "x2 truncated, not memoized");
    // Second walk of x2 now hits y2's entry and completes cleanly.
    assert!(scan(&call("x2"), &funcs, &mut cache));
    assert_eq!(entry(&cache, "x2").map(|(f, _)| f), Some(true));
}

#[test]
fn dependence_sets_stay_transitive_for_invalidation() {
    // invalidate_suspends_for drops entries whose consulted set contains
    // the mutated designator, so every entry must record the designators
    // its own sub-walk entered — directly or via merged child sets.
    let funcs = funcs_of(&[
        fn_ir("a", &["b"], false),
        fn_ir("b", &["c"], false),
        fn_ir("c", &[], true),
    ]);
    let mut cache = SuspCache::new();
    assert!(scan(&call("a"), &funcs, &mut cache));
    let want: &[(&str, &[&str])] = &[("a", &["a", "b", "c"]), ("b", &["b", "c"]), ("c", &["c"])];
    for (n, deps) in want {
        let (_, got) = entry(&cache, n).unwrap_or_else(|| panic!("{n} memoized"));
        let want: HashSet<String> = deps.iter().map(|s| s.to_string()).collect();
        assert_eq!(got, want, "{n}'s consulted set");
    }
}
