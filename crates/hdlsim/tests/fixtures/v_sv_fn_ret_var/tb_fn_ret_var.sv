// Regression fixture v_sv_fn_ret_var: a function's implicit return variable
// is a function-local object — references to the function's own name inside
// its body bind to the return slot, NOT to module-scope signals
// (IEEE 1800-2017 13.4 functions, 13.3 function return value). Calling the
// function at runtime must return the computed value and leave module
// signals untouched.
//
// Questa 2021.4 ground truth (see v_sv_fn_ret_var.rs):
//   FRV BEFORE first=1 second=1
//   FRV RESULT=4
//   FRV AFTER first=1 second=1
//   exit 0.
//
// Current hdlsim output (wrong): the return-variable references bind to
// module signal #0 (the first declared module signal, `first_reg` — the
// binding is positional, not name-based): the call executes
// `first_reg := 0; first_reg := first_reg + 1` four times on the 1-bit reg
// and returns 0.
//   FRV RESULT=0    (and `first_reg` is corrupted by the call)
module fx_frv ();
  reg first_reg = 1;
  reg second_reg = 1;

  function automatic integer count_units(input [7:0] mask);
    count_units = 0;
    for (integer k = 0; k < 4; k = k + 1)
      count_units = count_units + 1;
  endfunction

  initial begin
    $display("FRV BEFORE first=%0d second=%0d", first_reg, second_reg);
    $display("FRV RESULT=%0d", count_units(0));
    $display("FRV AFTER first=%0d second=%0d", first_reg, second_reg);
    $finish;
  end
endmodule

module tb;
  fx_frv u();
  initial #2 $finish;
endmodule
