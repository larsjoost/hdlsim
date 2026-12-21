module loop_repeat_direct;
  integer i;
  reg [7:0] result;
  reg ok;
  initial begin
    i = 0;
    result = 0;
    ok = 1;
    repeat (2) begin
      #5; i = i + 1; continue; result = 100;
    end
    if (i != 2) ok = 0;
    if (result != 0) ok = 0;
    repeat (3) begin
      #5; i = i + 1; break; result = 100;
    end
    if (i != 3) ok = 0;
    if (result != 0) ok = 0;
    if (ok) $display("PASS loop repeat direct");
    else $display("FAIL i=%0d result=%0d", i, result);
    $finish;
  end
endmodule
