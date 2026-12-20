// Regression fixture v_sv_const_fn_call: a constant function call in a
// localparam initializer folds at elaboration (IEEE 1800-2017 13.4.3
// constant function calls; 6.20.2 localparam) and the generate-if on the
// result selects the branch the folded value demands (1800-2017 27.5).
//
// Questa 2021.4 ground truth (see v_sv_const_fn_call.rs):
//   CFC BRANCH=two UNITS=2
//   exit 0.
//
// Current hdlsim output (wrong): the constant call folds to X — the
// localparam is X, the generate-if `UNITS == 2` is false, and the ELSE
// branch elaborates:
//   CFC BRANCH=other UNITS=xxxxxxxx
module fx_cfc ();
  function automatic integer count_units(input [7:0] mask);
    count_units = 0;
    for (integer k = 0; k < 8; k = k + 1)
      if (mask[k]) count_units = count_units + 1;
  endfunction

  localparam integer UNITS = count_units(8'b1010);  // = 2

  generate
    if (UNITS == 2) begin : g_two
      initial $display("CFC BRANCH=two UNITS=%0d", UNITS);
    end else begin : g_other
      initial $display("CFC BRANCH=other UNITS=%0d", UNITS);
    end
  endgenerate
endmodule

module tb;
  fx_cfc u();
  initial #1 $finish;
endmodule
