//! Missing design units: [`unresolved_instance_targets`] walks a compiled
//! design's instance targets and reports the ones no module provides and the
//! resolver cannot load — `deps` uses it to complete the closure and warn
//! instead of failing.

use super::*;

/// One unresolvable instance target, from [`unresolved_instance_targets`].
#[derive(Debug, Clone)]
pub struct MissingUnit {
    /// Instance target name as written (the module name the instantiation
    /// references).
    pub name: String,
    /// One compiled module whose instantiation references it.
    pub referenced_by: String,
    /// The resolver's not-found detail (searched libraries and project
    /// roots), when the resolution failed with one. `None` when candidates
    /// were compiled but none provided the unit.
    pub detail: Option<String>,
    /// Source location of the instantiation that requires the unit
    /// (`file:line:col`, recorded at lowering time).
    pub at: Option<String>,
}

/// Every instance target referenced by a compiled module that no compiled
/// module provides and `resolver` cannot load: the design's missing units.
/// The resolver compiles everything it can find first, repeating to a
/// fixpoint like [`resolve_missing_instance_targets`], so the caller sees the
/// completed closure; a unit reported missing here was attempted after that
/// fixpoint. Resolution failures are collected, not errors. Returns one
/// entry per distinct missing unit (case-insensitive — VHDL binds
/// case-insensitively), with the first referencing module.
///
/// Instance targets are walked as written: a configuration's block bindings
/// are not applied, so a configuration-bound instance whose raw target is
/// missing may be reported spuriously (the bound entity would be compiled
/// during a real flatten).
pub fn unresolved_instance_targets(
    design: &mut Design,
    resolver: &mut dyn UnitResolver,
) -> Vec<MissingUnit> {
    let mut missing: Vec<MissingUnit> = Vec::new();
    loop {
        // One immutable pass: targets no compiled module provides that did
        // not already fail to resolve.
        let mut unbound: Vec<(String, String, Option<String>)> = Vec::new();
        for m in &design.modules {
            for inst in &m.instances {
                if find_instance_target(&design.modules, &inst.module).is_some()
                    || missing
                        .iter()
                        .any(|u| u.name.eq_ignore_ascii_case(&inst.module))
                    || unbound
                        .iter()
                        .any(|(n, _, _)| n.eq_ignore_ascii_case(&inst.module))
                {
                    continue;
                }
                unbound.push((inst.module.clone(), m.name.clone(), inst.at.clone()));
            }
        }
        if unbound.is_empty() {
            return missing;
        }
        let mut any = false;
        for (name, who, at) in unbound {
            match resolver.resolve(design, &name) {
                Ok(true) => any = true,
                Ok(false) => missing.push(MissingUnit {
                    name,
                    referenced_by: who,
                    detail: None,
                    at,
                }),
                Err(detail) => missing.push(MissingUnit {
                    name,
                    referenced_by: who,
                    detail: Some(detail),
                    at,
                }),
            }
        }
        if !any {
            return missing;
        }
        // A resolved file may define other units (multi-unit files), so
        // previously missing names can have become bound — drop them.
        missing.retain(|u| {
            design
                .modules
                .iter()
                .any(|m| m.name.eq_ignore_ascii_case(&u.name))
        });
    }
}

/// Resolve every instance target referenced by any module but absent from `design.modules`, repeating to a fixpoint (resolved modules bring their own instances). Resolution failures are skipped without aborting: the flatten re-reports any unit it actually reaches through the same `UnknownUnit` path as before, so only units that were never going to be instantiated lose their error.
pub(in crate::elab) fn resolve_missing_instance_targets(
    design: &mut Design,
    resolver: &mut dyn UnitResolver,
) -> Result<(), ElabError> {
    loop {
        let mut missing: Vec<String> = Vec::new();
        for m in &design.modules {
            for inst in &m.instances {
                if find_instance_target(&design.modules, &inst.module).is_none()
                    && !missing.iter().any(|n| n.eq_ignore_ascii_case(&inst.module))
                {
                    missing.push(inst.module.clone());
                }
            }
        }
        let mut any = false;
        for name in &missing {
            // A unit the resolver cannot load is skipped, not fatal: the
            // flatten re-reports any unit it actually reaches through the
            // located `UnknownUnit` path, so the design fails on the first
            // unit it really needs, naming its instantiation site — not on
            // the first unit this bulk walk happens to ask the resolver
            // about (an unreferenced missing unit correctly loses its
            // error).
            if resolver.resolve(design, name).is_ok_and(|found| found) {
                any = true;
            }
        }
        if !any {
            return Ok(());
        }
    }
}
