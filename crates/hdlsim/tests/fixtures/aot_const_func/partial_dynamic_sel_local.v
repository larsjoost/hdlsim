`timescale 1ns/1ps
module aot_const_func_partial_dynamic_sel_local;
    function automatic [4:0] choose;
        reg [4:0] tmp;
        reg [1:0] index;
        begin
            tmp = 5'h0;
            index = 3'hf;
            tmp[index +: 2] = 2'b11;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_sel_local=%h", choose());
        $display("PASS const func partial dynamic sel local");
        $finish;
    end
endmodule
