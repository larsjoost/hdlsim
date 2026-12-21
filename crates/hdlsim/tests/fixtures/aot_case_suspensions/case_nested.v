module case_nested;
  reg [1:0] sel;
  reg [7:0] result;

  initial begin
    sel = 1;
    result = 0;
  end

  initial begin
    if (sel == 1) begin
      case (sel)
        1: begin
          if (result == 0) begin
            #10; result = 2;
          end else begin
            #20; result = 99;
          end
        end
        default: begin #30; result = 99; end
      endcase
      result = result + 1;
    end else begin
      #40; result = 99;
    end
    result = result + 1;
    if (result == 4)
      $display("PASS case nested");
    else
      $display("FAIL result=%0d", result);
    $finish;
  end
endmodule
