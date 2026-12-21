module for_stateless_control;
  integer i;
  reg [7:0] result;
  initial begin
    result = 0;
    for (i = 0; i < 4; i = i + 1) begin
      if (i == 1) continue;
      result = result + 1;
      if (i == 2) break;
    end
    if (result == 2) $display("PASS for stateless control");
    else $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
