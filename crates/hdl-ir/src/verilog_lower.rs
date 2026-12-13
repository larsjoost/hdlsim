//! Verilog lowering: CST (from `hdl-syntax`) → module IR (`crate::ir`) —
//! deterministic and total; constants use [`const_eval`]; generate-for unrolls
//! at lowering time; function bodies lower in "slot space".

use crate::ir::*;
use crate::value::Value;
use hdl_syntax::cst::SyntaxNode;
use hdl_syntax::diagnostic::{Diagnostic, Severity};
use hdl_syntax::kinds::SyntaxKind;
use hdl_syntax::source::{FileId, SourceDb, Span};
use literals::pack_str;
use pred::{is_expr_node, is_module_item, is_stmt_node};
use std::collections::{HashMap, HashSet};
use types::{type_kw_signed, type_kw_width};

mod ce_call;
mod ce_func;
mod ce_proc;
mod class;
mod const_eval;
mod decl;
mod expr;
mod expr_ext;
mod expr_name;
mod funcs;
mod gate;
mod generate;
mod inst;
mod items;
mod items_decl_init;
mod literals;
mod module;
mod netres;
mod pattern;
mod pred;
mod proc;
mod stmt;
mod stmt_assign;
mod stmt_loop;
mod stream;
mod types;
mod udp;

pub(crate) use ce_func::{ce_stmt, CeFlow};
pub(crate) use const_eval::{ce_impl, CE_DEPTH, CE_MAX_DEPTH};
pub use const_eval::{const_eval, const_eval_f, const_eval_f_with_pkgs};
pub use literals::parse_int_literal;
pub use stream::stream_reverse;

/// Lower one parsed file into modules plus diagnostics, with the LRM default
/// time unit of 1 ns.
pub fn lower_file(
    file: FileId,
    root: &SyntaxNode,
    db: &SourceDb,
    diags: &mut Vec<Diagnostic>,
) -> Vec<ModuleIr> {
    lower_file_with_time(file, root, db, diags, 1_000_000, 1_000_000) // 1 ns in fs
}

/// Cross-file Verilog library state: packages and their `pkg::`-qualified
/// constants/functions, shared by all files compiled into the same library so
/// `cc_pkg::idx_width(...)` in one file resolves against `cc_pkg.sv`.
#[derive(Default)]
pub struct VerilogScope {
    pub packages: HashMap<String, ModuleIr>,
    pub gconsts: HashMap<String, Value>,
    pub funcs_all: HashMap<String, Vec<FuncIr>>,
    /// `pkg::Type` typedefs of previously compiled files, so a later file's
    /// `import pkg::*;` can resolve imported struct/enum types (field selects).
    pub types: HashMap<String, TypeDef>,
}

/// Lower one parsed file, with `time_unit_fs` taken from the file's
/// `` `timescale `` directive (femtoseconds per time unit).
pub fn lower_file_with_time(
    file: FileId,
    root: &SyntaxNode,
    db: &SourceDb,
    diags: &mut Vec<Diagnostic>,
    time_unit_fs: u64,
    time_precision_fs: u64,
) -> Vec<ModuleIr> {
    lower_file_with_time_scoped(
        file,
        root,
        db,
        diags,
        time_unit_fs,
        time_precision_fs,
        &mut VerilogScope::default(),
    )
}

/// Build the file lowerer, seeding it from the cross-file scope
/// (packages, qualified constants/functions, typedefs).
fn lowerer_from_scope<'a>(
    db: &'a SourceDb,
    diags: &'a mut Vec<Diagnostic>,
    time_unit_fs: u64,
    time_precision_fs: u64,
    scope: &VerilogScope,
) -> Lower<'a> {
    Lower {
        db,
        diags,
        time_unit_fs,
        time_precision_fs,
        names: HashMap::new(),
        sig_types: HashMap::new(),
        sig_signed: HashMap::new(),
        types: scope.types.clone(),
        gconsts: scope.gconsts.clone(),
        packages: scope.packages.clone(),
        funcs_all: scope.funcs_all.clone(),
        extra_signals: Vec::new(),
        sig_is_mem: HashSet::new(),
        extra_base: 0,
        in_function: false,
        classes: HashMap::new(),
        class_mems: HashMap::new(),
        cur_class: None,
        inst_conns: HashMap::new(),
        netres: netres::NetState::default(),
        udps: HashMap::new(),
        interfaces: HashMap::new(),
        port_ifaces: HashMap::new(),
        iface_insts: HashMap::new(),
        sig_dims: HashMap::new(),
        gen_path: Vec::new(),
    }
}

/// Bare-name aliases for package functions, so calls inside package
/// function bodies (`cnt_width` calling `idx_width`) const-evaluate.
fn register_pkg_aliases(lx: &mut Lower) {
    let pkg_funcs: Vec<(String, FuncIr)> = lx
        .funcs_all
        .iter()
        .filter(|(k, _)| k.contains("::"))
        .flat_map(|(k, v)| {
            let bare = hdl_syntax::expect_invariant!(
                k.rsplit("::").next(),
                "rsplit always yields at least one item"
            )
            .to_string();
            v.iter().map(move |f| (bare.clone(), f.clone()))
        })
        .collect();
    for (k, v) in pkg_funcs {
        let cands = lx.funcs_all.entry(k).or_default();
        if !cands.iter().any(|c| c.name == v.name && c.args == v.args) {
            cands.push(v);
        }
    }
}

/// Write back only qualified names (`pkg::x`, `module::param`) so a plain
/// localparam of one file cannot leak into another file's scope.
fn write_back_scope(lx: &mut Lower, scope: &mut VerilogScope) {
    scope.packages.extend(lx.packages.drain());
    for (k, v) in lx.gconsts.drain() {
        if k.contains("::") {
            scope.gconsts.insert(k, v);
        }
    }
    for (k, v) in lx.funcs_all.drain() {
        if k.contains("::") {
            scope.funcs_all.insert(k, v);
        }
    }
    for (k, v) in lx.types.drain() {
        if k.contains("::") {
            scope.types.insert(k, v);
        }
    }
}

/// Like [`lower_file_with_time`], but seeds the lowerer from `scope` (packages
/// and qualified constants/functions of previously compiled files) and writes
/// back the `pkg::`-qualified entries discovered in this file.
pub fn lower_file_with_time_scoped(
    file: FileId,
    root: &SyntaxNode,
    db: &SourceDb,
    diags: &mut Vec<Diagnostic>,
    time_unit_fs: u64,
    time_precision_fs: u64,
    scope: &mut VerilogScope,
) -> Vec<ModuleIr> {
    let _ = file; // spans on nodes already carry the file id
    let mut lx = lowerer_from_scope(db, diags, time_unit_fs, time_precision_fs, scope);
    // Classes first (modules may reference them), then packages, then modules.
    // UDPs register here too: a module later in the file may instantiate one.
    let children = real_children(root);
    for child in &children {
        match child.kind() {
            SyntaxKind::Class => lx.lower_class(child),
            SyntaxKind::Udp => lx.lower_udp_decl(child, &HashMap::new()),
            _ => {}
        }
    }
    let mut modules = Vec::new();
    // Packages first (in file order): their params (`pkg::NAME` in gconsts)
    // and functions (`pkg::fn` in funcs_all) must be visible when modules
    // that appear earlier in the file reference them (e.g. `cc_pkg::idx_width`).
    for child in &children {
        if child.kind() == SyntaxKind::Package {
            let pkg = lx.lower_module(child);
            for f in &pkg.functions {
                lx.funcs_all
                    .entry(format!("{}::{}", pkg.name, f.name).to_ascii_lowercase())
                    .or_default()
                    .push(f.clone());
            }
            lx.packages.insert(pkg.name.clone(), pkg);
        }
    }
    register_pkg_aliases(&mut lx);
    // Interfaces before modules: interface-typed ports and instances in any
    // module resolve against the lowered templates.
    lx.register_interface_templates(&children);
    for child in children {
        if child.kind() == SyntaxKind::Module {
            let m = lx.lower_module(&child);
            for f in &m.functions {
                lx.funcs_all
                    .entry(f.name.to_ascii_lowercase())
                    .or_default()
                    .push(f.clone());
            }
            modules.push(m);
        }
    }
    write_back_scope(&mut lx, scope);
    modules
}

pub(crate) fn real_children(n: &SyntaxNode) -> Vec<SyntaxNode> {
    n.children()
        .filter(|c| !matches!(c.kind(), SyntaxKind::Whitespace | SyntaxKind::Comment))
        .collect()
}

struct Lower<'a> {
    db: &'a SourceDb,
    diags: &'a mut Vec<Diagnostic>,
    time_unit_fs: u64,
    /// Timescale precision in fs (`1ns/1ps` → 1000): `%t` scales to this.
    time_precision_fs: u64,
    /// Current scope's name → signal id map (module signals, or function slots).
    names: HashMap<String, SigId>,
    /// Signal id → typedef name (struct field selects), current module.
    sig_types: HashMap<SigId, String>,
    /// Signal id → declared signedness (signed keyword/typedef), used by the
    /// binary-op signedness rule (IEEE 1800 §11.8.1). Kept out of
    /// `SignalIr::signed`: the runtime's either-signed rule is VHDL's; Verilog
    /// marks signed ops at lowering time instead.
    sig_signed: HashMap<SigId, bool>,
    /// User typedefs: name → type info (`pkg::name` entries included).
    types: HashMap<String, TypeDef>,
    /// Global constants: enum labels, package params (`pkg::NAME`), imported names.
    gconsts: HashMap<String, Value>,
    /// Lowered SV packages by name.
    packages: HashMap<String, ModuleIr>,
    /// All lowered functions (`pkg::name` keyed) for const-evaluating calls.
    funcs_all: HashMap<String, Vec<FuncIr>>,
    /// Signals allocated during statement lowering (e.g. foreach index vars).
    extra_signals: Vec<SignalIr>,
    /// module.signals.len() after the pre-pass — the id base of `extra_signals`.
    extra_base: usize,
    /// Signal ids that are memories/arrays.
    sig_is_mem: HashSet<SigId>,
    /// Inside a function body: `return e;` assigns to slot 0 (function name).
    in_function: bool,
    /// Lowered SV classes by name.
    classes: HashMap<String, ClassInfo>,
    /// Per-module: class name → object-memory signal (one word per object).
    class_mems: HashMap<String, SigId>,
    /// Class whose method body is being lowered (for `this`/bare fields).
    cur_class: Option<String>,
    /// Instance name → port connections, for hierarchical reads `inst.port`.
    inst_conns: HashMap<String, Vec<Conn>>,
    /// Gate/resolved-net state of the current module (see `gate.rs`).
    netres: netres::NetState,
    /// File-scope UDP definitions: name → parsed `primitive` table (udp.rs).
    udps: HashMap<String, udp::UdpDef>,
    /// Lowered SV `interface` templates: name → member signals/params/fns.
    interfaces: HashMap<String, ModuleIr>,
    /// Module name → port name → interface name, for interface-typed ports.
    port_ifaces: HashMap<String, HashMap<String, String>>,
    /// Current module's interface instances: instance name → interface name.
    iface_insts: HashMap<String, String>,
    /// Per-module: signal id → declared unpacked dims (foreach multi-index).
    sig_dims: HashMap<SigId, Vec<(i64, i64)>>,
    /// Generate blocks being unrolled, innermost last (`label[index]`).
    gen_path: Vec<String>,
}

/// A user-defined type (typedef, enum, struct, class).
#[derive(Clone, Debug)]
pub struct TypeDef {
    width: usize,
    signed: bool,
    real: bool,
    kind: TypeKind,
}

#[derive(Clone, Debug)]
pub enum TypeKind {
    Plain,
    /// Enum labels in declaration order (label → value).
    #[allow(dead_code)]
    Enum(Vec<(String, u64)>),
    /// Packed struct fields in declaration order: (name, width, lsb offset).
    Struct(Vec<(String, usize, usize)>),
    /// Class type: instances are 64-bit handles; the class name keys `classes`.
    Class(String),
}

/// A lowered SV class: fields (incl. inherited, parent-first) with bit
/// offsets in the per-class object word, methods, and raw constraint text.
#[derive(Clone, Debug)]
struct ClassInfo {
    name: String,
    fields: Vec<(String, usize, usize, bool)>, // name, width, lsb, rand
    width: usize,
    methods: Vec<FuncIr>,
    constraint_text: String,
}

/// Parse a Verilog integer literal (`42`, `8'hFF`, `'b1010`, `4'd3`) into a
/// Value with per-bit X/Z for x/z/? digits. Returns None for non-integers.
impl<'a> Lower<'a> {
    /// Const-evaluate with the global function table (package functions) so
    /// param defaults like `cc_pkg::idx_width(Depth)` resolve.
    fn ce(&self, e: &Expr, env: &HashMap<String, Value>) -> Option<Value> {
        const_eval_f(e, env, &self.funcs_all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hdl_syntax::source::SourceDb;
    use hdl_syntax::verilog::parser::parse_file;

    fn lower_src(src: &str) -> (Vec<ModuleIr>, SourceDb, Vec<Diagnostic>) {
        let mut db = SourceDb::new();
        let id = db.add_file("t.v", src).unwrap();
        let parsed = parse_file(id, db.file(id));
        let mut diags = parsed.diags;
        let modules = lower_file(id, &parsed.root, &db, &mut diags);
        (modules, db, diags)
    }

    #[test]
    fn two_modules_in_one_file_do_not_share_names() {
        // Regression: the per-module name map used to leak from the first
        // module into the second, so a same-named decl in module 2 was
        // skipped and later references failed with "unknown identifier".
        let src = "module a (input wire x); endmodule\n\
                   module b;\n    reg x;\n    initial begin x = 1'b0; end\nendmodule\n";
        let (modules, _db, diags) = lower_src(src);
        assert!(
            diags
                .iter()
                .all(|d| d.severity != hdl_syntax::diagnostic::Severity::Error),
            "{:?}",
            diags
        );
        assert_eq!(modules.len(), 2);
        let b = &modules[1];
        assert_eq!(b.name, "b");
        assert!(b.signals.iter().any(|s| s.name == "x"), "{:?}", b.signals);
    }

    #[test]
    fn lowers_sva_lite_assert_property_and_immediate_assert() {
        let src = "module m (input wire clk, input wire a, output reg b);\n\
                   always @(posedge clk) b <= a;\n\
                   assert property (@(posedge clk) a |-> b);\n\
                   assert property (@(posedge clk) a |=> b);\n\
                   initial begin assert (a == 1'b0); end\n\
                   endmodule\n";
        let (modules, _db, diags) = lower_src(src);
        assert!(
            diags
                .iter()
                .all(|d| d.severity != hdl_syntax::diagnostic::Severity::Error),
            "{:?}",
            diags
        );
        let m = &modules[0];
        // two clocked properties + one always + one initial
        assert_eq!(
            m.processes.len(),
            4,
            "{:?}",
            m.processes.iter().map(|p| &p.origin).collect::<Vec<_>>()
        );
        let origins: Vec<&str> = m.processes.iter().map(|p| p.origin.as_str()).collect();
        assert!(
            origins
                .iter()
                .filter(|o| o.starts_with("assert property"))
                .count()
                == 2,
            "{:?}",
            origins
        );
        // the immediate assert lowered to a sva_assert syscall
        let init = m.processes.iter().find(|p| p.origin == "initial").unwrap();
        let s = format!("{:?}", init.body);
        assert!(s.contains("sva_assert"), "{}", s);
    }

    #[test]
    fn lowers_counter_module() {
        let src = r#"module counter(input clk, input rst, output reg [7:0] q);
always @(posedge clk) begin
  if (rst) q <= 8'h00;
  else q <= q + 1;
end
endmodule
"#;
        let (modules, _db, diags) = lower_src(src);
        let errs: Vec<_> = diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        assert!(
            errs.is_empty(),
            "{:?}",
            errs.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        let m = &modules[0];
        assert_eq!(m.name, "counter");
        assert_eq!(m.ports.len(), 3);
        assert_eq!(m.processes.len(), 1);
        let p = &m.processes[0];
        assert!(matches!(p.sens, Sens::List(ref e) if e.len() == 1 && e[0].kind == EdgeKind::Pos));
        // q is 8 bits
        let q = m.signals.iter().find(|s| s.name == "q").unwrap();
        assert_eq!(q.width, 8);
    }

    #[test]
    fn lowers_assign_and_params() {
        let src = "module m #(parameter W = 8) (input [W-1:0] a, output [W-1:0] y);\nassign y = a;\nendmodule\n";
        let (modules, _db, diags) = lower_src(src);
        assert!(
            !diags.iter().any(|d| d.severity == Severity::Error),
            "{:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        let m = &modules[0];
        assert_eq!(m.assigns.len(), 1);
        assert_eq!(m.params.len(), 1);
        let a = m.signals.iter().find(|s| s.name == "a").unwrap();
        assert_eq!(a.width, 8);
    }

    #[test]
    fn lowers_common_cells_constructs() {
        // The constructs used by pulp-platform/common_cells: package functions
        // called as `pkg::fn(...)` in param defaults, gen-block localparams,
        // multi-dim ranges with `**`, struct patterns with field labels,
        // `parameter type`, for-loop inline declarations, gen-for compound steps.
        let src = "package cc_pkg;\n\
                   \x20 function automatic int unsigned idx_width(input int unsigned num_idx);\n\
                   \x20   if (num_idx > 32'd1) begin return unsigned'($clog2(num_idx)); end\n\
                   \x20   return 32'd1;\n\
                   \x20 endfunction\n\
                   \x20 function automatic int unsigned cnt_width(input int unsigned max_cnt);\n\
                   \x20   return idx_width(max_cnt + 1);\n\
                   \x20 endfunction\n\
                   \x20 localparam int unsigned LZC = 1;\n\
                   endpackage\n\
                   module m #(parameter int unsigned Depth = 8, parameter type rule_t = logic [7:0])\n\
                   \x20 (input logic clk, output logic [7:0] y);\n\
                   \x20 localparam int unsigned W = cc_pkg::idx_width(Depth);\n\
                   \x20 localparam int unsigned U = cc_pkg::cnt_width(Depth);\n\
                   \x20 if (Depth > 1) begin : g\n\
                   \x20   localparam int unsigned Lvls = unsigned'($clog2(Depth)) + 1;\n\
                   \x20   logic [Lvls-1:0][2**Lvls-2:0] sum;\n\
                   \x20 end\n\
                   \x20 logic [W-1:0] ptr;\n\
                   \x20 logic [cc_pkg::LZC-1:0] x;\n\
                   \x20 typedef struct packed { int unsigned a; int unsigned b; } seed_t;\n\
                   \x20 localparam seed_t [1:0] seeds = '{'{a: 32'd1, b: 32'd2}, '{a: 32'd3, b: 32'd4}};\n\
                   \x20 always_comb begin\n\
                   \x20   ptr = 0;\n\
                   \x20   for (int i = 0; i < W; i++) begin\n\
                   \x20     ptr += x[i];\n\
                   \x20   end\n\
                   \x20 end\n\
                   \x20 for (genvar j = 0; j < U; j += 2) begin : gj\n\
                   \x20   assign y[j] = 1'b0;\n\
                   \x20 end\n\
                   endmodule\n";
        let (modules, _db, diags) = lower_src(src);
        assert!(
            !diags.iter().any(|d| d.severity == Severity::Error),
            "{:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        let m = &modules[0];
        let ptr = m.signals.iter().find(|s| s.name == "ptr").unwrap();
        // W = idx_width(8) = $clog2(8) = 4 with the bits-needed formula.
        assert_eq!(ptr.width, 4);
    }

    #[test]
    fn inside_operator_lowers_to_comparison_chain() {
        let src = "module m(input [2:0] x, output y); assign y = x inside {[3'b000:3'b010], 3'b111}; endmodule\n";
        let (_m, _db, diags) = lower_src(src);
        let errs: Vec<_> = diags
            .iter()
            .filter(|d| d.severity == hdl_syntax::diagnostic::Severity::Error)
            .collect();
        assert!(errs.is_empty(), "{:?}", errs);
    }

    #[test]
    fn const_eval_of_recursive_function_aborts_instead_of_overflowing() {
        // A self-recursive function is not constant; const-eval must give up
        // (depth guard) rather than recurse until the stack overflows.
        let src = "module m;\nfunction automatic integer f(input integer x);\n  f = f(x) + 1;\nendfunction\nlocalparam integer P = f(1);\nendmodule\n";
        let (_m, _db, _diags) = lower_src(src); // returns at all = pass
    }

    #[test]
    fn const_eval_function_loop_consumes_break_and_keeps_prior_value() {
        // `break` inside a const-evaluated loop ends the loop; the value
        // accumulated before the break is the function result. Used to
        // abort the whole function (X-poisoning the localparam).
        let src = "package ce_pkg;\n\
                   function automatic integer sum_until(input integer limit);\n\
                     integer i;\n\
                     begin\n\
                       sum_until = 0;\n\
                       for (i = 0; i < limit; i = i + 1) begin\n\
                         if (i == 3) break;\n\
                         sum_until = sum_until + 1;\n\
                       end\n\
                     end\n\
                   endfunction\n\
                   endpackage\n\
                   module m;\n\
                   localparam integer P = ce_pkg::sum_until(10);\n\
                   endmodule\n";
        let (modules, _db, diags) = lower_src(src);
        assert!(
            !diags.iter().any(|d| d.severity == Severity::Error),
            "{:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        let p = modules[0]
            .params
            .iter()
            .find(|p| p.name == "P")
            .expect("localparam P lowered");
        assert_eq!(p.default.to_u64(), Some(3), "{:?}", p.default);
    }

    #[test]
    fn const_eval_function_loop_consumes_continue_and_runs_step() {
        // `continue` inside a const-evaluated loop skips to the step, so the
        // loop still advances. Used to abort the whole function.
        let src = "package ce_pkg;\n\
                   function automatic integer count_odd(input integer limit);\n\
                     integer i;\n\
                     begin\n\
                       count_odd = 0;\n\
                       for (i = 0; i < limit; i = i + 1) begin\n\
                         if (i % 2 == 0) continue;\n\
                         count_odd = count_odd + 1;\n\
                       end\n\
                     end\n\
                   endfunction\n\
                   endpackage\n\
                   module m;\n\
                   localparam integer P = ce_pkg::count_odd(10);\n\
                   endmodule\n";
        let (modules, _db, diags) = lower_src(src);
        assert!(
            !diags.iter().any(|d| d.severity == Severity::Error),
            "{:?}",
            diags.iter().map(|d| &d.message).collect::<Vec<_>>()
        );
        let p = modules[0]
            .params
            .iter()
            .find(|p| p.name == "P")
            .expect("localparam P lowered");
        assert_eq!(p.default.to_u64(), Some(5), "{:?}", p.default);
    }
}
