//! Static design heuristics — backs `hdlsim analyze`.
//!
//! Pure IR analysis, no simulation: for every module in the design, find
//! signals that are never driven (W0501) or never read (W0502). Ports count
//! as driven/read from the outside according to their direction, so an input
//! is only reported when nothing inside reads it, and an output only when
//! nothing inside drives it. Findings are lint-style codes, explained by
//! `hdlsim explain`.

use crate::ir::{Conn, Design, Dir, Edge, Expr, ModuleIr, Sens, SigId, SigKind, Stmt};
use hdl_syntax::diagnostic::Severity;
use std::collections::HashSet;

/// One heuristic finding. No span: the IR does not keep declaration spans.
#[derive(Clone, Debug)]
pub struct Finding {
    pub code: &'static str,
    pub severity: Severity,
    pub module: String,
    pub signal: String,
    pub message: String,
}

impl Finding {
    /// `warning[W0501] counter.q: never driven`
    pub fn render(&self) -> String {
        let color = hdl_syntax::diagnostic::color_enabled();
        let code = match self.severity {
            Severity::Error => "1;31",
            Severity::Warning => "1;33",
            Severity::Note => "1;34",
        };
        format!(
            "{} {}.{}: {}",
            hdl_syntax::diagnostic::paint(
                color,
                code,
                &format!("{}[{}]", self.severity.name(), self.code)
            ),
            self.module,
            self.signal,
            self.message
        )
    }
}

fn read(e: &Expr, reads: &mut HashSet<SigId>) {
    let mut v = Vec::new();
    e.collect_sigs(&mut v);
    reads.extend(v);
}

/// Collect signal ids assigned by `lhs` (the root of Idx/Sel chains counts:
/// `mem[i] = x` drives `mem`).
fn lhs_roots(e: &Expr, out: &mut HashSet<SigId>) {
    match e {
        Expr::Sig(id) => {
            out.insert(*id);
        }
        Expr::Idx { e: x, .. } | Expr::Sel { e: x, .. } => lhs_roots(x, out),
        Expr::Concat(parts) => {
            for p in parts {
                lhs_roots(p, out);
            }
        }
        other => read(other, out),
    }
}

fn walk_stmt(s: &Stmt, driven: &mut HashSet<SigId>, reads: &mut HashSet<SigId>) {
    match s {
        Stmt::Return(e) => read(e, reads),
        Stmt::Block(ss) => {
            for s in ss {
                walk_stmt(s, driven, reads);
            }
        }
        Stmt::If { cond, then, els } => walk_if(cond, then, els.as_deref(), driven, reads),
        Stmt::Case {
            expr,
            items,
            default,
            ..
        } => walk_case(expr, items, default.as_deref(), driven, reads),
        Stmt::Assign { lhs, rhs, .. } => assign_reads(lhs, rhs, None, driven, reads),
        Stmt::ProcContAssign { lhs, rhs } => assign_reads(lhs, rhs, None, driven, reads),
        // `deassign` stops driving the target; it neither reads nor drives.
        Stmt::Deassign { .. } => {}
        Stmt::AssignDelayed {
            lhs, rhs, delay, ..
        } => assign_reads(lhs, rhs, Some(delay), driven, reads),
        Stmt::Delay { stmt, .. } => walk_stmt(stmt, driven, reads),
        Stmt::Wait { sens, body } => {
            edge_reads(sens, reads);
            walk_stmt(body, driven, reads);
        }
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => walk_wait_until(cond.as_ref(), sens, timeout.as_ref(), reads),
        Stmt::SysCall { args, .. } => syscall_reads(args, reads),
        Stmt::For {
            init,
            cond,
            step,
            body,
        } => walk_for(init, cond, step, body, driven, reads),
        Stmt::Repeat { count, body } => {
            read(count, reads);
            walk_stmt(body, driven, reads);
        }
        Stmt::ExprStmt(e) => read(e, reads),
        Stmt::Break { .. } | Stmt::Continue { .. } | Stmt::Null => {}
        Stmt::Spanned { inner, .. } => walk_stmt(inner, driven, reads),
    }
}

/// An `if` reads its condition and walks both branches.
fn walk_if(
    cond: &Expr,
    then: &Stmt,
    els: Option<&Stmt>,
    driven: &mut HashSet<SigId>,
    reads: &mut HashSet<SigId>,
) {
    read(cond, reads);
    walk_stmt(then, driven, reads);
    if let Some(e) = els {
        walk_stmt(e, driven, reads);
    }
}

/// A case reads its selector, every choice expression, and walks every body.
fn walk_case(
    expr: &Expr,
    items: &[(Vec<Expr>, Stmt)],
    default: Option<&Stmt>,
    driven: &mut HashSet<SigId>,
    reads: &mut HashSet<SigId>,
) {
    read(expr, reads);
    for (pats, body) in items {
        for p in pats {
            read(p, reads);
        }
        walk_stmt(body, driven, reads);
    }
    if let Some(d) = default {
        walk_stmt(d, driven, reads);
    }
}

/// Procedural/continuous/delayed assignment: drive the LHS roots, read the
/// RHS — plus the delay expression of a delayed assignment.
fn assign_reads(
    lhs: &Expr,
    rhs: &Expr,
    delay: Option<&Expr>,
    driven: &mut HashSet<SigId>,
    reads: &mut HashSet<SigId>,
) {
    lhs_roots(lhs, driven);
    read(rhs, reads);
    if let Some(d) = delay {
        read(d, reads);
    }
}

/// A wait parks on the listed edges: every edge's signal is read.
fn edge_reads(sens: &[Edge], reads: &mut HashSet<SigId>) {
    for e in sens {
        reads.insert(e.sig);
    }
}

/// `wait until cond [for T]` reads the edge signals, the resume condition,
/// and the timeout expression.
fn walk_wait_until(
    cond: Option<&Expr>,
    sens: &[Edge],
    timeout: Option<&Expr>,
    reads: &mut HashSet<SigId>,
) {
    edge_reads(sens, reads);
    if let Some(c) = cond {
        read(c, reads);
    }
    if let Some(t) = timeout {
        read(t, reads);
    }
}

/// A system call reads every argument expression.
fn syscall_reads(args: &[Expr], reads: &mut HashSet<SigId>) {
    for a in args {
        read(a, reads);
    }
}

/// A `for` loop reads its condition; init, step, and body are walked.
fn walk_for(
    init: &Stmt,
    cond: &Expr,
    step: &Stmt,
    body: &Stmt,
    driven: &mut HashSet<SigId>,
    reads: &mut HashSet<SigId>,
) {
    walk_stmt(init, driven, reads);
    read(cond, reads);
    walk_stmt(step, driven, reads);
    walk_stmt(body, driven, reads);
}

fn analyze_module(m: &ModuleIr) -> Vec<Finding> {
    let mut driven: HashSet<SigId> = HashSet::new();
    let mut reads: HashSet<SigId> = HashSet::new();
    collect_activity(m, &mut driven, &mut reads);
    // Ports are driven/read from the outside per their direction.
    for p in &m.ports {
        match p.dir {
            Dir::In | Dir::Inout => {
                driven.insert(p.sig);
            }
            Dir::Out => {
                reads.insert(p.sig);
            }
        }
    }
    report_findings(m, &driven, &reads)
}

/// Everything inside the module that drives or reads signals: continuous
/// assigns, processes (with their sensitivity lists), functions, and the
/// expressions of instance connections.
fn collect_activity(m: &ModuleIr, driven: &mut HashSet<SigId>, reads: &mut HashSet<SigId>) {
    for a in &m.assigns {
        lhs_roots(&a.lhs, driven);
        read(&a.rhs, reads);
    }
    for p in &m.processes {
        if let Sens::List(edges) = &p.sens {
            for e in edges {
                reads.insert(e.sig);
            }
        }
        walk_stmt(&p.body, driven, reads);
    }
    for f in &m.functions {
        walk_stmt(&f.body, driven, reads);
    }
    for inst in &m.instances {
        for c in &inst.conns {
            // Shorthand/wildcard conns carry no expression here: they resolve
            // against the parent scope at elaboration time.
            let e = match c {
                Conn::Named(_, e) => e,
                Conn::Positional(e) => e,
                Conn::ByName(_) | Conn::Wildcard => continue,
            };
            read(e, reads);
        }
        for (_, e) in &inst.param_overrides {
            read(e, reads);
        }
    }
}

/// One finding per signal the module itself neither drives nor reads
/// (genvar markers excluded): W0501 never driven, W0502 never read.
fn report_findings(m: &ModuleIr, driven: &HashSet<SigId>, reads: &HashSet<SigId>) -> Vec<Finding> {
    let mut out = Vec::new();
    for (i, s) in m.signals.iter().enumerate() {
        if s.kind == SigKind::Genvar {
            continue;
        }
        let id = i as SigId;
        if !driven.contains(&id) {
            out.push(Finding {
                code: "W0501",
                severity: Severity::Warning,
                module: m.name.clone(),
                signal: s.name.clone(),
                message: "signal is never driven (constant X)".to_string(),
            });
        }
        if !reads.contains(&id) {
            out.push(Finding {
                code: "W0502",
                severity: Severity::Warning,
                module: m.name.clone(),
                signal: s.name.clone(),
                message: "signal is never read".to_string(),
            });
        }
    }
    out
}

/// Run all heuristics over every module in the design. Deterministic order:
/// module order, then signal order.
pub fn analyze_design(design: &Design) -> Vec<Finding> {
    let mut out = Vec::new();
    for m in &design.modules {
        out.extend(analyze_module(m));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ir::{AssignIr, Edge, EdgeKind, PortIr, ProcKind, ProcessIr, SignalIr};
    use crate::value::Value;
    use std::collections::HashMap;

    fn sig(name: &str, width: usize, kind: SigKind) -> SignalIr {
        SignalIr {
            name: name.to_string(),
            width,
            kind,
            init: None,
            mem: None,
            signed: false,
            res_fn: None,
            dims: Vec::new(),
            origin: crate::ir::SignalOrigin::Normal,
        }
    }

    fn port(name: &str, dir: Dir, sig: SigId) -> PortIr {
        PortIr {
            name: name.to_string(),
            dir,
            sig,
        }
    }

    /// module m(input clk, output q); wires dead / unused_in / tmp.
    fn sample() -> ModuleIr {
        ModuleIr {
            name: "m".to_string(),
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            proc_dyn_locals: Vec::new(),
            params: vec![],
            ports: vec![port("clk", Dir::In, 0), port("q", Dir::Out, 1)],
            signals: vec![
                sig("clk", 1, SigKind::Input),
                sig("q", 8, SigKind::Output),
                sig("dead", 8, SigKind::Wire),
                sig("unused_in", 1, SigKind::Wire),
                sig("tmp", 8, SigKind::Wire),
            ],
            assigns: vec![],
            processes: vec![ProcessIr {
                label: String::new(),
                kind: ProcKind::Always,
                sens: Sens::List(vec![Edge {
                    sig: 0,
                    kind: EdgeKind::Pos,
                    iff: None,
                }]),
                body: Stmt::Assign {
                    lhs: Expr::Sig(4),
                    rhs: Expr::Lit(Value::from_u64(8, 1)),
                    nba: false,
                },
                origin: "always @(posedge clk)".to_string(),
                gen_scope: String::new(),
                initial: false,
            }],
            functions: vec![],
            instances: vec![],
            time_unit_fs: 1_000_000,
            is_vhdl: false,
            real_ranges: HashMap::new(),
            sig_dims_debug: None,
            time_precision_fs: 1_000_000,
        }
    }

    #[test]
    fn finds_undriven_and_unread_signals() {
        let mut m = sample();
        // q <- tmp, so q is driven and tmp is read.
        m.assigns.push(AssignIr {
            at: None,
            lhs: Expr::Sig(1),
            rhs: Expr::Sig(4),
        });
        let design = Design {
            modules: vec![m],
            top: None,
            packages: Default::default(),
            pkg_funcs: Default::default(),
            configurations: Default::default(),
        };
        let fs = analyze_design(&design);
        // dead: neither driven nor read; unused_in: neither driven nor read;
        // q: driven by the assign and read as an output port; tmp: driven by
        // the process and read by the assign; clk: input + in sens list.
        assert!(
            fs.iter().any(|f| f.code == "W0501" && f.signal == "dead"),
            "{:?}",
            fs
        );
        assert!(
            fs.iter().any(|f| f.code == "W0502" && f.signal == "dead"),
            "{:?}",
            fs
        );
        assert!(
            fs.iter()
                .any(|f| f.code == "W0501" && f.signal == "unused_in"),
            "{:?}",
            fs
        );
        assert!(
            fs.iter()
                .any(|f| f.code == "W0502" && f.signal == "unused_in"),
            "{:?}",
            fs
        );
        for s in ["clk", "q", "tmp"] {
            assert!(!fs.iter().any(|f| f.signal == s), "{:?}", fs);
        }
        assert_eq!(fs.len(), 4, "{:?}", fs);
    }

    #[test]
    fn clean_module_has_no_findings() {
        let mut m = sample();
        m.assigns.push(AssignIr {
            at: None,
            lhs: Expr::Sig(1),
            rhs: Expr::Sig(4),
        });
        // drive dead from unused_in, drive unused_in itself, read tmp in the body.
        m.assigns.push(AssignIr {
            at: None,
            lhs: Expr::Sig(2),
            rhs: Expr::Sig(3),
        });
        m.assigns.push(AssignIr {
            at: None,
            lhs: Expr::Sig(3),
            rhs: Expr::Lit(Value::from_u64(1, 0)),
        });
        m.processes[0].body = Stmt::Block(vec![
            Stmt::Assign {
                lhs: Expr::Sig(4),
                rhs: Expr::Sig(3),
                nba: false,
            },
            Stmt::ExprStmt(Expr::Bin {
                op: crate::value::BinOp::Add,
                l: Box::new(Expr::Sig(4)),
                r: Box::new(Expr::Sig(2)),
            }),
        ]);
        let design = Design {
            modules: vec![m],
            top: None,
            packages: Default::default(),
            pkg_funcs: Default::default(),
            configurations: Default::default(),
        };
        assert!(analyze_design(&design).is_empty());
    }

    #[test]
    fn memory_indexed_write_counts_as_driven() {
        let mut m = sample();
        let mut mem = sig("mem", 8, SigKind::Reg);
        mem.mem = Some(256);
        m.signals.push(mem);
        m.assigns.push(AssignIr {
            at: None,
            lhs: Expr::Sig(1),
            rhs: Expr::Bin {
                op: crate::value::BinOp::Add,
                l: Box::new(Expr::Sig(4)),
                r: Box::new(Expr::Sig(5)),
            },
        });
        m.processes[0].body = Stmt::Assign {
            lhs: Expr::Idx {
                e: Box::new(Expr::Sig(5)),
                i: Box::new(Expr::Lit(Value::from_u64(32, 0))),
            },
            rhs: Expr::Lit(Value::from_u64(8, 7)),
            nba: false,
        };
        let design = Design {
            modules: vec![m],
            top: None,
            packages: Default::default(),
            pkg_funcs: Default::default(),
            configurations: Default::default(),
        };
        let fs = analyze_design(&design);
        assert!(!fs.iter().any(|f| f.signal == "mem"), "{:?}", fs);
    }

    /// Strip ANSI SGR sequences: colors are on by default now, so a rendered
    /// finding may carry them — the test pins the lint-style text itself.
    fn strip_sgr(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        let mut rest = s.chars();
        while let Some(c) = rest.next() {
            if c == '\u{1b}' {
                for c2 in rest.by_ref() {
                    if c2 == 'm' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn render_is_lint_style() {
        let f = Finding {
            code: "W0501",
            severity: Severity::Warning,
            module: "m".to_string(),
            signal: "dead".to_string(),
            message: "signal is never driven (constant X)".to_string(),
        };
        assert_eq!(
            strip_sgr(&f.render()),
            "warning[W0501] m.dead: signal is never driven (constant X)"
        );
    }
}
