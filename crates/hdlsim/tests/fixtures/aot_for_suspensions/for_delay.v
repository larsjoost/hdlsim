module for_delay;
  integer i;
  reg [7:0] result;
  initial begin
    result = 0;
    for (i = 0; i < 3; i = i + 1) begin
      #10; result = result + 1;
    end
    if (result == 3) $display("PASS for delay");
    else $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
