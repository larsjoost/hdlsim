// Regression fixture v_sv_enum_var_width: a variable declared with an
// inline `enum` type has the enum's declared width — the base range's,
// 32 when no base is given (IEEE 1800-2017 6.19: the enum's values are of
// the base type; the variable holds that type). A 3-state FSM whose values
// are only distinguishable in >=3 bits (0 -> 7 -> 1 -> 0) distinguishes a
// 3-bit variable from a 1-bit truncation.
//
// Questa 2021.4 ground truth (see v_sv_enum_var_width.rs):
//   EW s2=7, EW s4=1, EW s6=0, exit 0, "Errors: 0, Warnings: 0".
//
// Current hdlsim output: the enum-typed variable registers 1 bit wide, so
// the case never matches its 3-bit labels and the FSM wraps: EW s2=1,
// EW s4=0, EW s6=1.

module fx_ew (input wire clk_i);
  enum logic [2:0] {EW_IDLE = 3'b000, EW_ONE = 3'b001, EW_SEVEN = 3'b111} state = EW_IDLE;

  always @(posedge clk_i) begin
    case (state)
      EW_IDLE:  state <= EW_SEVEN;
      EW_SEVEN: state <= EW_ONE;
      default:  state <= EW_IDLE;
    endcase
  end

  initial #2 $display("EW s2=%0d", state);
  initial #4 $display("EW s4=%0d", state);
  initial #6 $display("EW s6=%0d", state);
endmodule

module tb;
  reg clk_i = 0;
  fx_ew u(.clk_i(clk_i));
  always #1 clk_i = ~clk_i;
  initial #8 $finish;
endmodule
