`timescale 1ns/1ps
module aot_const_func_partial_dynamic_sel_mismatch_fallback;
    reg [1:0] index = 2'd1;
    function automatic [4:0] choose(input reg [4:0] value, input reg [1:0] index);
        reg [4:0] tmp;
        begin
            tmp = value;
            tmp[(index + 1'b1) + (2 - 1) : (index + 2'd2)] = 2'b11;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_sel_mismatch=%h", choose(5'h0, index));
        $display("PASS const func partial dynamic sel mismatch fallback");
        $finish;
    end
endmodule
