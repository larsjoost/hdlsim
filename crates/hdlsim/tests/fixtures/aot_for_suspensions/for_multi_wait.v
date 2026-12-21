module for_multi_wait;
  integer i;
  reg a;
  reg b;
  reg [7:0] result;
  initial begin
    a = 0;
    b = 0;
    result = 0;
  end
  initial begin
    #10; a = 1;
    #10; b = 1;
  end
  initial begin
    for (i = 0; i < 2; i = i + 1) begin
      @(posedge a or posedge b); result = result + 1;
    end
    if (result == 2) $display("PASS for multi wait");
    else $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
