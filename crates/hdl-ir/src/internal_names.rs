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
//!
//! Note: signal classification now uses the `SignalOrigin` enum on
//! `SignalIr`/`FlatSig` rather than name-prefix detection. The prefix
//! constants below are used by creators when constructing names; detectors
//! should check `signal.origin` instead of parsing names.

/// Prefix for materialized constant-array memory signals.
///
/// Created by: `hidden_const_name` in `hdl-ir/src/vhdl_lower/env.rs`,
/// `hdl-ir/src/vhdl_lower/objects.rs`.
/// Detected by: `SignalOrigin::ConstMemory` on the signal (set during
/// lowering), checked in `hdlsim/src/commands/aot/const_mem.rs`.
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
/// Detected by: `SignalOrigin::ObjMem` on the signal, checked in
/// `build_objmem` in `hdl-sim/src/sim/build.rs`.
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

/// `$phys_image` — physical-type-to-string conversion with units.
pub const FUNC_PHYS_IMAGE: &str = "$phys_image";

/// `$pos` — enumeration position query.
pub const FUNC_POS: &str = "$pos";

/// `$val` — enumeration value query.
pub const FUNC_VAL: &str = "$val";

/// `$delayed` — delayed signal value query.
pub const FUNC_DELAYED: &str = "$delayed";

/// `$this` — protected-type self reference.
pub const FUNC_THIS: &str = "$this";

/// `$finish` / `$stop` — simulation control.
pub const FUNC_FINISH: &str = "$finish";
pub const FUNC_STOP: &str = "$stop";

/// `$random` — random value generation.
pub const FUNC_RANDOM: &str = "$random";

/// `$case_range` — case range check (AOT casefold).
pub const FUNC_CASE_RANGE: &str = "$case_range";

/// `$array_new` — array construction.
pub const FUNC_ARRAY_NEW: &str = "$array_new";

/// `$resolve_wand` / `$resolve_wor` / `$resolve_tri` — resolution functions.
pub const FUNC_RESOLVE_WAND: &str = "$resolve_wand";
pub const FUNC_RESOLVE_WOR: &str = "$resolve_wor";
pub const FUNC_RESOLVE_TRI: &str = "$resolve_tri";

/// `$textio_file_open` — file open.
pub const FUNC_TEXTIO_FILE_OPEN: &str = "$textio_file_open";
/// `$textio_file_close` — file close.
pub const FUNC_TEXTIO_FILE_CLOSE: &str = "$textio_file_close";
/// `$textio_read` — read from file.
pub const FUNC_TEXTIO_READ: &str = "$textio_read";
/// `$textio_readline` — read line from file.
pub const FUNC_TEXTIO_READLINE: &str = "$textio_readline";
/// `$textio_write` — write to file.
pub const FUNC_TEXTIO_WRITE: &str = "$textio_write";
/// `$textio_writeline` — write line to file.
pub const FUNC_TEXTIO_WRITELINE: &str = "$textio_writeline";

// ─── `$` namespace prefixes (used with `strip_prefix`/`starts_with`) ───

/// `$mathreal::` — math real function namespace.
pub const NS_MATHREAL: &str = "$mathreal::";
/// `$method::` — protected type method call.
pub const NS_METHOD: &str = "$method::";
/// `$getf::` — protected type field getter.
pub const NS_GETF: &str = "$getf::";
/// `$setf::` — protected type field setter.
pub const NS_SETF: &str = "$setf::";
/// `$randomize::` — randomize method call.
pub const NS_RANDOMIZE: &str = "$randomize::";
/// `$callmethod::` — dynamic method call.
pub const NS_CALLMETHOD: &str = "$callmethod::";
/// `$new::` — object construction.
pub const NS_NEW: &str = "$new::";

/// `$array_` — array method namespace prefix (push_back, pop_front, etc.).
pub const NS_ARRAY: &str = "$array_";

// ─── Intra-crate internal names ───

/// Top module name used for formal proof (BMC) elaboration.
///
/// Used by: `hdlsim/src/commands/prove.rs`, `hdl-sim/src/bmc.rs`.
pub const PROVE_TOP_NAME: &str = "__hdlsim_prove_top";

/// AOT internal syscall for repeat-loop counter load.
///
/// Used by: `hdlsim/src/commands/aot/control.rs`,
/// `hdlsim/src/commands/aot/stmt.rs`.
pub const AOT_REPEAT_LOAD: &str = "__repeat_load";
