// Regression fixture v_sv_param_override: SV module parameter overrides
// must be honored — named `#(.DEPTH(7))` and positional `#(9)` alike
// (IEEE 1800-2017 23.10.2 parameter value assignment; 23.10.1 #() syntax).
// The child's initial prints its elaborated DEPTH.
//
// Questa 2021.4 ground truth (see v_sv_param_override.rs):
//   POV tb.u_named DEPTH=7
//   POV tb.u_pos DEPTH=9
//   exit 0.
//
// Current hdlsim output (wrong): BOTH print the declared default 512 —
// named and positional overrides are silently dropped and the module
// elaborates on its declared defaults. This is the confirmed root cause of
// the xpm_memory_base all-devices spin: the vendor module ran entirely on
// its declared defaults (e.g. it saw MEMORY_SIZE=2048 where the design
// passed 64).
module fx_pov #(
  parameter integer DEPTH = 512
)();
  initial $display("POV %m DEPTH=%0d", DEPTH);
endmodule

module tb;
  fx_pov #(.DEPTH(7)) u_named();
  fx_pov #(9) u_pos();
  initial #1 $finish;
endmodule
