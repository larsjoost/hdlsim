//! Pre-elaboration parameter resolution: positional generic-map actuals get
//! their formal names filled in, and VHDL entities instantiated with constant
//! generic bindings are re-lowered as per-binding variants through the unit
//! resolver. Split out of `elab.rs` to keep it at its standards baseline.

use super::*;

/// Positional generic-map actuals bind to the target's generics in
/// declaration order (VHDL only — Verilog `#(…)` overrides are always
/// named). More positional actuals than the target has generics is an
/// error; an unknown target unit is skipped here and reported by
/// elaboration proper.
pub(super) fn resolve_positional_params(design: &mut Design) -> Result<(), ElabError> {
    for mi in 0..design.modules.len() {
        for ii in 0..design.modules[mi].instances.len() {
            let has_pos = design.modules[mi].instances[ii]
                .param_overrides
                .iter()
                .any(|(n, _)| n.is_none());
            if !has_pos {
                continue;
            }
            let unit = design.modules[mi].instances[ii].module.clone();
            let where_ = design.modules[mi].instances[ii].name.clone();
            let Some(tid) = find_instance_target(&design.modules, &unit) else {
                continue;
            };
            if !design.modules[tid].is_vhdl {
                continue; // Verilog `#(…)` overrides are always named
            }
            let names: Vec<String> = design.modules[tid]
                .params
                .iter()
                .map(|p| p.name.clone())
                .collect();
            let inst = &mut design.modules[mi].instances[ii];
            let mut k = 0usize;
            for (n, _) in inst.param_overrides.iter_mut() {
                if n.is_some() {
                    continue;
                }
                match names.get(k) {
                    Some(name) => *n = Some(name.clone()),
                    None => {
                        return Err(ElabError::Message(format!(
                            "{}: more positional generic-map actuals than '{}' has generics ({})",
                            if where_.is_empty() {
                                design.modules[mi].name.clone()
                            } else {
                                format!("{}.{}", design.modules[mi].name, where_)
                            },
                            unit,
                            names.len()
                        )))
                    }
                }
                k += 1;
            }
        }
    }
    Ok(())
}

/// Re-lower VHDL entities instantiated with constant generic-map actuals as
/// per-binding variants (the resolver lowers entity+generics to a distinct
/// unit name and returns it). Fixed-point iteration: a variant may itself
/// instantiate further generic entities. Only known-constant bindings key a
/// variant; X-valued actuals carry no binding information.
pub(super) fn bind_param_variants(
    design: &mut Design,
    resolver: &mut dyn UnitResolver,
) -> Result<(), String> {
    loop {
        let mut changed = false;
        for mi in 0..design.modules.len() {
            for ii in 0..design.modules[mi].instances.len() {
                if design.modules[mi].instances[ii].param_overrides.is_empty() {
                    continue;
                }
                let unit = design.modules[mi].instances[ii].module.clone();
                let Some(tid) = find_instance_target(&design.modules, &unit) else {
                    continue;
                };
                // Only VHDL entities can be re-lowered as generic-map variants.
                if !design.modules[tid].is_vhdl || design.modules[tid].params.is_empty() {
                    continue;
                }
                let mut params: HashMap<String, Value> = HashMap::new();
                for (n, e) in &design.modules[mi].instances[ii].param_overrides {
                    let Some(n) = n else { continue }; // resolved by resolve_positional_params
                    if let Expr::Lit(v) = e {
                        // An X-valued actual carries no binding information:
                        // it is what an initializer fell back to when it
                        // could not be const-folded. Keying a variant on it
                        // duplicates the whole entity/architecture lowering
                        // (and its diagnostics) for a garbage key — skip it
                        // so the instance shares the base (or a variant
                        // keyed by the real-valued params only).
                        if v.is_known() {
                            params.insert(n.to_ascii_lowercase(), v.clone());
                        }
                    }
                }
                if params.is_empty() {
                    continue;
                }
                if let Some(v) = resolver.resolve_variant(design, &unit, &params, tid)? {
                    if v != unit {
                        design.modules[mi].instances[ii].module = v;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return Ok(());
        }
    }
}
