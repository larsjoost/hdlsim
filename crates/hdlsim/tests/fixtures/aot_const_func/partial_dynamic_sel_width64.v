`timescale 1ns/1ps
module aot_const_func_partial_dynamic_sel_width64;
    function automatic [63:0] choose(input reg [63:0] value, input reg [4:0] index);
        reg [63:0] tmp;
        begin
            tmp = value;
            tmp[index +: 32] = 64'hffff_ffff_ffff_ffff;
            choose = tmp;
        end
    endfunction
    initial begin
        $display("partial_dynamic_sel_width64=%h %h", choose(64'h0, 5'd0), choose(64'h0, 5'd31));
        $display("PASS const func partial dynamic sel width64");
        $finish;
    end
endmodule
