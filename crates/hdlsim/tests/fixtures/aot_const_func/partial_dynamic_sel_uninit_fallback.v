`timescale 1ns/1ps
module aot_const_func_partial_dynamic_sel_uninit_fallback;
    function automatic [4:0] choose(input reg [4:0] value);
        reg [4:0] tmp;
        reg [1:0] index;
        begin
            tmp = value;
            tmp[index +: 2] = 2'b11;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_sel_uninit=%h", choose(5'h0));
        $display("PASS const func partial dynamic sel uninit fallback");
        $finish;
    end
endmodule
