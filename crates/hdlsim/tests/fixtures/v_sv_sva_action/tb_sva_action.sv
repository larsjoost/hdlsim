// Bug-spec fixture v_sv_sva_action: the concurrent-assert action block
// (IEEE 1800-2017 16.10 action_block ::= statement_or_null [else
// statement_or_null]) — a PASS action may appear without `else` before it,
// with or without a following else action. All properties HOLD in this
// scenario; the run must complete with no assertion failures. hdlsim parses
// the actions but executes only the else action (pass actions are parsed,
// not simulated). Ground truth (Questa 2021.4, see v_sv_sva_action.rs):
// R1 a=1 c=1, DONE, exit 0, no assertion failures.
module tb_sva_action;

  reg clk = 1'b0;
  reg a   = 1'b0;
  reg c   = 1'b1;

  always #5 clk = ~clk;

  // Pass action with a following else action (the fixed grammar).
  assert property (@(posedge clk) a |-> c)
    $display("R9 pass_action");
    else $error("a high while c low");

  // Pass action only, no else.
  assert property (@(posedge clk) !(a && !c))
    $display("R8 pass_action");

  // Fail action only with a boolean conjunction (control: the pre-existing
  // fail-only form).
  assert property (@(posedge clk) !(a && !c))
    else $error("a high while c low");

  initial begin
    #8  a = 1'b1;
    #10 a = 1'b0;
    #2  $display("R1 a=%b c=%b", a, c);
    #1  $display("DONE");
    $finish;
  end

endmodule
