// Regression fixture v_sv_always_comb_selfread: an always_comb whose body
// reads a variable the same process writes (the classic gray-to-binary
// converter) evaluates once per change of its NON-self-written reads; the
// self-written variable is excluded from the implicit sensitivity list
// (IEEE 1800-2017 9.2.2.2.1) and must not re-trigger the process.
//
// Questa 2021.4 ground truth (see v_sv_always_comb_selfread.rs):
//   CMB t=1 bin=0 gray=0
//   CMB t=3 bin=1 gray=1
//   CMB t=5 bin=2 gray=2
//   exit 0, "Errors: 0, Warnings: 0".
//
// hdlsim before the fix: always_comb lowered to an empty sensitivity list
// ("run once and loop on the body"), so the waitless self-reading body
// exceeded the 100M interpreter-step limit at t=0.

module fx_cmb (input wire clk_i);
  reg [2:0] gray = 3'd0;
  reg [2:0] bin;

  always @(posedge clk_i) gray <= gray + 3'd1;

  always_comb begin
    bin[2] = gray[2];
    for (int j = 1; j >= 0; j = j - 1)
      bin[j] = bin[j + 1] ^ gray[j];
  end

  // Sample after the delta settles (posedges at t=1/3/5, NBA update then
  // the comb re-evaluation) — not inside a @(gray) process, whose order
  // against the comb is unspecified.
  initial #2 $display("CMB t2 bin=%0d gray=%0d", bin, gray);
  initial #4 $display("CMB t4 bin=%0d gray=%0d", bin, gray);
  initial #6 $display("CMB t6 bin=%0d gray=%0d", bin, gray);
endmodule

module tb;
  reg clk_i = 0;
  fx_cmb u(.clk_i(clk_i));
  always #1 clk_i = ~clk_i;
  initial #7 $finish;
endmodule
