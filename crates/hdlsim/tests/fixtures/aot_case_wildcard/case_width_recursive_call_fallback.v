`timescale 1ns/1ps
module aot_case_width_recursive_call_fallback;
    function automatic [5:0] countdown(input [5:0] value);
        if (value == 0)
            countdown = 0;
        else
            countdown = countdown(value - 1'b1);
    endfunction
    initial begin
        #1;
        casez (countdown(6'd2))
            4'b01zz: $display("PASS case width recursive call fallback match");
            default: $display("PASS case width recursive call fallback default");
        endcase
        $finish;
    end
endmodule
