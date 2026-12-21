//! Process lowering: `always`/`initial`/`final` blocks, their sensitivity
//! lists (posedge/negedge/`*`, SV `iff` qualifiers), and the ProcessIr they
//! produce. Split out of `verilog_lower.rs` to keep it at its standards
//! baseline.

use std::collections::HashMap;

use crate::ir::{Edge, EdgeKind, Expr, ModuleIr, ProcKind, ProcessIr, Sens, Stmt};
use crate::value::Value;
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::kinds::SyntaxKind;

use super::{is_expr_node, real_children, Lower};

impl<'a> Lower<'a> {
    /// Scan a process header's children: the explicit sensitivity list (or
    /// the `always_comb`/`always_latch` keyword marker) and the body
    /// statement node. No list at all (`always #5 ...`) means no event
    /// sensitivity — start once at t=0 and loop on the body; `@*` lowers
    /// to `Sens::All` via the SensList arm.
    fn scan_proc_header(
        &mut self,
        kids: &[SyntaxNode],
        kind: ProcKind,
        env: &HashMap<String, Value>,
    ) -> (Sens, Option<SyntaxNode>, String) {
        let mut sens = Sens::List(Vec::new());
        let mut origin = String::new();
        let mut body = None;
        for k in kids {
            match k.kind() {
                SyntaxKind::SensList => {
                    sens = self.lower_sens_list(k, env);
                    let kw = match kind {
                        ProcKind::Initial => "initial",
                        ProcKind::Always => "always",
                    };
                    origin = format!("{} @{}", kw, self.text(k));
                }
                SyntaxKind::Ident | SyntaxKind::Punct => {
                    // `always_comb`/`always_latch`: implicit sensitivity
                    // derived from the body below.
                    let t = self.text(k);
                    if t == "always_comb" || t == "always_latch" {
                        origin = t;
                    }
                }
                _ => body = Some(k.clone()),
            }
        }
        (sens, body, origin)
    }

    /// IEEE 1800-2017 9.2.2.2.1 / 9.2.2.3: the `always_comb`/`always_latch`
    /// implicit sensitivity list is every signal the body reads, EXCLUDING
    /// those the body writes — `binval[j] = binval[j+1] ^ synco_gray[j]`
    /// reads its own target and must not re-trigger the process.
    fn comb_implicit_sens(body: &Stmt) -> Sens {
        let mut reads = Vec::new();
        body.collect_sigs(&mut reads);
        let mut writes = Vec::new();
        body.collect_written(&mut writes);
        reads.retain(|s| !writes.contains(s));
        reads.sort_unstable();
        reads.dedup();
        if reads.is_empty() {
            // Nothing to wake on: run once at t=0, park forever (an
            // empty Sens::All parks with no wake entries).
            Sens::All
        } else {
            Sens::List(
                reads
                    .into_iter()
                    .map(|s| Edge {
                        sig: s,
                        kind: EdgeKind::Any,
                        iff: None,
                    })
                    .collect(),
            )
        }
    }

    pub(super) fn lower_process(
        &mut self,
        module: &mut ModuleIr,
        p: &SyntaxNode,
        env: &HashMap<String, Value>,
    ) {
        let kind = if p.kind() == SyntaxKind::Initial {
            ProcKind::Initial
        } else {
            ProcKind::Always
        };
        let (mut sens, body_node, mut origin) = self.scan_proc_header(&real_children(p), kind, env);
        let body = match body_node {
            Some(b) => self.lower_stmt(&b, env),
            None => Stmt::Null,
        };
        let mut initial = false;
        if origin == "always_comb" || origin == "always_latch" {
            // The implicit list runs once at t=0 as well (`initial`, like
            // VHDL process(all)).
            sens = Self::comb_implicit_sens(&body);
            initial = true;
        }
        if origin.is_empty() {
            origin = match kind {
                ProcKind::Initial => "initial".to_string(),
                ProcKind::Always => "always".to_string(),
            };
        }
        module.processes.push(ProcessIr {
            kind,
            sens,
            body,
            label: String::new(),
            origin,
            gen_scope: self.gen_path.join("."),
            initial,
        });
    }

    pub(super) fn lower_sens_list(&mut self, s: &SyntaxNode, env: &HashMap<String, Value>) -> Sens {
        let mut edges: Vec<Edge> = Vec::new();
        let mut pending = EdgeKind::Any;
        for c in real_children(s) {
            match c.kind() {
                SyntaxKind::Ident => {
                    let t = self.text(&c);
                    if t == "posedge" {
                        pending = EdgeKind::Pos;
                    } else if t == "negedge" {
                        pending = EdgeKind::Neg;
                    }
                    // `or` separators carry no meaning beyond joining the list.
                }
                SyntaxKind::IffCond => {
                    // Event qualifier on the entry lowered just before it.
                    let cond = real_children(&c)
                        .into_iter()
                        .find(|k| is_expr_node(k.kind()))
                        .map(|k| self.lower_expr(&k, env));
                    match edges.last_mut() {
                        Some(e) => e.iff = cond,
                        None => self.err(c.span(), "`iff` qualifier without a preceding event"),
                    }
                }
                _ if is_expr_node(c.kind()) => {
                    let e = self.lower_expr(&c, env);
                    // `a`, `a[1:0]`, `a[i]` — the entry's base signal.
                    let base_sig = match &e {
                        Expr::Sig(id) => Some(*id),
                        Expr::Idx { e, .. } | Expr::Sel { e, .. } => match &**e {
                            Expr::Sig(id) => Some(*id),
                            _ => None,
                        },
                        _ => None,
                    };
                    match base_sig {
                        Some(id) => edges.push(Edge {
                            sig: id,
                            kind: pending,
                            iff: None,
                        }),
                        None => self.err(c.span(), "sensitivity list entry must be a signal"),
                    }
                    pending = EdgeKind::Any;
                }
                _ => {}
            }
        }
        if edges.is_empty() {
            Sens::All
        } else {
            Sens::List(edges)
        }
    }
}
