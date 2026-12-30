//! Syscall capability checking: display/assert/report/finish/memfile tasks.
//! Extracted from `check.rs` to keep that module under the 600-line standard.

use hdl_ir::elab::Flat;
use hdl_ir::internal_names::FUNC_ENV_FINISH;
use hdl_ir::Expr;

pub(super) fn check_syscall(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    // Message args validated by message_supported skip check_narrow_expr:
    // check_expr rejects multi-bit ToString via the restrictive
    // tostring::check, but report context consumes the result as a
    // runtime String (hdl_image helper), not a fixed-width value.
    let mut message_arg: Option<usize> = None;
    match name {
        "display" | "write" | "monitor" | "error" | "fatal" | "warning" | "info" => {
            super::fmt::check_display(flat, args)?;
        }
        "finish" | "stop" | "force" | "release" => {}
        "writememh" | "writememb" => super::memfile::check_syscall(flat, name, args)?,
        "readmemh" | "readmemb" => super::memfile_read_rt::check_readmem(flat, name, args)?,
        "sva_assert" if args.len() == 1 => {}
        _ if name == FUNC_ENV_FINISH => {}
        "assert" => {
            check_assert(flat, args)?;
            if args
                .get(1)
                .is_some_and(|m| super::report::message_supported(flat, m))
            {
                message_arg = Some(1);
            }
        }
        "report" => {
            check_report(flat, args)?;
            if args
                .first()
                .is_some_and(|m| super::report::message_supported(flat, m))
            {
                message_arg = Some(0);
            }
        }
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
    for (i, a) in args.iter().enumerate() {
        if Some(i) == message_arg {
            continue;
        }
        super::funcall::wide::check_narrow_expr(flat, a)?;
    }
    Ok(())
}

fn check_assert(flat: &Flat, args: &[Expr]) -> Result<(), String> {
    if let Some(msg) = args.get(1) {
        if !super::report::message_supported(flat, msg) {
            return Err("dynamic assert message".into());
        }
    }
    Ok(())
}

fn check_report(flat: &Flat, args: &[Expr]) -> Result<(), String> {
    // Zero arguments print an empty note and extra arguments are ignored,
    // exactly like the kernel's systask_report; the message may be any
    // supported string expression (literal, fixed-width value, or
    // 'image/Concat tree) and the severity may be dynamic (matched at
    // runtime, defaulting to note).
    let Some(msg) = args.first() else {
        return Ok(());
    };
    if !super::report::message_supported(flat, msg) {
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
