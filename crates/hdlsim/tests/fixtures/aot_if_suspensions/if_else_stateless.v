module if_else_stateless;
  reg sel;
  reg [7:0] result;

  initial begin
    sel = 0;
    result = 0;
  end

  initial begin
    if (sel == 0) begin
      result = 1;
    end else begin
      #10; result = 99;
    end
    result = result + 1;
    sel = 1;
    if (sel == 0) begin
      #20; result = 99;
    end else begin
      result = 3;
    end
    result = result + 1;
    sel = 0;
    if (sel == 1) begin
      #30; result = 99;
    end
    result = result + 1;
    if (result == 5)
      $display("PASS if else stateless");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
