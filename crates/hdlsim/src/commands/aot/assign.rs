//! Continuous assign support: static schedule (topological order) and
//! code emission for the assign fixpoint.
//!
//! Assigns are evaluated after the NBA region and before edge detection.
//! A topological order ensures each assign reads up-to-date values from
//! its predecessors — a single pass converges for acyclic graphs.
//! Cyclic graphs fall back to the interpreter.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::Expr;
use std::fmt::Write as _;

/// Compute a topological order for continuous assigns.
/// Returns `None` if the assign graph has a cycle or is unclassifiable.
pub fn compute_schedule(flat: &Flat) -> Option<Vec<usize>> {
    let n = flat.assigns.len();
    if n == 0 {
        return Some(Vec::new());
    }
    let (in_degree, edges) = build_assign_graph(flat)?;
    kahn_topological_sort(in_degree, edges)
}

/// Build the assign dependency graph: in-degree counts and successor edges.
fn build_assign_graph(flat: &Flat) -> Option<(Vec<u32>, Vec<Vec<usize>>)> {
    let n = flat.assigns.len();
    let n_sig = flat.signals.len();
    let mut writers: Vec<Vec<usize>> = vec![Vec::new(); n_sig];
    for (ai, a) in flat.assigns.iter().enumerate() {
        let Expr::Sig(sid) = &a.lhs else {
            return None;
        };
        if (*sid as usize) >= n_sig {
            return None;
        }
        writers[*sid as usize].push(ai);
    }
    let mut in_degree = vec![0u32; n];
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (ai, a) in flat.assigns.iter().enumerate() {
        let mut inputs = Vec::new();
        collect_input_sigs(&a.rhs, &mut inputs);
        inputs.sort_unstable();
        inputs.dedup();
        for s in inputs {
            if (s as usize) >= n_sig {
                continue;
            }
            for &w in &writers[s as usize] {
                if w == ai {
                    return None;
                }
                edges[w].push(ai);
                in_degree[ai] += 1;
            }
        }
    }
    Some((in_degree, edges))
}

/// Kahn's algorithm: topological sort. Returns `None` on cycle.
fn kahn_topological_sort(mut in_degree: Vec<u32>, edges: Vec<Vec<usize>>) -> Option<Vec<usize>> {
    let n = in_degree.len();
    let mut order = Vec::with_capacity(n);
    let mut queue: std::collections::VecDeque<usize> =
        (0..n).filter(|&ai| in_degree[ai] == 0).collect();
    while let Some(ai) = queue.pop_front() {
        order.push(ai);
        for &succ in &edges[ai] {
            in_degree[succ] -= 1;
            if in_degree[succ] == 0 {
                queue.push_back(succ);
            }
        }
    }
    if order.len() != n {
        return None;
    }
    Some(order)
}

/// Collect signal ids read by an expression (conservative: all Sig nodes).
fn collect_input_sigs(e: &Expr, out: &mut Vec<u32>) {
    match e {
        Expr::Sig(sid) => out.push(*sid),
        Expr::Un { e, .. } => collect_input_sigs(e, out),
        Expr::Bin { l, r, .. } => {
            collect_input_sigs(l, out);
            collect_input_sigs(r, out);
        }
        Expr::Cond { c, t, e } => {
            collect_input_sigs(c, out);
            collect_input_sigs(t, out);
            collect_input_sigs(e, out);
        }
        _ => {}
    }
}

impl Codegen<'_> {
    /// Emit the continuous assign evaluation function. Called from the
    /// run loop after NBA and before edge detection.
    pub fn emit_assigns(&mut self, schedule: &[usize]) {
        if schedule.is_empty() {
            return;
        }
        writeln!(self.out, "// Continuous assigns (static schedule)")
            .expect("write to String is infallible");
        writeln!(self.out, "impl Sim {{").expect("write to String is infallible");
        writeln!(self.out, "    #[inline(always)]").expect("write to String is infallible");
        writeln!(self.out, "    fn eval_assigns(&mut self) -> bool {{")
            .expect("write to String is infallible");
        writeln!(self.out, "        let mut changed = false;")
            .expect("write to String is infallible");
        for &ai in schedule {
            let a = &self.flat.assigns[ai];
            let Expr::Sig(sid) = &a.lhs else {
                continue;
            };
            let rhs_code = self.gen_expr(&a.rhs);
            writeln!(self.out, "        if self.sig[{sid}] != {rhs_code} {{")
                .expect("write to String is infallible");
            writeln!(
                self.out,
                "            self.sig_prev[{sid}] = self.sig[{sid}];"
            )
            .expect("write to String is infallible");
            writeln!(self.out, "            self.sig[{sid}] = {rhs_code};")
                .expect("write to String is infallible");
            writeln!(self.out, "            changed = true;")
                .expect("write to String is infallible");
            writeln!(self.out, "        }}").expect("write to String is infallible");
        }
        writeln!(self.out, "        changed").expect("write to String is infallible");
        writeln!(self.out, "    }}").expect("write to String is infallible");
        writeln!(self.out, "}}").expect("write to String is infallible");
        writeln!(self.out).expect("write to String is infallible");
    }
}
