module loop_case_control;
  integer i;
  reg [7:0] result;
  reg ok;
  initial begin
    result = 0;
    ok = 1;
    for (i = 0; i < 4; i = i + 1) begin
      #5;
      case (i)
        1: continue;
        2: break;
        default: result = result + 1;
      endcase
    end
    if (i != 2) ok = 0;
    if (result != 1) ok = 0;
    if (ok) $display("PASS loop case control");
    else $display("FAIL i=%0d result=%0d", i, result);
    $finish;
  end
endmodule
