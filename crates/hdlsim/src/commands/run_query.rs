//! The `run` query modes (`--list-signals` / `--list-processes`): print the
//! matching names and exit before any simulation. Split from `run.rs` when
//! the module crossed the size limit.

use hdl_sim::Simulator;

/// Match `name` against `pattern`: a pattern containing `*` or `?` is a
/// glob (`*` = any run of characters, `?` = any single character,
/// case-insensitive); anything else is a case-insensitive substring match.
fn pattern_matches(name: &str, pattern: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let pattern = pattern.to_ascii_lowercase();
    if !pattern.contains('*') && !pattern.contains('?') {
        return name.contains(&pattern);
    }
    glob_matches(name.as_bytes(), pattern.as_bytes())
}

/// Glob match: `*` matches any run (including empty), `?` matches one byte.
/// Classic two-pointer backtracking — no recursion, no allocation.
fn glob_matches(name: &[u8], pat: &[u8]) -> bool {
    let (mut n, mut p) = (0, 0);
    let (mut star_p, mut star_n) = (usize::MAX, 0);
    while n < name.len() {
        if p < pat.len() && (pat[p] == b'?' || pat[p] == name[n]) {
            n += 1;
            p += 1;
        } else if p < pat.len() && pat[p] == b'*' {
            star_p = p;
            star_n = n;
            p += 1;
        } else if star_p != usize::MAX {
            p = star_p + 1;
            star_n += 1;
            n = star_n;
        } else {
            return false;
        }
    }
    while p < pat.len() && pat[p] == b'*' {
        p += 1;
    }
    p == pat.len()
}

/// `--list-signals`: a query, not a run — print the (optionally filtered)
/// signal names and exit before any simulation. The names come from the same
/// flat list `--watch` matches against, so a copied name always watches.
/// Matches go to stdout (grep-able), the count to stderr. Patterns with `*`
/// or `?` are globs; plain text is a case-insensitive substring.
pub(super) fn list_signals_exit(sim: &Simulator, pattern: Option<&String>) -> Option<i32> {
    let pattern = pattern?;
    let mut names = sim.signal_names();
    if !pattern.is_empty() {
        names.retain(|n| pattern_matches(n, pattern));
    }
    for n in &names {
        println!("{n}");
    }
    if pattern.is_empty() {
        eprintln!("hdlsim: {} signal(s)", names.len());
    } else if names.is_empty() && (pattern.contains('*') || pattern.contains('?')) {
        eprintln!(
            "hdlsim: 0 signal(s) matching '{}' (patterns with * or ? are globs; plain text is a substring)",
            pattern
        );
    } else {
        eprintln!("hdlsim: {} signal(s) matching '{}'", names.len(), pattern);
    }
    Some(0)
}

/// `--list-processes`: a query, not a run — print the (optionally filtered)
/// process names and their source origins, then exit before any
/// simulation. The names come from the same list `--watch` matches
/// processes against, so a copied name always watches. The name is the
/// first column (grep-able); the origin follows after two spaces. Patterns
/// with `*` or `?` are globs; plain text is a case-insensitive substring.
pub(super) fn list_processes_exit(sim: &Simulator, pattern: Option<&String>) -> Option<i32> {
    let pattern = pattern?;
    let mut entries = sim.process_names();
    if !pattern.is_empty() {
        entries.retain(|(n, _)| pattern_matches(n, pattern));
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
