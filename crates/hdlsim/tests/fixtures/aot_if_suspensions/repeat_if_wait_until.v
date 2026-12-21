module repeat_if_wait_until;
  reg pulse;
  reg sel;
  reg [7:0] result;

  initial begin
    pulse = 0;
    sel = 0;
    result = 0;
  end

  initial begin
    #10; pulse = 1;
    #10; pulse = 0;
    #10; pulse = 1;
    #10; pulse = 0;
  end

  initial begin
    repeat (2) begin
      if (sel == 0) begin
        wait (pulse == 1);
        result = result + 1;
      end else begin
        wait (pulse == 1);
        result = result + 10;
      end
      sel = 1;
    end
    if (result == 11)
      $display("PASS repeat if wait until");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
