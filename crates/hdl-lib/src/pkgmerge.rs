//! Package merging for the compile pipeline: `package p` and
//! `package body p` arrive as two entries with the same name — their
//! items merge instead of last-wins, and the design-wide const-eval
//! fallback (`Design::pkg_funcs`) stays in sync with the merged pool.

use hdl_ir::Design;

/// Merge the file's packages into `design.packages`.
pub(super) fn register_vhdl_packages(
    design: &mut Design,
    packages: Vec<hdl_ir::vhdl_lower::PackageIr>,
) {
    for p in packages {
        sync_pkg_funcs(design, &p);
        match design.packages.entry(p.name.clone()) {
            std::collections::hash_map::Entry::Occupied(mut e) => {
                merge_package_entry(e.get_mut(), p);
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(std::rc::Rc::new(p));
            }
        }
    }
}

/// Keep the design-wide const-eval fallback (`pkg_funcs`) in sync with
/// `design.packages`: the delta to the entry's functions is `p.functions` in
/// both the insert and the merge case. Building it here — once per package
/// arrival — replaces a per-file rebuild of the whole package closure in the
/// lowerer, which was quadratic in design size.
fn sync_pkg_funcs(design: &mut Design, p: &hdl_ir::vhdl_lower::PackageIr) {
    let funcs = std::rc::Rc::make_mut(&mut design.pkg_funcs);
    for f in &p.functions {
        let entry = funcs.entry(f.name.to_ascii_lowercase()).or_default();
        let mut merged: Vec<hdl_ir::FuncIr> = entry.iter().map(|c| (**c).clone()).collect();
        merge_spec_and_body(&mut merged, f);
        *entry = merged.into_iter().map(std::rc::Rc::new).collect();
    }
}

/// The stub-replacement rule of the package lowerer's `register_func`
/// (vhdl_lower/package.rs), applied where a package body's functions merge
/// into a pool that already holds the declaration's stubs: a real body
/// replaces the same-name same-arity stub (keeping the spec's interface
/// defaults when the body records none), a stub never displaces a real
/// body, and two real bodies with the same arity coexist (genuine
/// width-indistinguishable overloads). Without this, a package whose body
/// lives in a separate unit keeps both its spec stub and its body in the
/// candidate pool, and the runtime dispatch — first match wins — executes
/// the empty stub (every call returns the type's default value).
fn merge_spec_and_body(pool: &mut Vec<hdl_ir::FuncIr>, f: &hdl_ir::FuncIr) {
    let is_stub = |c: &hdl_ir::FuncIr| hdl_ir::is_bodiless(&c.body);
    if is_stub(f)
        && pool
            .iter()
            .any(|c| c.args.len() == f.args.len() && !is_stub(c))
    {
        return; // a real body already covers this signature
    }
    match pool
        .iter()
        .position(|c| c.args.len() == f.args.len() && is_stub(c))
    {
        Some(i) if !is_stub(f) => {
            let mut owned = f.clone();
            if !owned.defaults.iter().any(|d| d.is_some()) {
                owned.defaults = pool[i].defaults.clone();
            }
            pool[i] = owned;
        }
        _ => pool.push(f.clone()),
    }
}

/// Merge a package body/second entry's items into the existing
/// `design.packages` entry.
fn merge_package_entry(
    e: &mut std::rc::Rc<hdl_ir::vhdl_lower::PackageIr>,
    p: hdl_ir::vhdl_lower::PackageIr,
) {
    let e = std::rc::Rc::make_mut(e);
    e.types.extend(p.types);
    e.consts.extend(p.consts);
    for f in p.functions {
        merge_spec_and_body(&mut e.functions, &f);
    }
    e.rec_field_tys.extend(p.rec_field_tys);
    for (n, pt) in p.prot_tys {
        // Body entry (state fields + initializers) wins
        // over the declaration's.
        match e.prot_tys.iter_mut().find(|(en, _)| *en == n) {
            Some(entry) => entry.1 = pt,
            None => e.prot_tys.push((n, pt)),
        }
    }
    e.sig_types.extend(p.sig_types);
    e.sig_widths.extend(p.sig_widths);
    e.const_tys.extend(p.const_tys);
    if e.generics.is_empty() {
        e.generics = p.generics;
    }
    e.uses.extend(p.uses);
    e.alias_names.extend(p.alias_names);
    if e.decl.is_none() {
        e.decl = p.decl;
    }
    if e.src.is_none() {
        e.src = p.src;
    }
}
