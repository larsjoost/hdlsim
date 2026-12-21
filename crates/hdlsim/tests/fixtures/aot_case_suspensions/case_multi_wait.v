module case_multi_wait;
  reg a;
  reg b;
  reg [1:0] sel;
  reg [7:0] result;

  initial begin
    a = 0;
    b = 0;
    sel = 0;
    result = 0;
  end

  initial begin
    #10; a = 1;
    #10; b = 1;
  end

  initial begin
    case (sel)
      0: begin @(posedge a or posedge b); result = 1; end
      default: begin #20; result = 99; end
    endcase
    result = result + 1;
    if (result == 2)
      $display("PASS case multi wait");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
