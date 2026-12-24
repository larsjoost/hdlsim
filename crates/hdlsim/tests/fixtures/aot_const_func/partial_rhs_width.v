`timescale 1ns/1ps
module aot_const_func_partial_rhs_width;
    function automatic [3:0] choose;
        reg [3:0] tmp;
        begin
            tmp = 4'h0;
            tmp[1:0] = 4'hf;
            tmp[3:2] = 2'b01;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_rhs_width=%h", choose());
        $display("PASS const func partial rhs width");
        $finish;
    end
endmodule
