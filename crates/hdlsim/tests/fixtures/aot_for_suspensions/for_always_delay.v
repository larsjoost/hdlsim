module for_always_delay;
  integer i;
  reg [7:0] result;
  initial begin
    result = 0;
    #22;
    if (result == 4) $display("PASS for always delay");
    else $display("FAIL result=%0d", result);
    $finish;
  end
  always begin
    for (i = 0; i < 2; i = i + 1) begin
      #5; result = result + 1;
    end
  end
endmodule
