module for_nested_delay;
  integer i;
  integer j;
  reg [7:0] result;
  initial begin
    result = 0;
    for (i = 0; i < 2; i = i + 1) begin
      for (j = 0; j < 2; j = j + 1) begin
        #5; result = result + 1;
      end
    end
    if (result == 4) $display("PASS for nested delay");
    else $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
