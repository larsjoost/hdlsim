//! Runtime `$readmemh`/`$readmemb` support for cases the compile-time
//! normalization in `memfile_read.rs` cannot rewrite: partial windows,
//! short or empty files, X/Z data, `@` directives with duplicates or
//! out-of-range addresses, and dynamic range arguments.
//!
//! The file contents are read at compile time and embedded as a string
//! constant in the generated source (so the AOT cache key tracks them).
//! A runtime helper parses the embedded text token-by-token exactly like
//! the interpreter's `read_mem_file` and writes words into the flat
//! `self.sig[sid]` storage (plus `self.sig_x[sid]` in 4-state mode).

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::{Expr, SigId};
use std::fmt::Write as _;

pub(super) fn check_readmem(flat: &Flat, name: &str, args: &[Expr]) -> Result<(), String> {
    if !super::memfile::literal_filename(args) {
        return Ok(());
    }
    if super::memfile::non_memory_target(flat, args).is_some() {
        return Ok(());
    }
    ReadSpec::new(flat, args, name == "readmemb").map(|_| ())
}

/// True when any process sensitivity list or wait edge references the
/// memory signal. Runtime `$readmemh` writes snapshot `sig_prev` after
/// updating storage so these observers stay asleep, matching the
/// interpreter's dirty-mark propagation.
fn memory_in_sensitivity(flat: &Flat, sid: SigId) -> bool {
    for proc in &flat.procs {
        if let hdl_ir::Sens::List(edges) = &proc.sens {
            if edges.iter().any(|e| e.sig == sid) {
                return true;
            }
        }
        if stmt_has_wait_edge(&proc.body, sid) {
            return true;
        }
    }
    false
}

fn stmt_has_wait_edge(stmt: &hdl_ir::Stmt, sid: SigId) -> bool {
    match stmt {
        hdl_ir::Stmt::Spanned { inner, .. } => stmt_has_wait_edge(inner, sid),
        hdl_ir::Stmt::Block(stmts) => stmts.iter().any(|s| stmt_has_wait_edge(s, sid)),
        hdl_ir::Stmt::Wait { sens, body, .. } => {
            sens.iter().any(|e| e.sig == sid) || stmt_has_wait_edge(body, sid)
        }
        hdl_ir::Stmt::WaitUntil { sens, .. } => sens.iter().any(|e| e.sig == sid),
        hdl_ir::Stmt::If { then, els, .. } => {
            stmt_has_wait_edge(then, sid)
                || els.as_deref().is_some_and(|e| stmt_has_wait_edge(e, sid))
        }
        hdl_ir::Stmt::Case { items, default, .. } => {
            items.iter().any(|(_, b)| stmt_has_wait_edge(b, sid))
                || default
                    .as_deref()
                    .is_some_and(|d| stmt_has_wait_edge(d, sid))
        }
        hdl_ir::Stmt::For {
            init, body, step, ..
        } => {
            stmt_has_wait_edge(init, sid)
                || stmt_has_wait_edge(body, sid)
                || stmt_has_wait_edge(step, sid)
        }
        hdl_ir::Stmt::Repeat { body, .. } => stmt_has_wait_edge(body, sid),
        hdl_ir::Stmt::Delay { stmt, .. } => stmt_has_wait_edge(stmt, sid),
        _ => false,
    }
}

struct ReadSpec<'a> {
    args: &'a [Expr],
    fname: String,
    sid: SigId,
    depth: usize,
    elem_w: usize,
    binary: bool,
}

impl<'a> ReadSpec<'a> {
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
        if matches!(sig.kind, hdl_ir::SigKind::Input | hdl_ir::SigKind::Inout)
            || sig.res_fn.is_some()
        {
            return Err("memory file task memory".into());
        }
        let flat_w = sig.width.max(1).saturating_mul(depth);
        if flat_w > 128 {
            return Err("memory file task memory".into());
        }
        if memory_in_sensitivity(flat, *sid) && super::edge::collect_signals(flat).contains(sid) {
            return Err("memory file task memory".into());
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

impl Codegen<'_> {
    pub(super) fn emit_readmem(&mut self, args: &[Expr], binary: bool, pad: &str) {
        if !super::memfile::literal_filename(args) {
            writeln!(
                self.out,
                "{pad}// readmem with dynamic filename ignored (matches interpreter)"
            )
            .expect("write to String is infallible");
            return;
        }
        if super::memfile::non_memory_target(self.flat, args).is_some() {
            writeln!(
                self.out,
                "{pad}// readmem on non-memory target ignored (matches interpreter)"
            )
            .expect("write to String is infallible");
            return;
        }
        let spec = ReadSpec::new(self.flat, args, binary)
            .expect("readmem arguments validated by check_caps");
        self.uses_readmem_helper.set(true);
        let text = std::fs::read_to_string(&spec.fname).unwrap_or_default();
        let data_const = format!("{:?}", text);
        let fname_const = format!("{:?}", spec.fname);
        let sid = spec.sid;
        let depth = spec.depth;
        let elem_w = spec.elem_w;
        let binary_flag = if spec.binary { "true" } else { "false" };
        writeln!(self.out, "{pad}{{").expect("write to String is infallible");
        let inner = format!("{pad}    ");
        for (name, index) in [("mem_start", 2), ("mem_finish", 3)] {
            if let Some(expr) = spec.args.get(index) {
                let code = self.gen_expr(expr);
                writeln!(
                    self.out,
                    "{inner}let {name}: Option<u64> = Some(({code}) as u64);"
                )
                .expect("write to String is infallible");
            } else {
                writeln!(self.out, "{inner}let {name}: Option<u64> = None;")
                    .expect("write to String is infallible");
            }
        }
        writeln!(
            self.out,
            "{inner}self.hdl_readmem({data_const}, {fname_const}, {sid}, {depth}, {elem_w}, {binary_flag}, mem_start, mem_finish);"
        )
        .expect("write to String is infallible");
        self.emit_readmem_prev_snapshot(sid, &inner);
        writeln!(self.out, "{pad}}}").expect("write to String is infallible");
    }

    fn emit_readmem_prev_snapshot(&mut self, sid: SigId, pad: &str) {
        if !memory_in_sensitivity(self.flat, sid) {
            return;
        }
        writeln!(self.out, "{pad}self.sig_prev[{sid}] = self.sig[{sid}];")
            .expect("write to String is infallible");
        self.emit_sig_prev_x_snapshot(sid, pad);
    }

    pub(super) fn emit_readmem_helper(&mut self) {
        if !self.uses_readmem_helper.get() {
            return;
        }
        self.emit_readmem_fn();
        self.emit_parse_mem_word_fn();
    }

    fn emit_readmem_fn(&mut self) {
        let ty = self.ty;
        let x_write = if self.aot_4state() {
            format!(
                "                        self.sig_x[sid] = ((self.sig_x[sid] as u128 & !mask) | ((x_mask << shift) & mask)) as {ty};\n"
            )
        } else {
            String::new()
        };
        let x_bind = if self.aot_4state() {
            "(val, x_mask)"
        } else {
            "(val, _x_mask)"
        };
        self.out.push_str("impl Sim {\n");
        self.out.push_str(&format!(
            r#"    fn hdl_readmem(&mut self, data: &str, fname: &str, sid: usize, depth: usize, elem_w: usize, binary: bool, start: Option<u64>, finish: Option<u64>) {{
        let mut addr: u64 = start.unwrap_or(0);
        let mut warned = false;
        for tok in data.split_whitespace() {{
            if let Some(hex) = tok.strip_prefix('@') {{
                match u64::from_str_radix(&hex.replace('_', ""), 16) {{
                    Ok(a) => addr = a,
                    Err(_) => print!("[warning] bad address directive '{{}}' in '{{}}'", tok, fname),
                }}
                continue;
            }}
            let in_window = start.is_none_or(|s| addr >= s) && finish.is_none_or(|f| addr <= f);
            if in_window {{
                if let Some({x_bind}) = hdl_parse_mem_word(tok, elem_w, binary) {{
                    if (addr as usize) < depth {{
                        let shift = (depth - 1 - addr as usize) * elem_w;
                        let elem_mask: u128 = if elem_w >= 128 {{ u128::MAX }} else {{ (1u128 << elem_w) - 1 }};
                        let mask = elem_mask << shift;
                        self.sig[sid] = ((self.sig[sid] as u128 & !mask) | ((val << shift) & mask)) as {ty};
{x_write}                    }} else if !warned {{
                        warned = true;
                        print!("[warning] '{{}}': address {{:#x}} beyond memory depth {{}}; extending with x", fname, addr, depth);
                    }}
                }}
            }}
            addr += 1;
        }}
    }}
"#,
        ));
        self.out.push_str("}\n\n");
    }

    fn emit_parse_mem_word_fn(&mut self) {
        self.out.push_str(
            r#"fn hdl_parse_mem_word(tok: &str, width: usize, binary: bool) -> Option<(u128, u128)> {
    let cleaned: String = tok.chars().filter(|c| *c != '_').collect();
    let radix = if binary { 2 } else { 16 };
    let bits_per_char = if binary { 1 } else { 4 };
    let has_xz = cleaned.chars().any(|c| matches!(c.to_ascii_lowercase(), 'x' | 'z' | '?'));
    if !has_xz {
        let digits = cleaned.strip_prefix('+').unwrap_or(&cleaned);
        let v = u128::from_str_radix(digits, radix).ok()?;
        let mask = if width >= 128 { u128::MAX } else { (1u128 << width) - 1 };
        return Some((v & mask, 0));
    }
    let mut val: u128 = 0;
    let mut x_mask: u128 = if width >= 128 { u128::MAX } else { (1u128 << width) - 1 };
    for (i, c) in cleaned.chars().enumerate() {
        let from_lsb = (cleaned.len() - 1 - i) * bits_per_char;
        let lower = c.to_ascii_lowercase();
        if matches!(lower, 'x' | 'z' | '?') {
            continue;
        }
        if let Some(d) = c.to_digit(radix) {
            for j in 0..bits_per_char {
                let idx = from_lsb + j;
                if idx >= width {
                    continue;
                }
                x_mask &= !(1u128 << idx);
                if (d >> j) & 1 == 1 {
                    val |= 1u128 << idx;
                }
            }
        }
    }
    Some((val, x_mask))
}

"#,
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clamp_sel_write_mirrors_the_kernel() {
        let f = super::super::lhs::clamp_sel_write;
        assert_eq!(f(64, 8, 5), Some((5, 4)));
        assert_eq!(f(64, 103, 100), None);
        assert_eq!(f(64, 64, 64), None);
        assert_eq!(f(64, 65, 62), Some((62, 2)));
        assert_eq!(f(64, 63, 0), Some((0, 64)));
        assert_eq!(f(0, 0, 0), None);
        assert_eq!(f(64, 0, 3), Some((0, 1)));
        assert_eq!(f(64, 0, 100), Some((0, 1)));
        assert_eq!(f(4, 7, 4), None);
        assert_eq!(f(4, 3, 0), Some((0, 4)));
    }
}
