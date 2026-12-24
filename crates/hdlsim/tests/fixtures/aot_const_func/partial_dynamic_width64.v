`timescale 1ns/1ps
module aot_const_func_partial_dynamic_width64;
    reg [5:0] index = 6'd63;
    function automatic [63:0] choose(input reg [63:0] value, input reg [5:0] index);
        reg [63:0] tmp;
        begin
            tmp = value;
            tmp[index] = 1'b1;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_width64=%h", choose(64'h0, index));
        $display("PASS const func partial dynamic width64");
        $finish;
    end
endmodule
