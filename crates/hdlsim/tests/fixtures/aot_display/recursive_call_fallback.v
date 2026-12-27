`timescale 1ns/1ps
module aot_display_recursive_call_fallback;
    function automatic [7:0] countdown(input [7:0] value);
        if (value == 0)
            countdown = 0;
        else
            countdown = countdown(value - 1'b1);
    endfunction
    initial begin
        #1;
        $display("bad=%f", countdown(8'd2));
        $display("PASS display recursive call fallback");
        $finish;
    end
endmodule
