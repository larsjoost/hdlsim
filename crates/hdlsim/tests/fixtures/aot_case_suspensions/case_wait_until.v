module case_wait_until;
  reg [1:0] sel;
  reg pulse;
  reg [7:0] result;

  initial begin
    sel = 2;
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
    case (sel / 1)
      0: begin wait (pulse == 1); result = 1; end
      1, 2: begin wait (pulse == 1); result = 2; end
      default: begin wait (pulse == 1); result = 99; end
    endcase
    result = result + 1;
    sel = 3;
    case (sel)
      0: begin wait (pulse == 1); result = 99; end
      default: begin wait (pulse == 1); result = 4; end
    endcase
    result = result + 1;
    if (result == 5)
      $display("PASS case wait until");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
