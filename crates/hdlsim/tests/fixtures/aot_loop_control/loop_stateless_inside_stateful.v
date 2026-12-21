module loop_stateless_inside_stateful;
  integer i;
  reg [7:0] result;
  initial begin
    result = 0;
    for (i = 0; i < 4; i = i + 1) begin
      if (i == 1) continue;
      result = result + 1;
      if (i == 2) break;
    end
    #5;
    if (result == 2) $display("PASS loop stateless inside stateful");
    else $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
