// Bug-spec fixture 27: wait(expr) (IEEE 1800 9.4.4).
//
// Rule: wait(expr) blocks the process until expr evaluates true. Here en
// rises at 6ns, so the waiting initial block must release, print W1=1, and
// finish the simulation.
//
// Reference simulator output:
//   W1=1
//
// Current hdlsim output:
//   (no output — the wait never releases and the run hits its time bound)

module tb_wait_expr;
  reg en = 0;
  reg done = 0;
  initial begin : main
    #3;
    wait (en == 1);
    $display("W1=1");
    done = 1;
    $finish;
  end
  initial begin
    #6 en = 1;
  end
endmodule
