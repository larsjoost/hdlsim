module wait_recheck;
  reg pulse;
  reg [7:0] phase;
  reg [7:0] first;
  reg [7:0] second;

  initial begin
    pulse = 0;
    phase = 0;
    first = 0;
    second = 0;
  end

  initial begin
    #10; phase = 1; pulse = 1;
    #10; phase = 2; pulse = 0;
    #10; phase = 3; pulse = 1;
    #10; phase = 4;
  end

  initial begin
    wait (pulse == 1);
    first = phase;
    wait (pulse == 1);
    second = phase;
    if (first == 1 && second == 3)
      $display("PASS wait recheck");
    else
      $display("FAIL first=%0d second=%0d", first, second);
    $finish;
  end
endmodule
