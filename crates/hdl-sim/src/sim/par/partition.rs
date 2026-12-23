//! The parallel-mode partitioner (`sim/par.rs`): group processes, assigns,
//! and signals into K balanced partitions, compute signal ownership, and
//! flag the boundary signals (owned by one partition, read by another).
//!
//! Grouping starts from the hierarchy: everything under one top-level
//! instance is one cluster. Clusters are then merged by shared *writers*
//! (two units driving the same signal must live in the same partition —
//! ownership must be unique); readers do not merge, they become boundary
//! readers. Finally clusters are dealt to K partitions greedily by weight.
//!
//! Exception: when every writer of a signal drives a provably-disjoint
//! constant bit range that together covers the whole signal (the classic
//! testbench pattern `done_i(k) <= ...` — one port copyback per element),
//! the writers stay in their instance clusters and the signal gets
//! *per-element* ownership: each partition owns its elements' bits,
//! publishes only those ranges, and readers receive spliced updates
//! (`split_by_sig` / `owns_split`). Any overlap, gap, or dynamic index
//! falls back to whole-signal ownership (merge the writers).
//! Returns `None` (serial fallback) for designs that cannot be partitioned
//! safely: `$random`-style calls (shared RNG would diverge per partition),
//! class-object handles, a memory read across a partition boundary
//! (memories are not exchanged per delta), an NBA-written boundary signal
//! read by a foreign continuous assign, or a proc that can be woken by a
//! cross-partition event while also reading a cross-partition signal — the
//! same-timestamp read/write order would then differ from serial FIFO.

use super::split::{
    compute_elem_owners, disjoint_covering, drive_by_signal, unit_drive_ranges, Drive,
};
use super::PartCfg;
use hdl_ir::elab::Flat;
use hdl_ir::SigId;
use std::collections::HashMap;

/// A partitioning plan: per-partition masks plus the global boundary map.
pub(super) struct Plan {
    pub parts: Vec<PartCfg>,
    /// `readers[s]` = partitions other than the owner that read signal `s`
    /// (empty for non-boundary signals).
    pub readers: Vec<Vec<usize>>,
}

/// Partition `flat` into at most `k` partitions; `None` = run serially.
pub(super) fn partition(flat: &Flat, k: usize) -> Option<Plan> {
    if k < 2 {
        return None;
    }
    if has_nondet_calls(flat) {
        return None;
    }
    let n_sig = flat.signals.len();
    let n_proc = flat.procs.len();
    let n_assign = flat.assigns.len();
    let drive = unit_drive_ranges(flat, n_proc, n_assign);
    let by_sig = drive_by_signal(&drive);
    let mut uf = cluster_units(flat, n_proc, n_assign, &drive, &by_sig);
    let (k, comp_part) = deal_clusters(&mut uf, n_proc, n_assign, k);
    let splits = compute_elem_owners(flat, &drive, &by_sig, &comp_part, n_sig);
    let owner = assign_ownership(flat, &comp_part, n_proc, n_sig, &splits, &by_sig);
    let (readers, assign_reads) = compute_readers(flat, &comp_part, n_proc, &owner, n_sig);
    // An NBA-written (`<=`, VHDL signal assign) boundary signal read by a
    // foreign *continuous* assign is not safe to exchange per delta round:
    // the reader's re-evaluation timing within the timestamp depends on
    // delivery rounds, which lockstep cannot match to serial delta order.
    // Such designs run serially.
    if nba_boundary_comb_read(flat, &comp_part, &owner, &readers, &assign_reads) {
        return None;
    }
    // A proc that can be woken by a cross-partition boundary event and also
    // reads a cross-partition boundary signal in its body may observe the
    // latter one round early relative to serial FIFO order (every boundary
    // write of round r is visible to all readers in round r+1). Such designs
    // run serially.
    if racy_boundary_wake_read(flat, &comp_part, &owner) {
        return None;
    }
    let parts = build_parts(
        PartSizes {
            k,
            n_proc,
            n_assign,
            n_sig,
        },
        &comp_part,
        &owner,
        &readers,
        &splits,
    );
    Some(Plan { parts, readers })
}

/// Steps 1-2: union-find clusters of units (procs then assigns) by top-level
/// instance, then merge clusters that write the same signal.
fn cluster_units(
    flat: &Flat,
    n_proc: usize,
    n_assign: usize,
    drive: &[Drive],
    by_sig: &HashMap<SigId, Vec<usize>>,
) -> UnionFind {
    let mut uf = UnionFind::new(n_proc + n_assign);
    let mut by_root: HashMap<&str, Vec<usize>> = HashMap::new();
    for (pid, p) in flat.procs.iter().enumerate() {
        by_root.entry(root_key(&p.scope)).or_default().push(pid);
    }
    for (ai, a) in flat.assigns.iter().enumerate() {
        // Cluster an assign with its driving instance, not with the scope
        // of the signal it drives: `assign q = c;` inside instance `u0` has
        // LHS `q` (a top-level wire, root "") but RHS `u0.c` (root "u0"),
        // and the assign belongs to `u0`'s partition.
        let mut sigs = Vec::new();
        a.lhs.collect_sigs(&mut sigs);
        a.rhs.collect_sigs(&mut sigs);
        let key = sigs
            .iter()
            .map(|s| root_key_of_sig(flat, *s))
            .find(|k| !k.is_empty())
            .unwrap_or("");
        by_root.entry(key).or_default().push(n_proc + ai);
    }
    for units in by_root.values() {
        for &u in &units[1..] {
            uf.union(units[0], u);
        }
    }
    // Writers of one signal share a cluster — unless every writer drives a
    // provably-disjoint constant element range covering the whole signal
    // (per-element ownership; the writers stay in their instance clusters).
    for (&s, units) in by_sig {
        if units.len() >= 2 && disjoint_covering(flat, s, units, drive) {
            continue;
        }
        for &u in &units[1..] {
            uf.union(units[0], u);
        }
    }
    uf
}

/// The signal \u2192 writing units map used both for the writer-merge and for
/// ownership.
/// Step 3: deal clusters to K partitions, greedily balancing weight.
fn deal_clusters(
    uf: &mut UnionFind,
    n_proc: usize,
    n_assign: usize,
    k: usize,
) -> (usize, Vec<usize>) {
    let mut comp_weight: HashMap<usize, usize> = HashMap::new();
    for u in 0..n_proc + n_assign {
        *comp_weight.entry(uf.find(u)).or_insert(0) += 1;
    }
    let mut clusters: Vec<(usize, usize)> = comp_weight.into_iter().collect();
    clusters.sort_unstable_by_key(|c| std::cmp::Reverse(c.1));
    let k = k.min(clusters.len());
    let mut load = vec![0usize; k];
    let mut comp_part = vec![0usize; n_proc + n_assign];
    for (comp, w) in clusters {
        let p = load
            .iter()
            .enumerate()
            .min_by_key(|(_, l)| *l)
            .map(|(i, _)| i)
            .unwrap_or(0);
        load[p] += w;
        for (u, slot) in comp_part.iter_mut().enumerate() {
            if uf.find(u) == comp {
                *slot = p;
            }
        }
    }
    (k, comp_part)
}

/// Step 4: signal ownership \u2014 the partition of any writer (writers share
/// one cluster); undriven signals default to their scope root's partition.
fn assign_ownership(
    flat: &Flat,
    comp_part: &[usize],
    n_proc: usize,
    n_sig: usize,
    splits: &HashMap<SigId, Vec<usize>>,
    by_sig: &HashMap<SigId, Vec<usize>>,
) -> Vec<usize> {
    let mut owner = vec![usize::MAX; n_sig];
    for (&s, ws) in by_sig {
        if splits.contains_key(&s) {
            continue; // split signal: no whole-signal owner (per-element)
        }
        owner[s as usize] = comp_part[ws[0]];
    }
    for (s, slot) in owner.iter_mut().enumerate() {
        if *slot == usize::MAX && !splits.contains_key(&(s as SigId)) {
            *slot = root_part_of_sig(flat, comp_part, n_proc, s as SigId);
        }
    }
    owner
}

/// Step 5: per-signal reader partitions (other than the owner), plus the
/// inverted reads map (`sig` → assigns reading it) reused by the NBA gate
/// so it never re-walks assign expressions per NBA signal.
fn compute_readers(
    flat: &Flat,
    comp_part: &[usize],
    n_proc: usize,
    owner: &[usize],
    n_sig: usize,
) -> (Vec<Vec<usize>>, Vec<Vec<usize>>) {
    let mut readers: Vec<Vec<usize>> = vec![Vec::new(); n_sig];
    let mut assign_reads: Vec<Vec<usize>> = vec![Vec::new(); n_sig];
    let add_reads = |sigs: &[SigId], unit_part: usize, readers: &mut Vec<Vec<usize>>| {
        for &s in sigs {
            if !readers[s as usize].contains(&unit_part) && owner[s as usize] != unit_part {
                readers[s as usize].push(unit_part);
            }
        }
    };
    for (pid, p) in flat.procs.iter().enumerate() {
        let mut sigs = Vec::new();
        p.body.collect_read_sigs(&mut sigs);
        if let hdl_ir::Sens::List(es) = &p.sens {
            for e in es {
                sigs.push(e.sig);
                if let Some(c) = &e.iff {
                    c.collect_sigs(&mut sigs);
                }
            }
        }
        add_reads(&sigs, comp_part[pid], &mut readers);
    }
    for (ai, a) in flat.assigns.iter().enumerate() {
        // Two read sets, both exact: the NBA gate reads RHS sigs plus LHS
        // lvalue sub-reads; the reader-partition set additionally includes
        // the LHS's own signals.
        let mut gate = Vec::new();
        a.rhs.collect_sigs(&mut gate);
        a.lhs.collect_lvalue_reads(&mut gate);
        let mut rs = gate.clone();
        a.lhs.collect_sigs(&mut rs);
        for s in gate {
            assign_reads[s as usize].push(n_proc + ai);
        }
        add_reads(&rs, comp_part[n_proc + ai], &mut readers);
    }
    (readers, assign_reads)
}

/// Step 7: per-partition ownership masks plus boundary flags.
struct PartSizes {
    k: usize,
    n_proc: usize,
    n_assign: usize,
    n_sig: usize,
}

fn build_parts(
    sz: PartSizes,
    comp_part: &[usize],
    owner: &[usize],
    readers: &[Vec<usize>],
    splits: &HashMap<SigId, Vec<usize>>,
) -> Vec<PartCfg> {
    (0..sz.k)
        .map(|p| {
            let mut owns_boundary = vec![false; sz.n_sig];
            let mut owns_split = vec![false; sz.n_sig];
            let mut split_by_sig: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
            for (s, flag) in owns_boundary.iter_mut().enumerate() {
                if owner[s] == p && readers[s].iter().any(|&r| r != p) {
                    *flag = true;
                }
            }
            // Per-element owned signals: this partition's contiguous bit
            // runs (MSB-first), published at each exchange.
            for (&s, bits) in splits {
                let mut runs = Vec::new();
                let mut b = 0;
                while b < bits.len() {
                    if bits[b] == p {
                        let start = b;
                        while b < bits.len() && bits[b] == p {
                            b += 1;
                        }
                        runs.push(((b - 1) as u32, start as u32));
                    } else {
                        b += 1;
                    }
                }
                if !runs.is_empty() {
                    owns_split[s as usize] = true;
                    split_by_sig.insert(s, runs);
                    // Note: NOT owns_boundary — that flag routes
                    // publish_boundary to the whole-image branch, which
                    // would clobber foreign elements. A split signal
                    // always publishes per-range (the branch below); the
                    // publish call itself fires on every write path.
                }
            }
            PartCfg {
                index: p,
                owns_proc: (0..sz.n_proc).map(|pid| comp_part[pid] == p).collect(),
                owns_assign: (0..sz.n_assign)
                    .map(|ai| comp_part[sz.n_proc + ai] == p)
                    .collect(),
                owns_sig: owner.iter().map(|&o| o == p).collect(),
                owns_boundary,
                split_by_sig,
                owns_split,
            }
        })
        .collect()
}

/// True when a signal written from an NBA context (`<=` / VHDL signal
/// assignment) in one partition is read by a continuous assign in another.
fn nba_boundary_comb_read(
    flat: &Flat,
    comp_part: &[usize],
    owner: &[usize],
    readers: &[Vec<usize>],
    assign_reads: &[Vec<usize>],
) -> bool {
    let mut nba_written = Vec::new();
    for p in &flat.procs {
        p.body.collect_nba_driven(&mut nba_written);
    }
    for &s in &nba_written {
        let op = owner[s as usize];
        // Foreign continuous-assign readers: the caller's `assign_reads`
        // maps each signal to the assigns reading it, so no assign
        // expression is walked here (this gate used to re-walk every
        // assign per NBA signal — quadratic on large designs).
        for &ai in &assign_reads[s as usize] {
            if comp_part[ai] == op {
                continue;
            }
            if readers[s as usize].contains(&comp_part[ai]) {
                return true;
            }
        }
    }
    false
}

/// True when some proc both reads a foreign-owned signal in its body and can
/// be woken by a foreign-owned signal (edge list, `@*`, or an `iff`
/// condition) — the same-timestamp read/write order across partitions would
/// then differ from serial FIFO order.
fn racy_boundary_wake_read(flat: &Flat, comp_part: &[usize], owner: &[usize]) -> bool {
    for (pid, p) in flat.procs.iter().enumerate() {
        let q = comp_part[pid];
        let mut body = Vec::new();
        p.body.collect_read_sigs(&mut body);
        if !body.iter().any(|&s| owner[s as usize] != q) {
            continue;
        }
        let woken_foreign = match &p.sens {
            hdl_ir::Sens::All => true,
            hdl_ir::Sens::List(es) => es.iter().any(|e| {
                if owner[e.sig as usize] != q {
                    return true;
                }
                e.iff.as_ref().is_some_and(|c| {
                    let mut cs = Vec::new();
                    c.collect_sigs(&mut cs);
                    cs.iter().any(|&s| owner[s as usize] != q)
                })
            }),
        };
        if woken_foreign {
            return true;
        }
    }
    false
}

/// Root (top-level) key of a scope path string: its first dotted segment.
fn root_key(path: &str) -> &str {
    path.split('.').next().unwrap_or("")
}

/// Partition root key of a signal: its hierarchical name is top-relative
/// (`u0.w`, `gen[0].u.q`, or a bare `clk` at the top), so the first dot
/// segment — the same key `root_key(FlatProc::scope)` produces — is the
/// top-level instance; top-level signals map to "".
fn root_key_of_sig(flat: &Flat, s: SigId) -> &str {
    let name = &flat.signals[s as usize].name;
    let mut it = name.split('.');
    match (it.next(), it.next()) {
        (Some(root), Some(_)) => root,
        _ => "",
    }
}

/// Partition of the scope-root cluster a signal belongs to (fallback owner
/// for undriven signals): find any unit of that root key.
fn root_part_of_sig(flat: &Flat, comp_part: &[usize], n_proc: usize, s: SigId) -> usize {
    let key = root_key_of_sig(flat, s);
    for (pid, p) in flat.procs.iter().enumerate() {
        if root_key(&p.scope) == key {
            return comp_part[pid];
        }
    }
    for (ai, a) in flat.assigns.iter().enumerate() {
        let mut driven = Vec::new();
        a.lhs.collect_driven(&mut driven);
        if driven
            .first()
            .is_some_and(|d| root_key_of_sig(flat, *d) == key)
        {
            return comp_part[n_proc + ai];
        }
    }
    0
}

/// Calls whose results depend on shared state a partition cannot own: the
/// RNG (`$random` & friends — each partition would advance its own copy and
/// diverge) and class-object handles (shared `__objmem_`). Time reads
/// (`$time`/`$now`/…) are safe: lockstep keeps every partition at the same
/// timestamp, so they return identical values.
fn has_nondet_calls(flat: &Flat) -> bool {
    let mut names = Vec::new();
    for p in &flat.procs {
        p.body.collect_call_names(&mut names);
    }
    for a in &flat.assigns {
        a.rhs.collect_call_names(&mut names);
        a.lhs.collect_call_names(&mut names);
    }
    for f in &flat.functions {
        f.body.collect_call_names(&mut names);
    }
    names.iter().any(|n| {
        let l = n.trim_start_matches('$').to_ascii_lowercase();
        l.contains("random")
            || l.starts_with("method::")
            || l.starts_with("getf::")
            || l.starts_with("setf::")
    })
}

/// Disjoint-set union-find over unit ids (procs then assigns).
struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        UnionFind {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdl_ir::elab::{Flat, FlatAssign, FlatProc, FlatSig, Scope};
    use hdl_ir::ir::{Expr, ProcKind, Sens, SigKind, Stmt};

    fn sig(name: &str) -> FlatSig {
        FlatSig {
            name: name.to_string(),
            width: 1,
            kind: SigKind::Wire,
            init: None,
            mem: None,
            signed: false,
            scope: 0,
            real_ranges: Vec::new(),
            res_fn: None,
            dims: Vec::new(),
            is_vhdl: false,
            origin: hdl_ir::ir::SignalOrigin::Normal,
        }
    }

    fn proc(scope: &str, drives: SigId, reads: &[SigId]) -> FlatProc {
        // `drives = reads...;` — an assign whose RHS reads `reads`.
        let mut rhs = Expr::Sig(reads[0]);
        for r in &reads[1..] {
            rhs = Expr::Bin {
                op: hdl_ir::value::BinOp::Add,
                l: Box::new(rhs),
                r: Box::new(Expr::Sig(*r)),
            };
        }
        FlatProc {
            label: String::new(),
            kind: ProcKind::Always,
            sens: Sens::List(Vec::new()),
            body: Stmt::Assign {
                lhs: Expr::Sig(drives),
                rhs,
                nba: false,
            },
            origin: String::new(),
            scope: scope.to_string(),
            initial: false,
        }
    }

    fn flat2() -> Flat {
        // top: clk(0), u0.c(1), u1.c(2); procs: p0 writes clk, p1/p2 (scopes
        // u0/u1) write their own c reading clk.
        Flat {
            elem_dims: HashMap::new(),
            index_enums: HashMap::new(),
            proc_dyn_locals: Vec::new(),
            signals: vec![sig("clk"), sig("u0.c"), sig("u1.c")],
            procs: vec![proc("", 0, &[0]), proc("u0", 1, &[0]), proc("u1", 2, &[0])],
            assigns: Vec::new(),
            functions: Vec::new(),
            scopes: vec![Scope {
                name: "tb".to_string(),
                parent: None,
            }],
            top_scope: 0,
            time_precision_fs: 1_000_000,
        }
    }

    #[test]
    fn two_instances_two_partitions_clk_boundary() {
        let plan = partition(&flat2(), 2).expect("partitionable");
        assert_eq!(plan.parts.len(), 2);
        // clk is written by one partition and read by the other: boundary.
        let clk_readers = &plan.readers[0];
        assert_eq!(
            clk_readers.len(),
            1,
            "clk read by exactly one other partition"
        );
        // Each proc owned by exactly one partition.
        for (pid, _) in plan.parts[0].owns_proc.iter().enumerate() {
            let owners = plan.parts.iter().filter(|p| p.owns_proc[pid]).count();
            assert_eq!(owners, 1);
        }
        // Boundary flag set on the owner of clk.
        let owner = plan.parts.iter().position(|p| p.owns_sig[0]).unwrap();
        assert!(plan.parts[owner].owns_boundary[0]);
    }

    #[test]
    fn random_call_blocks_partitioning() {
        let mut f = flat2();
        f.procs[1].body = Stmt::SysCall {
            name: "$random".to_string(),
            args: Vec::new(),
            shapes: Vec::new(),
        };
        assert!(partition(&f, 2).is_none());
    }

    #[test]
    fn single_cluster_serial() {
        // One instance only -> k.min(clusters) = 1 -> caller falls back.
        let mut f = flat2();
        f.procs.truncate(1);
        f.signals.truncate(1);
        let plan = partition(&f, 4).expect("some plan");
        assert_eq!(plan.parts.len(), 1);
    }

    #[test]
    fn assign_clusters_with_driving_instance() {
        // `assign q = c;` inside u0: LHS is a top-level wire, RHS u0.c —
        // the assign must join u0's cluster, not the top's.
        let mut f = flat2();
        f.signals.push(sig("q0")); // id 3, top-level
        f.assigns.push(FlatAssign {
            lhs: Expr::Sig(3),
            rhs: Expr::Sig(1),
        });
        let plan = partition(&f, 2).expect("partitionable");
        // The assign is owned by the same partition as u0's proc (pid 1).
        let p_proc = plan.parts.iter().position(|p| p.owns_proc[1]).unwrap();
        assert!(plan.parts[p_proc].owns_assign[0]);
        // q0 is owned by u0's partition and is boundary (read nowhere else,
        // but owned != top... readers empty -> not boundary).
        assert!(plan.parts[p_proc].owns_sig[3]);
    }
}
