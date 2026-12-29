//! Syscall capability checking: display/assert/report/finish/memfile tasks.
//! Extracted from `check.rs` to keep that module under the 600-line standard.

use hdl_ir::elab::Flat;
use hdl_ir::internal_names::FUNC_ENV_FINISH;
use hdl_ir::Expr;

pub(super) fn check_syscall(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    match name {
        "display" | "write" | "monitor" | "error" | "fatal" | "warning" | "info" => {
            super::fmt::check_display(flat, args)?;
        }
        "finish" | "stop" | "force" | "release" => {}
        "writememh" | "writememb" => super::memfile::check_syscall(flat, name, args)?,
        "sva_assert" if args.len() == 1 => {}
        _ if name == FUNC_ENV_FINISH => {}
        "assert" => check_assert(flat, args)?,
        "report" => check_report(flat, args)?,
        _ => {
            // User procedure call: resolve the name against flat.functions
            // and validate the callee through the same capability check
            // used for function calls. Procedures are statements (not
            // nested expressions), so &mut self methods are safe — but the
            // minimal subset supported here uses &self (all-In formals,
            // read-only uplevel, no copy-back).
            let arg_real = |arg: &Expr| super::real::expr_is_real(flat, arg);
            match super::funcall::lookup::resolve_call(flat, name, args, &arg_real) {
                Some(idx) => {
                    if !super::funcall::supported_procedure(flat, idx) {
                        return Err(format!("syscall '{name}'"));
                    }
                }
                None => return Err(format!("syscall '{name}'")),
            }
        }
    }
    for a in args {
        super::funcall::wide::check_narrow_expr(flat, a)?;
    }
    Ok(())
}

fn check_assert(flat: &Flat, args: &[Expr]) -> Result<(), String> {
    if let Some(msg) = args.get(1) {
        if super::expr::lit_string(msg).is_none() && super::fmt::string_width(flat, msg).is_none() {
            return Err("dynamic assert message".into());
        }
    }
    Ok(())
}

fn check_report(flat: &Flat, args: &[Expr]) -> Result<(), String> {
    // Zero arguments print an empty note and extra arguments are ignored,
    // exactly like the kernel's systask_report; the message may be any
    // string-width expression (hdl_string handles partial top bytes) and
    // the severity may be dynamic (matched at runtime, defaulting to note).
    let Some(msg) = args.first() else {
        return Ok(());
    };
    if super::expr::lit_string(msg).is_none() && super::fmt::string_width(flat, msg).is_none() {
        return Err("dynamic report message".into());
    }
    if let Some(severity) = args.get(1) {
        if let Some(lit) = super::expr::lit_string(severity) {
            match lit.to_ascii_lowercase().as_str() {
                "note" | "warning" | "error" | "failure" => {}
                _ => return Err("report severity".into()),
            }
        }
    }
    Ok(())
}
