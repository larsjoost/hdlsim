module loop_for_continue;
  integer i;
  reg [7:0] result;
  reg ok;
  initial begin
    result = 0;
    ok = 1;
    for (i = 0; i < 6; i = i + 1) begin
      #5;
      if (i == 1) continue;
      if (i == 3) continue;
      result = result + 1;
      if (i == 4) break;
    end
    if (i != 4) ok = 0;
    if (result != 3) ok = 0;
    if (ok) $display("PASS loop for continue");
    else $display("FAIL i=%0d result=%0d", i, result);
    $finish;
  end
endmodule
