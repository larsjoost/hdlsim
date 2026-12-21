module for_suspension_break;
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
  end
  initial begin
    for (i = 0; i < 3; i = i + 1) begin
      wait (pulse == 1);
      if (i == 1) break;
      result = result + 1;
    end
    if (result == 1) $display("PASS for suspension break fallback");
    else $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
