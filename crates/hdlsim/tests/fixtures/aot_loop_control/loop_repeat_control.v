module loop_repeat_control;
  integer i;
  reg [7:0] result;
  reg ok;
  initial begin
    i = 0;
    result = 0;
    ok = 1;
    repeat (5) begin
      #5; i = i + 1;
      if (i == 2) continue;
      result = result + 1;
      if (i == 4) break;
    end
    if (i != 4) ok = 0;
    if (result != 3) ok = 0;
    if (ok) $display("PASS loop repeat control");
    else $display("FAIL i=%0d result=%0d", i, result);
    $finish;
  end
endmodule
