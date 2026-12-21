module if_div_delay;
  reg [7:0] sel;
  reg [7:0] result;

  initial begin
    sel = 8;
    result = 0;
  end

  initial begin
    if ((sel / 2) == 4) begin
      #10; result = 1;
    end else begin
      #20; result = 99;
    end
    result = result + 1;
    if (result == 2)
      $display("PASS if div delay");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
