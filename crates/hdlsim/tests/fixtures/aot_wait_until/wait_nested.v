module wait_nested;
  reg pulse;

  initial begin
    pulse = 0;
    #10; pulse = 1;
  end

  initial begin
    if (pulse == 0) begin
      wait (pulse == 1);
    end
    $display("PASS nested wait fallback");
    $finish;
  end
endmodule
