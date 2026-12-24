`timescale 1ns/1ps
module aot_const_func_control_local;
    function automatic [3:0] classify(input reg [3:0] value);
        reg [3:0] tmp;
        begin
            tmp = value & 4'h3;
            if (tmp == 0)
                tmp = 4'h1;
            else
                tmp = tmp | 4'h8;
            classify = tmp;
        end
    endfunction
    initial begin
        $display("class0=%h class2=%h", classify(4'h0), classify(4'h2));
        $display("PASS const func control local");
        $finish;
    end
endmodule
