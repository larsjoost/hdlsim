// wait (IEEE 1800 9.4.4): wait(expr) blocks until expr is true.
module tb_wait;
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
