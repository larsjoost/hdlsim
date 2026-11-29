//! Handle layout for the FST sink — which flat signal each FST handle maps
//! to, and the per-handle widths/real flags derived from it.
//!
//! Handle order = hierarchy emission order (pre-order scope walk, signals in
//! flat order within each scope). Everything downstream (bits array, record
//! chains, geometry, hierarchy block) is indexed by handle = position in this
//! order + 1.
//!
//! Child module of the FST sink ([`super`]).

use hdl_ir::elab::{Flat, Scope};

/// Per-handle layout tables, indexed by handle (= position + 1).
pub(super) struct Layout {
    /// Flat signal indices in handle order.
    pub(super) order: Vec<usize>,
    /// Handle per flat signal index.
    pub(super) handle_of: Vec<usize>,
    /// Bit width per handle (never 0).
    pub(super) widths: Vec<usize>,
    /// Real signals: FST stores them as FST_VT_VCD_REAL with 8 raw f64 bytes
    /// (geom width 0), not as bit chars.
    pub(super) reals: Vec<bool>,
}

/// Dotted path per scope id (parent chains joined with `.`).
pub(super) fn scope_paths(scopes: &[Scope]) -> Vec<String> {
    fn path_of(scopes: &[Scope], paths: &[String], id: usize) -> String {
        let s = &scopes[id];
        match s.parent {
            None => s.name.clone(),
            Some(p) => {
                let pp = &paths[p as usize];
                if pp.is_empty() {
                    s.name.clone()
                } else {
                    format!("{}.{}", pp, s.name)
                }
            }
        }
    }
    let mut paths: Vec<String> = Vec::with_capacity(scopes.len());
    for i in 0..scopes.len() {
        let p = path_of(scopes, &paths, i);
        paths.push(p);
    }
    paths
}

/// Child scope ids per scope id, in flat order.
pub(super) fn child_scopes(flat: &Flat) -> Vec<Vec<usize>> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); flat.scopes.len()];
    for (i, s) in flat.scopes.iter().enumerate() {
        if let Some(p) = s.parent {
            children[p as usize].push(i);
        }
    }
    children
}

/// Pre-order scope walk appending each scope's flat signals to `order`.
fn emit_scope(
    id: usize,
    flat: &Flat,
    children: &Vec<Vec<usize>>,
    order: &mut Vec<usize>,
    emitted: &mut Vec<usize>,
) {
    emitted.push(id);
    for (i, sig) in flat.signals.iter().enumerate() {
        if sig.scope as usize == id {
            order.push(i);
        }
    }
    for &ch in &children[id] {
        emit_scope(ch, flat, children, order, emitted);
    }
}

/// Compute the handle layout for a flat design.
pub(super) fn layout(flat: &Flat) -> Layout {
    let n = flat.signals.len();
    let children = child_scopes(flat);
    let mut order: Vec<usize> = Vec::with_capacity(n);
    // Threading vestige of the original walk; nothing reads it.
    let mut emitted_scopes: Vec<usize> = Vec::new();
    if !flat.scopes.is_empty() {
        emit_scope(
            flat.top_scope as usize,
            flat,
            &children,
            &mut order,
            &mut emitted_scopes,
        );
    }
    // Signals in unreachable scopes (shouldn't happen) still get handles.
    for i in 0..n {
        if !order.contains(&i) {
            order.push(i);
        }
    }
    let handle_of: Vec<usize> = {
        let mut h = vec![0usize; n];
        for (pos, &sig) in order.iter().enumerate() {
            h[sig] = pos;
        }
        h
    };
    let widths: Vec<usize> = order
        .iter()
        .map(|&i| flat.signals[i].width.max(1))
        .collect();
    let reals: Vec<bool> = order
        .iter()
        .map(|&i| flat.signals[i].kind == hdl_ir::SigKind::Real)
        .collect();
    Layout {
        order,
        handle_of,
        widths,
        reals,
    }
}
