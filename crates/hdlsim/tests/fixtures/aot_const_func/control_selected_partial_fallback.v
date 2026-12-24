`timescale 1ns/1ps
module aot_const_func_control_selected_partial_fallback;
    function automatic [3:0] selected(input reg value);
        reg [3:0] tmp;
        begin
            tmp = 4'h0;
            if (value)
                tmp = 4'h1;
            else
                tmp[1:0] = 2'b11;
            selected = tmp;
        end
    endfunction
    initial begin
        $display("selected=%h", selected(1'b0));
        $display("PASS const func control selected partial fallback");
        $finish;
    end
endmodule
