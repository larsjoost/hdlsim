//! Exact two-state streaming reversals for statically divisible widths.
//!
//! A short top chunk would introduce X bits, which the AOT runtime cannot
//! represent, so capability checking rejects that form explicitly.

use super::codegen::Codegen;
use hdl_ir::elab::Flat;
use hdl_ir::Expr;

pub(super) fn check_exact(flat: &Flat, e: &Expr, slice: u32) -> Result<(), String> {
    let width = super::expr::expr_width(flat, e);
    let slice = usize::try_from(slice.max(1)).map_err(|_| "stream slice width".to_string())?;
    if width == 0 || width > 128 {
        return Err("stream operand width".into());
    }
    if width % slice != 0 && !crate::commands::run_options().aot_4state {
        return Err("stream with short top chunk".into());
    }
    Ok(())
}

impl Codegen<'_> {
    pub(super) fn gen_stream(&self, e: &Expr, slice: u32) -> String {
        self.uses_stream.set(true);
        let inner = self.gen_expr(e);
        let width = self.expr_width(e);
        format!(
            "self.hdl_stream(({inner}) as u128, {width}, {}) as {}",
            slice.max(1),
            self.ty
        )
    }

    pub(super) fn emit_stream_helper(&mut self) {
        if !self.uses_stream.get() {
            return;
        }
        self.out.push_str("impl Sim {\n");
        self.emit_stream_helper_body();
        if self.aot_4state() {
            self.emit_stream_x_helper_body();
        }
        self.out.push_str("}\n\n");
    }

    fn emit_stream_helper_body(&mut self) {
        self.out.push_str(
            r#"    fn hdl_stream(&self, value: u128, width: usize, slice: usize) -> u128 {
        let chunks = width.div_ceil(slice);
        let mask = if slice == 128 { u128::MAX } else { (1u128 << slice) - 1 };
        let mut result = 0u128;
        let mut source_chunk = 0usize;
        while source_chunk < chunks {
            let target_chunk = chunks - 1 - source_chunk;
            let chunk = (value >> (source_chunk * slice)) & mask;
            result |= chunk << (target_chunk * slice);
            source_chunk += 1;
        }
        result
    }
"#,
        );
    }

    fn emit_stream_x_helper_body(&mut self) {
        self.out.push_str(
            r#"    fn hdl_stream_x(&self, x_mask: u128, width: usize, slice: usize) -> u128 {
        let chunks = width.div_ceil(slice);
        let total_bits = chunks * slice;
        let missing = if total_bits > width && total_bits <= 128 {
            ((1u128 << total_bits) - 1) ^ ((1u128 << width) - 1)
        } else {
            0
        };
        let extended = x_mask | missing;
        let mask = if slice == 128 { u128::MAX } else { (1u128 << slice) - 1 };
        let mut result = 0u128;
        let mut source_chunk = 0usize;
        while source_chunk < chunks {
            let target_chunk = chunks - 1 - source_chunk;
            let chunk = (extended >> (source_chunk * slice)) & mask;
            result |= chunk << (target_chunk * slice);
            source_chunk += 1;
        }
        if width < 128 {
            result & ((1u128 << width) - 1)
        } else {
            result
        }
    }
"#,
        );
    }
}
