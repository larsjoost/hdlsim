`timescale 1ns/1ps
module aot_const_func_partial_dynamic_sel_runtime_fallback;
    reg [3:0] value = 4'h0;
    reg [1:0] index = 2'd1;
    function automatic [3:0] choose(input reg [3:0] value, input reg [1:0] index);
        reg [3:0] tmp;
        begin
            tmp = value;
            tmp[index +: 2] = 2'b11;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_sel=%h", choose(value, index));
        $display("PASS const func partial dynamic sel runtime fallback");
        $finish;
    end
endmodule
