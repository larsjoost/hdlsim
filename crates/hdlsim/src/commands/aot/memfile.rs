//! Fixed-depth `$writememh`/`$writememb` capability checks and emission.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId};
use std::fmt::Write as _;

pub(super) fn literal_filename(args: &[Expr]) -> bool {
    matches!(args.first(), Some(Expr::Lit(v)) if !v.real && v.is_known())
}

/// When the writemem target is a signal but not a read-write memory, the
/// interpreter's `write_mem_file` iterates an empty word list and creates
/// an empty file. Returns the filename and signal id for that case.
pub(super) fn non_memory_target(flat: &Flat, args: &[Expr]) -> Option<(String, SigId)> {
    let Expr::Lit(value) = args.first()? else {
        return None;
    };
    if value.real || !value.is_known() {
        return None;
    }
    let Expr::Sig(sid) = args.get(1)? else {
        return None;
    };
    if super::const_mem::is_rw_mem(flat, *sid) {
        return None;
    }
    let sig = flat.signals.get(*sid as usize)?;
    if sig.mem.is_some() {
        return None;
    }
    Some((super::fmt::string_of(value), *sid))
}

pub(super) fn check_syscall(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    match name {
        "writememh" | "writememb" => {
            if !literal_filename(args) {
                return Ok(());
            }
            if non_memory_target(flat, args).is_some() {
                return Ok(());
            }
            WriteSpec::new(flat, args, name == "writememb").map(|_| ())
        }
        _ => Err(format!("syscall '{name}'")),
    }
}

struct WriteSpec<'a> {
    args: &'a [Expr],
    fname: String,
    sid: SigId,
    depth: usize,
    elem_w: usize,
    binary: bool,
}

impl<'a> WriteSpec<'a> {
    fn new(flat: &Flat, args: &'a [Expr], binary: bool) -> Result<Self, String> {
        if !(2..=4).contains(&args.len()) {
            return Err("memory file task arguments".into());
        }
        let Expr::Lit(value) = &args[0] else {
            return Err("memory file task filename".into());
        };
        if value.real || !value.is_known() {
            return Err("memory file task filename".into());
        }
        let Expr::Sig(sid) = &args[1] else {
            return Err("memory file task memory".into());
        };
        if !super::const_mem::is_rw_mem(flat, *sid) {
            return Err("memory file task memory".into());
        }
        let sig = &flat.signals[*sid as usize];
        let depth = sig.mem.unwrap_or(0);
        if depth == 0 {
            return Err("memory file task memory".into());
        }
        if !known_range_args(args) {
            return Err("memory file task range".into());
        }
        Ok(Self {
            args,
            fname: super::fmt::string_of(value),
            sid: *sid,
            depth,
            elem_w: sig.width.max(1),
            binary,
        })
    }
}

fn known_range_args(args: &[Expr]) -> bool {
    if crate::commands::run_options().aot_4state {
        return true;
    }
    args.iter().skip(2).all(|arg| match arg {
        Expr::Lit(value) => !value.real && value.is_known(),
        Expr::Sig(_) => true,
        _ => false,
    })
}

impl Codegen<'_> {
    pub(super) fn emit_writemem(&mut self, args: &[Expr], binary: bool, pad: &str) {
        if !literal_filename(args) {
            writeln!(
                self.out,
                "{pad}// writemem with dynamic filename ignored (matches interpreter)"
            )
            .expect("write to String is infallible");
            return;
        }
        if let Some((fname, _sid)) = non_memory_target(self.flat, args) {
            let fname_const = format!("{:?}", fname);
            let scope = if self.current_scope.is_empty() {
                String::new()
            } else {
                format!(" (at {})", self.current_scope)
            };
            writeln!(
                self.out,
                "{pad}if let Err(mem_error) = std::fs::write({fname_const}, \"\") {{"
            )
            .expect("write to String is infallible");
            let message = format!(
                "print!(\"[error] cannot write memory file '{{}}': {{}}{{}}\", {}, mem_error, {:?});",
                fname_const, scope
            );
            writeln!(self.out, "{pad}    {message}").expect("write to String is infallible");
            writeln!(self.out, "{pad}}}").expect("write to String is infallible");
            return;
        }
        let spec = WriteSpec::new(self.flat, args, binary)
            .expect("writemem arguments validated by check_caps");
        self.uses_display_helpers.set(true);
        writeln!(self.out, "{pad}{{").expect("write to String is infallible");
        let inner = format!("{pad}    ");
        self.emit_writemem_range(&spec, &inner);
        self.emit_writemem_accumulators(&inner);
        self.emit_writemem_loop(&spec, &inner);
        self.emit_writemem_write(&spec, &inner);
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_writemem_range(&mut self, spec: &WriteSpec, pad: &str) {
        for (name, index) in [("mem_start", 2), ("mem_finish", 3)] {
            if let Some(expr) = spec.args.get(index) {
                let code = self.gen_expr(expr);
                if self.aot_4state() {
                    let x_code = self.gen_expr_x_masked(expr, 64);
                    let ty = self.ty;
                    writeln!(
                        self.out,
                        "{pad}let {name}: Option<u64> = if ({x_code}) != 0{ty} {{ None }} else {{ Some(({code}) as u64) }};"
                    )
                    .expect("write to String is infallible");
                } else {
                    writeln!(
                        self.out,
                        "{pad}let {name}: Option<u64> = Some(({code}) as u64);"
                    )
                    .expect("write to String is infallible");
                }
            } else {
                writeln!(self.out, "{pad}let {name}: Option<u64> = None;")
                    .expect("write to String is infallible");
            }
        }
    }

    fn emit_writemem_accumulators(&mut self, pad: &str) {
        writeln!(self.out, "{pad}let mut mem_out = String::new();")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}let mut mem_row = 0usize;")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}let mut mem_prev: Option<u64> = None;")
            .expect("write to String is infallible");
    }

    fn emit_writemem_loop(&mut self, spec: &WriteSpec, pad: &str) {
        let depth = spec.depth;
        writeln!(self.out, "{pad}for mem_addr in 0..{depth}u64 {{")
            .expect("write to String is infallible");
        let inner = format!("{pad}    ");
        writeln!(
            self.out,
            "{inner}if !(mem_start.is_none_or(|s| mem_addr >= s) && mem_finish.is_none_or(|f| mem_addr <= f)) {{"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{inner}    continue;").expect("write to String is infallible");
        writeln!(self.out, "{inner}}}").expect("write to String is infallible");
        self.emit_writemem_directive(&inner);
        self.emit_writemem_word(spec, &inner);
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_writemem_directive(&mut self, pad: &str) {
        writeln!(
            self.out,
            "{pad}if mem_row == 8 || mem_prev.is_some_and(|p| p + 1 != mem_addr) || (mem_prev.is_none() && mem_addr != 0) {{"
        )
        .expect("write to String is infallible");
        let inner = format!("{pad}    ");
        writeln!(self.out, "{inner}if !mem_out.is_empty() {{")
            .expect("write to String is infallible");
        writeln!(self.out, "{inner}    mem_out.push('\\n');")
            .expect("write to String is infallible");
        writeln!(self.out, "{inner}}}").expect("write to String is infallible");
        writeln!(
            self.out,
            "{inner}mem_out.push_str(&format!(\"@{{:x}}\\n\", mem_addr));"
        )
        .expect("write to String is infallible");
        writeln!(self.out, "{inner}mem_row = 0;").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_writemem_word(&mut self, spec: &WriteSpec, pad: &str) {
        let ty = self.ty;
        let sid = spec.sid;
        let depth = spec.depth;
        let elem_w = spec.elem_w;
        let mask = super::const_mem::mem_elem_mask(ty, elem_w);
        writeln!(
            self.out,
            "{pad}let mem_shift: u32 = (({depth}u64 - 1 - mem_addr) * {elem_w}u64) as u32;"
        )
        .expect("write to String is infallible");
        writeln!(
            self.out,
            "{pad}let mem_word: {ty} = (self.sig[{sid}] >> mem_shift) & {mask};"
        )
        .expect("write to String is infallible");
        let formatted = if self.aot_4state() {
            writeln!(
                self.out,
                "{pad}let mem_xword: {ty} = (self.sig_x[{sid}] >> mem_shift) & {mask};"
            )
            .expect("write to String is infallible");
            if spec.binary {
                format!("self.hdl_binary_x(mem_word as u128, mem_xword as u128, {elem_w})")
            } else {
                format!("self.hdl_grouped_x(mem_word as u128, mem_xword as u128, {elem_w}, 4, 16)")
            }
        } else if spec.binary {
            format!("self.hdl_binary(mem_word as u128, {elem_w})")
        } else {
            format!("self.hdl_grouped(mem_word as u128, {elem_w}, 4, 16)")
        };
        writeln!(self.out, "{pad}mem_out.push_str(&{formatted});")
            .expect("write to String is infallible");
        writeln!(self.out, "{pad}mem_out.push(' ');").expect("write to String is infallible");
        writeln!(self.out, "{pad}mem_row += 1;").expect("write to String is infallible");
        writeln!(self.out, "{pad}mem_prev = Some(mem_addr);")
            .expect("write to String is infallible");
    }

    fn emit_writemem_write(&mut self, spec: &WriteSpec, pad: &str) {
        let fname = format!("{:?}", spec.fname);
        let scope = if self.current_scope.is_empty() {
            String::new()
        } else {
            format!(" (at {})", self.current_scope)
        };
        writeln!(
            self.out,
            "{pad}if let Err(mem_error) = std::fs::write({fname}, mem_out) {{"
        )
        .expect("write to String is infallible");
        let message = format!(
            "print!(\"[error] cannot write memory file '{{}}': {{}}{{}}\", {}, mem_error, {:?});",
            fname, scope
        );
        writeln!(self.out, "{pad}    {message}").expect("write to String is infallible");
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }
}
