// Bug-spec fixture v_sv_sva_bool: top-level boolean operators (`&&`, `||`)
// in concurrent-assert properties — as the ANTECEDENT of `|->` and as the
// CONSEQUENT boolean layer (IEEE 1800-2017 16.7: property_expr and
// sequence_expr both reduce to bool_expr chains, so a property may hold a
// boolean conjunction/disjunction at its top level on either side of an
// implication). Every property HOLDS in this scenario; the run must complete
// with no assertion failures. Ground truth (Questa 2021.4, see
// v_sv_sva_bool.rs): R1 x=0a y=03, R2 x=0f y=11, DONE, exit 0, no assertion
// failures.
module tb_sva_bool;

  reg       clk = 1'b0;
  reg       a   = 1'b0;
  reg       b   = 1'b0;
  reg       c   = 1'b1;
  reg [7:0] x   = 8'h0a;
  reg [7:0] y   = 8'h03;
  reg [1:0] w1  = 2'b00;
  reg [1:0] w2  = 2'b00;

  always #5 clk = ~clk;

  // Top-level boolean conjunction as the antecedent of |->.
  assert property (@(posedge clk) a && b |-> c)
    else $error("a and b high while c low");

  // Top-level boolean layer in the consequent.
  assert property (@(posedge clk) a |-> c && b)
    else $error("a high without c and b");

  assert property (@(posedge clk) a |-> c || b)
    else $error("a high with c and b both low");

  // Plain boolean conjunction without an implication.
  assert property (@(posedge clk) !(a && b && !c))
    else $error("a and b high while c low (no implication)");

  // The combined vendor shape: conjunction antecedent, parenthesized
  // conjunction with a reduction-or in the consequent.
  assert property (@(posedge clk) a && b |-> !((x == y) && |(w1 & w2)))
    else $error("collision: same address written through both ports");

  initial begin
    #8  begin a = 1'b1; b = 1'b1; w1 = 2'b11; w2 = 2'b11; end
    #10 begin a = 1'b0; b = 1'b0; w1 = 2'b00; w2 = 2'b00; end
    #2  $display("R1 x=%h y=%h", x, y);
    #8  begin a = 1'b1; b = 1'b1; x = 8'h0f; y = 8'h11; end
    #10 $display("R2 x=%h y=%h", x, y);
    #1  $display("DONE");
    $finish;
  end

endmodule
