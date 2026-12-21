module nested_delay;
  reg sel;
  reg [7:0] result;

  initial begin
    sel = 0;
    result = 0;
  end

  initial begin
    if (sel == 0) begin
      if (result == 0) begin
        #10; result = 1;
      end else begin
        #20; result = 99;
      end
      result = result + 1;
    end else begin
      #30; result = 99;
    end
    result = result + 1;
    if (result == 3)
      $display("PASS nested delay");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
