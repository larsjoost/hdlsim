//! Element-granular ownership for split boundary signals.
//!
//! A boundary signal whose writers each drive a provably-disjoint constant
//! bit range that together covers the whole signal (the classic testbench
//! pattern `done_i(k) <= ...` — one port copyback per element) gets
//! *per-element* ownership instead of fusing its writers into one cluster.
//! This module finds those writers (drive ranges, with the bit-position
//! mapping branching on mem backing — plain vectors place element k at bit
//! k, mem-backed arrays follow `Value::concat`'s MSB-end order), verifies
//! disjoint coverage, and computes the per-element owner map. Any overlap,
//! gap, or dynamic index falls back to whole-signal ownership (the caller
//! merges the writers).

use hdl_ir::elab::Flat;
use hdl_ir::ir::Expr;
use hdl_ir::value::BinOp;
use hdl_ir::SigId;
use std::collections::HashMap;

/// Per-unit driven signal ranges (procs then assigns). The optional
/// `(msb, lsb)` bit range is `Some` only for provably-constant element
/// writes; `None` = whole-signal or unknown (conservative).
pub(super) type Drive = Vec<(SigId, Option<(u32, u32)>)>;

/// Constant-fold a small index expression. Port copyback indices arrive as
/// literal arithmetic (`enum'pos(...) - base` lowered to `Bin(Sub, Lit,
/// Lit)`); anything deeper stays dynamic (conservative: whole-signal).
fn const_index(e: &Expr) -> Option<u64> {
    match e {
        Expr::Lit(v) => {
            if v.has_meta() {
                return None; // X bits — not a constant index
            }
            v.to_u64()
        }
        Expr::Bin { op, l, r } => {
            let (a, b) = (const_index(l)?, const_index(r)?);
            match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Total flat bits of a signal's whole-image view (`flat_shape`).
fn total(flat: &Flat, s: SigId) -> u32 {
    flat_shape(flat, s).1
}

/// Flat-image bit total and element width of a signal: mem-backed arrays
/// live as words (`width` = element width, `mem` = depth, element 0 = MSB
/// of the `width * depth` image, exactly like `mem_flat`); plain vectors
/// are their own image.
pub(super) fn flat_shape(flat: &Flat, s: SigId) -> (u32, u32) {
    let sig = &flat.signals[s as usize];
    match sig.mem {
        Some(depth) => (sig.width as u32, (sig.width * depth) as u32),
        None => (0, sig.width as u32),
    }
}

/// Driven bit range of one continuous assign, when provable: `sig(k) <= x`
/// with a folded constant `k` and a bare-signal RHS (element width = the
/// RHS width for plain vectors, the declared element width for mems),
/// or a constant `sig(msb:lsb)` window over a bare signal. Anything else
/// is `None`.
/// Drive range for one continuous-assign LHS: `Some((msb, lsb))` for a
/// provably-constant element/field write, `None` for whole-signal, absent
/// for anything unknown (conservative).
pub(super) fn assign_range(
    flat: &Flat,
    lhs: &Expr,
    rhs: &Expr,
) -> HashMap<SigId, Option<(u32, u32)>> {
    let mut out = HashMap::new();
    match lhs {
        Expr::Idx { .. } => idx_range(flat, lhs, rhs, &mut out),
        Expr::Sel { .. } => sel_range(flat, lhs, rhs, &mut out),
        _ => {}
    }
    out
}

/// `Idx` arm: a whole-element write on a plain vector (element k at bit k)
/// or a mem-backed array (element k at its `mem_flat` bit window).
fn idx_range(flat: &Flat, lhs: &Expr, rhs: &Expr, out: &mut HashMap<SigId, Option<(u32, u32)>>) {
    let Expr::Idx { e, i } = lhs else {
        return;
    };
    let (base, k) = match (&**e, const_index(i)) {
        (Expr::Sig(base), Some(k)) => (*base, k),
        _ => return,
    };
    let Expr::Sig(r) = rhs else {
        return; // non-signal RHS: element width unprovable here
    };
    let (w_elem, t) = match flat.signals[base as usize].mem {
        Some(_) => {
            let (w_elem, t) = flat_shape(flat, base);
            if total(flat, *r) != w_elem || w_elem == 0 {
                return; // RHS must be a whole element
            }
            (w_elem, t)
        }
        None => {
            let w = total(flat, *r);
            let t = total(flat, base);
            if w == 0 || t % w != 0 {
                return;
            }
            (w, t)
        }
    };
    let Some(k) = k
        .checked_mul(w_elem as u64)
        .and_then(|k| u32::try_from(k).ok())
    else {
        return;
    };
    if k + w_elem > t {
        return; // out of range: not a whole-element write
    }
    // Bit-position mapping must match the storage layout each
    // publisher/apply path uses: a mem-backed signal's flat image
    // (`mem_flat` → `Value::concat`) places word 0 at the MSB end,
    // while a plain vector's element write (`set_bit(a)`) places
    // element 0 at the LSB end.
    let lsb = if flat.signals[base as usize].mem.is_some() {
        t - (k + w_elem)
    } else {
        k
    };
    out.insert(base, Some((lsb + w_elem - 1, lsb)));
}
/// `Sel` arm: a constant raw bit-window write; value-bit bounds match the
/// runtime directly.
fn sel_range(flat: &Flat, lhs: &Expr, _rhs: &Expr, out: &mut HashMap<SigId, Option<(u32, u32)>>) {
    let Expr::Sel { e, msb, lsb } = lhs else {
        return;
    };
    let base = match &**e {
        Expr::Sig(base) => *base,
        _ => return,
    };
    let (Some(m), Some(l)) = (const_index(msb), const_index(lsb)) else {
        return;
    };
    let (Ok(m), Ok(l)) = (u32::try_from(m), u32::try_from(l)) else {
        return;
    };
    let (_, t) = flat_shape(flat, base);
    if m < t && l <= m {
        out.insert(base, Some((m, l)));
    }
}

/// Drive analysis for every unit (procs then assigns). Procs drive whole
/// signals (bodies may write any element); assigns get constant ranges when
/// the lowering proves them.
pub(super) fn unit_drive_ranges(flat: &Flat, n_proc: usize, n_assign: usize) -> Vec<Drive> {
    let mut drive = vec![Vec::new(); n_proc + n_assign];
    for (ai, a) in flat.assigns.iter().enumerate() {
        let mut ranges: Vec<(SigId, Option<(u32, u32)>)> =
            match assign_range(flat, &a.lhs, &a.rhs).into_iter().next() {
                Some((s, r)) => vec![(s, r)],
                None => {
                    let mut d = Vec::new();
                    a.lhs.collect_driven(&mut d);
                    d.into_iter().map(|s| (s, None)).collect()
                }
            };
        ranges.sort_unstable();
        ranges.dedup();
        drive[n_proc + ai] = ranges;
    }
    for (pid, pr) in flat.procs.iter().enumerate() {
        let mut d = Vec::new();
        pr.body.collect_driven(&mut d);
        d.sort_unstable();
        d.dedup();
        drive[pid] = d.into_iter().map(|s| (s, None)).collect();
    }
    drive
}

/// Writers by signal: `sig` → units driving it (deduped).
pub(super) fn drive_by_signal(drive: &[Drive]) -> HashMap<SigId, Vec<usize>> {
    let mut by_sig: HashMap<SigId, Vec<usize>> = HashMap::new();
    for (u, ds) in drive.iter().enumerate() {
        for &(s, _) in ds {
            by_sig.entry(s).or_default().push(u);
        }
    }
    by_sig
}

/// True when every unit in `units` drives a constant bit range on `s`, the
/// ranges are pairwise disjoint, and together they cover the whole signal —
/// the precondition for per-element ownership.
pub(super) fn disjoint_covering(flat: &Flat, s: SigId, units: &[usize], drive: &[Drive]) -> bool {
    let (_, t) = flat_shape(flat, s);
    let total = t as usize;
    if total == 0 {
        return false;
    }
    let mut rs = Vec::new();
    for &u in units {
        for &(s2, r) in &drive[u] {
            if s2 != s {
                continue;
            }
            match r {
                None => return false,
                Some(r) => rs.push(r),
            }
        }
    }
    if rs.len() < 2 {
        return false;
    }
    for i in 0..rs.len() {
        for j in (i + 1)..rs.len() {
            let ((m1, l1), (m2, l2)) = (rs[i], rs[j]);
            if l1 <= m2 && l2 <= m1 {
                return false; // overlap
            }
        }
    }
    let mut cov = vec![false; total];
    for &(m, l) in &rs {
        for b in l..=m {
            cov[b as usize] = true;
        }
    }
    cov.iter().all(|&c| c)
}

/// Split signals after dealing: `sig` → per-bit owner partition. A signal
/// splits when every writer drives a disjoint covering constant range and
/// the writers landed in at least two partitions; overlap, uncovered bits,
/// or a single partition fall back to whole-signal ownership (which the
/// cluster merge already arranged for the single-partition case).
pub(super) fn compute_elem_owners(
    flat: &Flat,
    drive: &[Drive],
    by_sig: &HashMap<SigId, Vec<usize>>,
    comp_part: &[usize],
    n_sig: usize,
) -> HashMap<SigId, Vec<usize>> {
    let mut out = HashMap::new();
    for (s, units) in by_sig {
        if units.len() < 2 || !disjoint_covering(flat, *s, units, drive) {
            continue;
        }
        let (_, t) = flat_shape(flat, *s);
        let mut own = vec![usize::MAX; t as usize];
        let mut ok = true;
        'bits: for &u in units {
            for &(s2, r) in &drive[u] {
                if s2 != *s {
                    continue;
                }
                let Some((m, l)) = r else {
                    ok = false;
                    break 'bits;
                };
                for b in l..=m {
                    if own[b as usize] != usize::MAX && own[b as usize] != comp_part[u] {
                        ok = false;
                        break 'bits;
                    }
                    own[b as usize] = comp_part[u];
                }
            }
        }
        if !ok || own.contains(&usize::MAX) {
            continue;
        }
        let first = own[0];
        if own.iter().all(|&o| o == first) {
            continue; // writers share one partition: whole-signal is fine
        }
        out.insert(*s, own);
    }
    let _ = n_sig;
    out
}

pub(super) fn writer_map(flat: &Flat, n_proc: usize) -> HashMap<SigId, Vec<usize>> {
    let mut writers: HashMap<SigId, Vec<usize>> = HashMap::new();
    for (pid, p) in flat.procs.iter().enumerate() {
        let mut d = Vec::new();
        p.body.collect_driven(&mut d);
        for s in d {
            writers.entry(s).or_default().push(pid);
        }
    }
    for (ai, a) in flat.assigns.iter().enumerate() {
        let mut d = Vec::new();
        a.lhs.collect_driven(&mut d);
        for s in d {
            writers.entry(s).or_default().push(n_proc + ai);
        }
    }
    writers
}
