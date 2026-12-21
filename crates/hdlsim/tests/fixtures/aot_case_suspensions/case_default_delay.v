module case_default_delay;
  reg [1:0] sel;
  reg [7:0] result;

  initial begin
    sel = 0;
    result = 0;
  end

  initial begin
    case (sel)
      0: result = 1;
      1: begin #10; result = 99; end
      default: begin #20; result = 99; end
    endcase
    result = result + 1;
    sel = 3;
    case (sel)
      0: result = 1;
      1: begin #10; result = 2; end
      default: begin #20; result = 3; end
    endcase
    result = result + 1;
    sel = 2;
    case (sel)
      0: begin #10; result = 99; end
      1: begin #20; result = 99; end
    endcase
    result = result + 1;
    if (result == 5)
      $display("PASS case default delay");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
