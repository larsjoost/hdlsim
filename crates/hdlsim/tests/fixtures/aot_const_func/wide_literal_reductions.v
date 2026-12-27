`timescale 1ns/1ps
module aot_const_func_wide_literal_reductions;
    reg [64:0] unused;
    reg [5:0] result;
    function automatic red_and(input reg [64:0] unused);
        red_and = &65'h1_ffff_ffff_ffff_ffff;
    endfunction
    function automatic red_nand(input reg [64:0] unused);
        red_nand = ~&65'h0;
    endfunction
    function automatic red_or(input reg [64:0] unused);
        red_or = |65'h1_0000_0000_0000_0000;
    endfunction
    function automatic red_nor(input reg [64:0] unused);
        red_nor = ~|65'h0;
    endfunction
    function automatic red_xor(input reg [64:0] unused);
        red_xor = ^65'h1_0000_0000_0000_0001;
    endfunction
    function automatic red_xnor(input reg [64:0] unused);
        red_xnor = ~^65'h1_0000_0000_0000_0000;
    endfunction
    initial begin
        unused = 65'h0;
        #1;
        result = {red_and(unused), red_nand(unused), red_or(unused), red_nor(unused), red_xor(unused), red_xnor(unused)};
        $display("wide_literal_reductions=%b", result);
        $display("PASS const func wide literal reductions");
        $finish;
    end
endmodule
