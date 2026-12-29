//! Function-body syscall capability checks (`assert`, `report`).
//! Extracted from `body.rs` to keep that module under the 600-line standard.

use hdl_ir::elab::{Flat, FlatFunc};
use hdl_ir::Expr;

use super::body::expr_ok;

/// Check a function-body `assert` syscall: [cond, message?, severity?].
/// Condition and optional message generable, optional severity a constant
/// other than `failure` (the default severity is `error`, which prints and
/// continues in both backends). Severity `failure` aborts with a bare
/// `return;` in the generated code — that form cannot exist inside a
/// `-> ty` function method, so failure-severity (and non-constant severity)
/// asserts stay out of the subset.
pub(super) fn assert_ok(
    flat: Option<(&Flat, usize)>,
    args: &[Expr],
    f: &FlatFunc,
    written: &[u128],
) -> bool {
    let Some(cond) = args.first() else {
        return false;
    };
    expr_ok(flat, cond, f, written)
        && args
            .get(1)
            .map(|msg| expr_ok(flat, msg, f, written))
            .unwrap_or(true)
        && match args.get(2) {
            None => true,
            Some(sev) => super::super::expr::lit_string(sev)
                .map(|s| !s.eq_ignore_ascii_case("failure"))
                .unwrap_or(false),
        }
}

/// Check a function-body `report` syscall: [message?, severity?].
/// Same restriction as `assert_ok` on severity — `failure` aborts with
/// `self.exit_code = 1; self.finished = true; return;`, which needs
/// `&mut self` (function methods are `&self`) and a bare `return;` that
/// cannot exist in a `-> ty` method. Dynamic severity is also rejected
/// (it could evaluate to `failure` at runtime). Non-failure severities
/// just `println!` and are safe in `&self` context.
pub(super) fn report_ok(
    flat: Option<(&Flat, usize)>,
    args: &[Expr],
    f: &FlatFunc,
    written: &[u128],
) -> bool {
    args.first()
        .map(|msg| expr_ok(flat, msg, f, written))
        .unwrap_or(true)
        && match args.get(1) {
            None => true,
            Some(sev) => super::super::expr::lit_string(sev)
                .map(|s| !s.eq_ignore_ascii_case("failure"))
                .unwrap_or(false),
        }
}
