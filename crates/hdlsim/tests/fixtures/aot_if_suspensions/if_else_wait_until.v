module if_else_wait_until;
  reg pulse;
  reg sel;
  reg [7:0] phase;
  reg [7:0] result;

  initial begin
    pulse = 0;
    sel = 0;
    phase = 0;
    result = 0;
  end

  initial begin
    #10; phase = 1; pulse = 1;
    #10; phase = 2; pulse = 0;
    #10; phase = 3; pulse = 1;
    #10; phase = 4;
  end

  initial begin
    if (sel == 0) begin
      wait (pulse == 1);
      result = phase;
    end else begin
      wait (pulse == 1);
      result = 99;
    end
    result = result + 1;
    sel = 1;
    if (sel == 0) begin
      wait (pulse == 1);
      result = 99;
    end else begin
      wait (pulse == 1);
      result = phase + 10;
    end
    result = result + 1;
    if (result == 14)
      $display("PASS if else wait until");
    else
      $display("FAIL result=%0d phase=%0d", result, phase);
    $finish;
  end
endmodule
