module for_wait_until;
  integer i;
  reg pulse;
  reg [7:0] result;
  initial begin
    pulse = 0;
    result = 0;
  end
  initial begin
    #10; pulse = 1;
    #10; pulse = 0;
    #10; pulse = 1;
    #10; pulse = 0;
  end
  initial begin
    for (i = 0; i < 2; i = i + 1) begin
      wait (pulse == 1);
      result = result + 1;
    end
    if (result == 2) $display("PASS for wait until");
    else $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
