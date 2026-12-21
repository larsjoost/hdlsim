module for_repeat_delay;
  integer i;
  reg [7:0] result;
  initial begin
    result = 0;
    for (i = 0; i < 2; i = i + 1) begin
      repeat (2) begin
        #5; result = result + 1;
      end
    end
    if (result == 4) $display("PASS for repeat delay");
    else $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
