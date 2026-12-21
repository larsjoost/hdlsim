module wait_repeat;
  reg pulse;
  reg [7:0] phase;
  reg [7:0] count;

  initial begin
    pulse = 0;
    phase = 0;
    count = 0;
  end

  initial begin
    #10; phase = 1; pulse = 1;
    #10; phase = 2; pulse = 0;
    #10; phase = 3; pulse = 1;
    #10; phase = 4; pulse = 0;
    #10; phase = 5; pulse = 1;
  end

  initial begin
    repeat (2) begin
      wait (pulse == 1);
      count = count + 1;
    end
    if (count == 2 && phase == 3)
      $display("PASS wait repeat");
    else
      $display("FAIL count=%0d phase=%0d", count, phase);
    $finish;
  end
endmodule
