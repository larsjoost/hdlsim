module loop_for_direct;
  integer i;
  reg [7:0] result;
  reg ok;
  initial begin
    result = 0;
    ok = 1;
    for (i = 0; i < 2; i = i + 1) begin
      #5; continue; result = 100;
    end
    if (i != 2) ok = 0;
    if (result != 0) ok = 0;
    for (i = 0; i < 3; i = i + 1) begin
      #5; break; result = 100;
    end
    if (i != 0) ok = 0;
    if (result != 0) ok = 0;
    if (ok) $display("PASS loop for direct");
    else $display("FAIL i=%0d result=%0d", i, result);
    $finish;
  end
endmodule
