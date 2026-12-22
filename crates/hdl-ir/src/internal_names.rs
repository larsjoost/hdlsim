//! Central registry of internal name prefixes and magic function names.
//!
//! All creators (in `hdl-ir` lowering) and detectors (in `hdlsim` /
//! `hdl-sim`) must reference these constants instead of inline string
//! literals. This prevents the class of bug where a creator changes a
//! prefix without updating all detectors — the `__const_` detector
//! checked `starts_with` on the full hierarchical path instead of path
//! components (fixed in PR #453), and went undetected because the
//! prefix was an implicit convention rather than a shared constant.
//!
//! Coding rule: never inline these strings. Always use the constants.

/// Catch-all prefix for compiler-generated (hidden) signals. Any
/// signal with a name component starting with `__` is internal.
///
/// Detected by: `hdl-ir/src/optimise.rs` (keep_sig),
/// `hdl-sim/src/sim/build.rs` (hidden signal init).
pub const HIDDEN_PREFIX: &str = "__";

/// Prefix for materialized constant-array memory signals.
///
/// Created by: `hidden_const_name` in `hdl-ir/src/vhdl_lower/env.rs`,
/// `hdl-ir/src/vhdl_lower/objects.rs`.
/// Detected by: `has_const_prefix` in
/// `hdlsim/src/commands/aot/const_mem.rs`.
///
/// The prefix appears on a single dot-separated name component (the
/// module-level name), not necessarily at the start of the full
/// hierarchical path. Detectors must split on `.` and check each
/// component.
pub const CONST_MEM_PREFIX: &str = "__const_";

/// Prefix for process-variable signals: `__p{proc_idx}_var_{name}`.
///
/// Created by: `register_proc_var` in
/// `hdl-ir/src/vhdl_lower/proc_vars.rs`.
pub const PROC_VAR_PREFIX: &str = "__p";

/// Infix for process-variable signals: `__p{proc_idx}_var_{name}`.
///
/// Created by: `register_proc_var` in
/// `hdl-ir/src/vhdl_lower/proc_vars.rs`.
pub const PROC_VAR_INFIX: &str = "_var_";

/// Prefix for for-loop iteration variables.
///
/// Created by: `hdl-ir/src/vhdl_lower/loops.rs`.
pub const FOR_LOOP_PREFIX: &str = "__for_";

/// Prefix for uplevel reference signals.
///
/// Created by: `hdl-ir/src/vhdl_lower/subprogram/uplevel.rs`.
pub const UPLEVEL_PREFIX: &str = "__up_";

/// Prefix for Verilog foreach loop variables.
///
/// Created by: `hdl-ir/src/verilog_lower/stmt_loop.rs`.
pub const FOREACH_PREFIX: &str = "__foreach_";

/// Prefix for UDP state signals.
///
/// Created by: `hdl-ir/src/verilog_lower/udp.rs`.
pub const UDP_PREFIX: &str = "__udp_";

/// Prefix for Verilog class object memory signals.
///
/// Created by: `hdl-ir/src/verilog_lower/class.rs`.
/// Detected by: `build_objmem` in `hdl-sim/src/sim/build.rs`.
pub const OBJMEM_PREFIX: &str = "__objmem_";

/// `$const_idx(val, idx, width)` — flattened constant-array read.
///
/// Created by: `lower_const_array_index` in
/// `hdl-ir/src/vhdl_lower/objects.rs`.
/// Detected by: `hdl-sim/src/sim/eval_call.rs`,
/// `hdlsim/src/commands/aot/check.rs`,
/// `hdlsim/src/commands/aot/const_mem.rs`.
pub const FUNC_CONST_IDX: &str = "$const_idx";

/// `$now` — current simulation time.
pub const FUNC_NOW: &str = "$now";

/// `$array_size` — array dimension size query.
pub const FUNC_ARRAY_SIZE: &str = "$array_size";

/// `$env_finish(status)` — VHDL-2008 `std.env.finish`.
pub const FUNC_ENV_FINISH: &str = "$env_finish";

/// `$real_image` — real-to-string conversion.
pub const FUNC_REAL_IMAGE: &str = "$real_image";

/// `$pos` — enumeration position query.
pub const FUNC_POS: &str = "$pos";

/// `$val` — enumeration value query.
pub const FUNC_VAL: &str = "$val";

/// `$delayed` — delayed signal value query.
pub const FUNC_DELAYED: &str = "$delayed";

/// `$this` — protected-type self reference.
pub const FUNC_THIS: &str = "$this";
