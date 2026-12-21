module case_repeat_wait_until;
  reg [1:0] sel;
  reg pulse;
  reg [7:0] result;

  initial begin
    sel = 0;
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
    case (sel)
      0: begin
        repeat (2) begin
          wait (pulse == 1);
          result = result + 1;
        end
      end
      default: begin wait (pulse == 1); result = 99; end
    endcase
    result = result + 1;
    if (result == 3)
      $display("PASS case repeat wait until");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
