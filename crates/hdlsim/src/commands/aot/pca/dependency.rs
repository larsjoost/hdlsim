//! PCA dependency-cycle classification.

use super::Pca;
use hdl_ir::elab::{Flat, FlatProc};
use hdl_ir::{Expr, ProcKind, Sens, SigId, Stmt};
use std::collections::BTreeSet;

pub(super) fn check_independent(flat: &Flat, sid: SigId, rhs: &Expr) -> Result<(), String> {
    let pca = Pca::new(flat);
    let mut inputs = Vec::new();
    rhs.collect_sigs(&mut inputs);
    inputs.sort_unstable();
    inputs.dedup();
    let graph = dependency_graph(flat, &pca);
    let targets = inputs.into_iter().collect::<BTreeSet<_>>();
    if reaches(&graph, sid, &targets).is_some_and(|path| !identity_path(flat, &pca, &path)) {
        return Err("procedural continuous assignment dependency".into());
    }
    Ok(())
}

fn identity_path(flat: &Flat, pca: &Pca<'_>, path: &[SigId]) -> bool {
    let Some((&last, _)) = path.split_last() else {
        return false;
    };
    let start = path[0];
    path.windows(2)
        .all(|edge| identity_edge(flat, pca, edge[0], edge[1]))
        && identity_edge(flat, pca, last, start)
}

fn identity_edge(flat: &Flat, pca: &Pca<'_>, read: SigId, write: SigId) -> bool {
    let verdicts = [
        assign_edge(flat, read, write),
        process_edge(flat, read, write),
        pca_edge(pca, read, write),
    ];
    let mut found = false;
    for verdict in verdicts.into_iter().flatten() {
        if !verdict {
            return false;
        }
        found = true;
    }
    found
}

fn assign_edge(flat: &Flat, read: SigId, write: SigId) -> Option<bool> {
    let mut found = None;
    for assign in &flat.assigns {
        let mut reads = Vec::new();
        assign.rhs.collect_sigs(&mut reads);
        assign.lhs.collect_lvalue_reads(&mut reads);
        let mut writes = Vec::new();
        assign.lhs.collect_driven(&mut writes);
        if !reads.contains(&read) || !writes.contains(&write) {
            continue;
        }
        if !matches!(&assign.lhs, Expr::Sig(sid) if *sid == write)
            || !matches!(&assign.rhs, Expr::Sig(sid) if *sid == read)
        {
            return Some(false);
        }
        found = Some(true);
    }
    found
}

fn process_edge(flat: &Flat, read: SigId, write: SigId) -> Option<bool> {
    let mut found = None;
    for proc in &flat.procs {
        let mut reads = Vec::new();
        process_reads(proc, &mut reads);
        let mut writes = Vec::new();
        proc.body.collect_written(&mut writes);
        if !reads.contains(&read) || !writes.contains(&write) {
            continue;
        }
        if !identity_process(proc, read, write) {
            return Some(false);
        }
        found = Some(true);
    }
    found
}

fn identity_process(proc: &FlatProc, read: SigId, write: SigId) -> bool {
    let mut stmt = &proc.body;
    loop {
        match stmt {
            Stmt::Spanned { inner, .. } => stmt = inner,
            Stmt::Block(stmts) if stmts.len() == 1 => stmt = &stmts[0],
            _ => break,
        }
    }
    matches!(
        stmt,
        Stmt::Assign {
            lhs: Expr::Sig(lhs),
            rhs: Expr::Sig(rhs),
            nba: false,
        } if *lhs == write && *rhs == read
    )
}

fn pca_edge(pca: &Pca<'_>, read: SigId, write: SigId) -> Option<bool> {
    let mut found = None;
    for entry in pca.entries.iter().filter(|entry| entry.active.is_some()) {
        let mut reads = Vec::new();
        entry.rhs.collect_sigs(&mut reads);
        if entry.sid != write || !reads.contains(&read) {
            continue;
        }
        if !matches!(entry.rhs, Expr::Sig(sid) if *sid == read) {
            return Some(false);
        }
        found = Some(true);
    }
    found
}

fn dependency_graph(flat: &Flat, pca: &Pca<'_>) -> Vec<Vec<SigId>> {
    let mut graph = vec![Vec::new(); flat.signals.len()];
    for assign in &flat.assigns {
        let mut reads = Vec::new();
        assign.rhs.collect_sigs(&mut reads);
        assign.lhs.collect_lvalue_reads(&mut reads);
        let mut writes = Vec::new();
        assign.lhs.collect_driven(&mut writes);
        add_edges(&mut graph, &reads, &writes);
    }
    for proc in &flat.procs {
        let mut reads = Vec::new();
        process_reads(proc, &mut reads);
        let mut writes = Vec::new();
        proc.body.collect_written(&mut writes);
        add_edges(&mut graph, &reads, &writes);
    }
    for entry in pca.entries.iter().filter(|entry| entry.active.is_some()) {
        let mut reads = Vec::new();
        entry.rhs.collect_sigs(&mut reads);
        add_edges(&mut graph, &reads, &[entry.sid]);
    }
    graph
}

fn process_reads(proc: &FlatProc, out: &mut Vec<SigId>) {
    if proc.kind == ProcKind::Always {
        match &proc.sens {
            Sens::All => proc.body.collect_read_sigs(out),
            Sens::List(edges) => edge_reads(edges, out),
        }
    }
    super::walk_stmt(&proc.body, &mut |stmt| match stmt {
        Stmt::Wait { sens, .. } => edge_reads(sens, out),
        Stmt::WaitUntil {
            cond,
            sens,
            timeout,
        } => {
            edge_reads(sens, out);
            if let Some(cond) = cond {
                cond.collect_sigs(out);
            }
            if let Some(timeout) = timeout {
                timeout.collect_sigs(out);
            }
        }
        _ => {}
    });
}

fn edge_reads(edges: &[hdl_ir::Edge], out: &mut Vec<SigId>) {
    for edge in edges {
        out.push(edge.sig);
        if let Some(iff) = &edge.iff {
            iff.collect_sigs(out);
        }
    }
}

fn add_edges(graph: &mut [Vec<SigId>], reads: &[SigId], writes: &[SigId]) {
    for &read in reads {
        for &write in writes {
            if let Some(edges) = graph.get_mut(read as usize) {
                edges.push(write);
            }
        }
    }
}

fn reaches(graph: &[Vec<SigId>], start: SigId, targets: &BTreeSet<SigId>) -> Option<Vec<SigId>> {
    let mut stack = vec![(start, vec![start])];
    let mut seen = BTreeSet::new();
    while let Some((current, path)) = stack.pop() {
        if targets.contains(&current) {
            return Some(path);
        }
        if !seen.insert(current) {
            continue;
        }
        if let Some(edges) = graph.get(current as usize) {
            for &next in edges {
                let mut next_path = path.clone();
                next_path.push(next);
                stack.push((next, next_path));
            }
        }
    }
    None
}
