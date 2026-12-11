//! The `run` query modes (`--list-signals` / `--list-processes`): print the
//! matching names and exit before any simulation. Split from `run.rs` when
//! the module crossed the size limit.

use hdl_sim::Simulator;

/// `--list-signals`: a query, not a run — print the (optionally filtered)
/// signal names and exit before any simulation. The names come from the same
/// flat list `--watch` matches against, so a copied name always watches.
/// Matches go to stdout (grep-able), the count to stderr.
pub(super) fn list_signals_exit(sim: &Simulator, pattern: Option<&String>) -> Option<i32> {
    let pattern = pattern?;
    let mut names = sim.signal_names();
    if !pattern.is_empty() {
        let p = pattern.to_ascii_lowercase();
        names.retain(|n| n.to_ascii_lowercase().contains(&p));
    }
    for n in &names {
        println!("{n}");
    }
    if pattern.is_empty() {
        eprintln!("hdlsim: {} signal(s)", names.len());
    } else {
        eprintln!("hdlsim: {} signal(s) matching '{}'", names.len(), pattern);
    }
    Some(0)
}

/// `--list-processes`: a query, not a run — print the (optionally filtered)
/// process names and their source origins, then exit before any
/// simulation. The names come from the same list `--watch` matches
/// processes against, so a copied name always watches. The name is the
/// first column (grep-able); the origin follows after two spaces.
pub(super) fn list_processes_exit(sim: &Simulator, pattern: Option<&String>) -> Option<i32> {
    let pattern = pattern?;
    let mut entries = sim.process_names();
    if !pattern.is_empty() {
        let p = pattern.to_ascii_lowercase();
        entries.retain(|(n, _)| n.to_ascii_lowercase().contains(&p));
    }
    for (n, origin) in &entries {
        println!("{n}  {origin}");
    }
    if pattern.is_empty() {
        eprintln!("hdlsim: {} process(es)", entries.len());
    } else {
        eprintln!(
            "hdlsim: {} process(es) matching '{}'",
            entries.len(),
            pattern
        );
    }
    Some(0)
}
