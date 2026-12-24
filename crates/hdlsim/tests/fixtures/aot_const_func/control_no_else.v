`timescale 1ns/1ps
module aot_const_func_control_no_else;
    function automatic [3:0] set_if(input reg value);
        reg [3:0] tmp;
        begin
            tmp = 4'h0;
            if (value)
                tmp = 4'h1;
            set_if = tmp;
        end
    endfunction
    initial begin
        $display("set0=%h set1=%h", set_if(1'b0), set_if(1'b1));
        $display("PASS const func control no else");
        $finish;
    end
endmodule
