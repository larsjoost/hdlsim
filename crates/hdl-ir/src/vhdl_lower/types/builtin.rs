//! Builtin-type registration: the predeclared environment's literal consts,
//! type marks, std.env constants/stubs, and vector type tail. Split out of
//! `types.rs` to keep every function at its standards baseline.

use super::*;

impl<'a> Lower<'a> {
    /// Register the predeclared environment: literal consts, builtin type
    /// marks, std.env constants and assert stubs, and the vector tail.
    pub(in crate::vhdl_lower) fn register_builtin_types(&mut self) {
        self.register_builtin_consts();
        self.register_builtin_scalar_types();
        self.register_builtin_env_stubs();
        self.register_builtin_vector_types();
    }

    /// Boolean/severity literals (passed to vital_*/assert helpers as plain
    /// values), std.textio justification literals, the file_open_kind /
    /// file_open_status / direction literals, and their type marks.
    fn register_builtin_consts(&mut self) {
        Rc::make_mut(&mut self.consts).insert(
            "true".into(),
            Value {
                bits: vec![V1],
                real: false,
            },
        );
        Rc::make_mut(&mut self.consts).insert(
            "false".into(),
            Value {
                bits: vec![V0],
                real: false,
            },
        );
        // severity_level literals (std.standard) — passed to vital_*/assert
        // helper procedures as plain values, e.g. `MsgSeverity => ERROR`.
        Rc::make_mut(&mut self.consts).insert("note".into(), Value::from_u64(32, 0));
        Rc::make_mut(&mut self.consts).insert("warning".into(), Value::from_u64(32, 1));
        Rc::make_mut(&mut self.consts).insert("error".into(), Value::from_u64(32, 2));
        Rc::make_mut(&mut self.consts).insert("failure".into(), Value::from_u64(32, 3));
        // std.textio `justified` literals (the `write(l, v, left, 13)` form).
        Rc::make_mut(&mut self.consts).insert("left".into(), Value::from_u64(32, 0));
        Rc::make_mut(&mut self.consts).insert("right".into(), Value::from_u64(32, 1));
        // std.standard file_open_kind / file_open_status (VHDL-2008).
        for (n, v) in [
            ("read_mode", 0u64),
            ("write_mode", 1),
            ("append_mode", 2),
            ("read_write_mode", 3),
            ("open_ok", 0),
            ("status_error", 1),
            ("name_error", 2),
            ("mode_error", 3),
            ("state_open", 0),
            ("state_closed", 1),
        ] {
            Rc::make_mut(&mut self.consts).insert(n.to_string(), Value::from_u64(32, v));
        }
        // VHDL-2019 range-record direction literals (`direction => descending`
        // in a `T'range'record` aggregate).
        for (n, v) in [("ascending", 0u64), ("descending", 1)] {
            Rc::make_mut(&mut self.consts).insert(n.to_string(), Value::from_u64(32, v));
        }
        self.types.insert("file_open_kind".into(), TypeInfo::Scalar);
        self.types
            .insert("file_open_status".into(), TypeInfo::Scalar);
        self.types.insert("severity_level".into(), TypeInfo::Scalar);
    }

    /// The builtin scalar/vector type marks of std.standard and the
    /// ieee.std_logic_1164 heads, plus the character-literal enum consts.
    fn register_builtin_scalar_types(&mut self) {
        self.types.insert("std_logic".into(), TypeInfo::Scalar);
        // std_ulogic is the enum from ieee.std_logic_1164; hdlsim models it as
        // a 1-bit scalar like std_logic (the `use` clause is not needed).
        self.types.insert("std_ulogic".into(), TypeInfo::Scalar);
        self.types.insert("bit".into(), TypeInfo::Scalar);
        self.types.insert("boolean".into(), TypeInfo::Scalar);
        self.types.insert(
            "std_logic_vector".into(),
            TypeInfo::Vector { signed: false },
        );
        self.types.insert(
            "std_ulogic_vector".into(),
            TypeInfo::Vector { signed: false },
        );
        self.types
            .insert("bit_vector".into(), TypeInfo::Vector { signed: false });
        self.types
            .insert("unsigned".into(), TypeInfo::Vector { signed: false });
        self.types
            .insert("signed".into(), TypeInfo::Vector { signed: true });
        self.types
            .insert("integer".into(), TypeInfo::Integer { signed: true });
        self.types.insert("real".into(), TypeInfo::Real);
        // `natural` and `positive` are subtypes of `integer` (LRM 1076,
        // predefined integer subtypes): same 32-bit two's-complement
        // representation and signed comparisons. Registered unsigned once,
        // which silently skipped negative-operand fixups — e.g. the
        // math_real UNIFORM recurrence produces negative intermediates that
        // its `IF seed < 0` correction must catch, and an unsigned compare
        // read them as ~2^32 so the correction never fired and the seeds
        // leaked negative values. Legal non-negative values compare
        // identically either way.
        self.types
            .insert("natural".into(), TypeInfo::Integer { signed: true });
        self.types
            .insert("positive".into(), TypeInfo::Integer { signed: true });
        self.types.insert("char".into(), TypeInfo::Char);
        self.types.insert("character".into(), TypeInfo::Char);
        self.types
            .insert("string".into(), TypeInfo::Vector { signed: false });
        self.register_char_lits();
    }

    /// std.env (VHDL-2008): resolution_limit and the tool/version constants
    /// as packed strings (MSB-first, 8 bits per char), plus the assert API
    /// stubs so `alias x is std.env.f[...]` resolves.
    fn register_builtin_env_stubs(&mut self) {
        Rc::make_mut(&mut self.consts).insert("resolution_limit".into(), Value::from_u64(64, 1));
        for (n, s) in [
            ("vhdl_version", "2019"),
            ("tool_type", "simulator"),
            ("tool_vendor", "hdlsim"),
            ("tool_name", "hdlsim"),
            ("tool_edition", ""),
            ("tool_version", env!("CARGO_PKG_VERSION")),
        ] {
            let mut bits = Vec::with_capacity(s.len() * 8);
            for b in s.bytes() {
                for i in (0..8).rev() {
                    bits.push(if b >> i & 1 == 1 { V1 } else { V0 });
                }
            }
            Rc::make_mut(&mut self.consts).insert(n.to_string(), Value { bits, real: false });
        }
        for (n, ret) in [
            ("to_string", 32usize),
            ("isvhdlassertfailed", 1usize),
            ("getvhdlassertcount", 32),
            ("clearvhdlassert", 1),
            ("setvhdlassertenable", 1),
            ("getvhdlassertenable", 1),
            ("setvhdlassertformat", 1),
            ("getvhdlassertformat", 32),
            ("setvhdlreadseverity", 1),
            ("getvhdlreadseverity", 32),
        ] {
            self.register_func(FuncIr {
                name: n.to_string(),
                ret_width: ret,
                args: Vec::new(),
                defaults: Vec::new(),
                modes: Vec::new(),
                locals: Vec::new(),
                dyn_locals: Vec::new(),
                body: Stmt::Null,
                hidden: Vec::new(),
            });
        }
    }

    /// Predeclared vector type tail: std.standard delay_length and the
    /// VHDL-2019 `*_vector` types; std.textio's `line`/`text` (see
    /// resolve_type for their special sizing) and `time`.
    fn register_builtin_vector_types(&mut self) {
        self.types
            .insert("delay_length".into(), TypeInfo::Integer { signed: false });
        self.types
            .insert("integer_vector".into(), TypeInfo::Vector { signed: false });
        self.types
            .insert("real_vector".into(), TypeInfo::Vector { signed: false });
        self.types
            .insert("time_vector".into(), TypeInfo::Vector { signed: false });
        self.types
            .insert("boolean_vector".into(), TypeInfo::Vector { signed: false });
        // ieee.std_logic_1164 (VHDL-2019) unresolved vector types.
        self.types.insert(
            "unresolved_unsigned".into(),
            TypeInfo::Vector { signed: false },
        );
        self.types.insert(
            "unresolved_signed".into(),
            TypeInfo::Vector { signed: true },
        );
        // std.textio: `line` is a string buffer (simulated as a wide vector,
        // see resolve_type); `text` is a file object (its name is bound to the
        // file path by lower_file_decl, not a signal).
        self.types
            .insert("line".into(), TypeInfo::Vector { signed: false });
        self.types
            .insert("text".into(), TypeInfo::Vector { signed: false });
        self.types
            .insert("time".into(), TypeInfo::Integer { signed: false });
    }
}
