`timescale 1ns/1ps
module aot_pca_arg_tree_operators;
    reg [1:0] y = 2'd0;
    reg [1:0] following = 2'd0;
    function [1:0] random1;
        begin
            random1 = $random;
        end
    endfunction
    function [1:0] random2;
        begin
            random2 = $random;
        end
    endfunction
    function [1:0] calc_div(input [1:0] a, input [1:0] b);
        calc_div = (a - b) / 2'b01;
    endfunction
    function [1:0] calc_mod(input [1:0] a, input [1:0] b);
        calc_mod = (a - b) % 2'b11;
    endfunction
    function [1:0] calc_shl(input [1:0] a, input [1:0] b);
        calc_shl = (a - b) << 2'b01;
    endfunction
    function [1:0] calc_shr(input [1:0] a, input [1:0] b);
        calc_shr = (a - b) >> 2'b01;
    endfunction
    function [1:0] calc_pos(input [1:0] a, input [1:0] b);
        calc_pos = (a - b) + (+a);
    endfunction
    function [1:0] calc_not(input [1:0] a, input [1:0] b);
        calc_not = (a - b) + (~a);
    endfunction
    function [1:0] calc_neg(input [1:0] a, input [1:0] b);
        calc_neg = (a - b) + (-a);
    endfunction
    initial begin
        #1 assign y = calc_div(random1(), random2());
        $display("arg_div_active=%b", y);
        #1 $display("arg_div=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("arg_div_following=%b", following);
        #1 deassign following;
        #1 assign y = calc_mod(random1(), random2());
        $display("arg_mod_active=%b", y);
        #1 $display("arg_mod=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("arg_mod_following=%b", following);
        #1 deassign following;
        #1 assign y = calc_shl(random1(), random2());
        $display("arg_shl_active=%b", y);
        #1 $display("arg_shl=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("arg_shl_following=%b", following);
        #1 deassign following;
        #1 assign y = calc_shr(random1(), random2());
        $display("arg_shr_active=%b", y);
        #1 $display("arg_shr=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("arg_shr_following=%b", following);
        #1 deassign following;
        #1 assign y = calc_pos(random1(), random2());
        $display("arg_pos_active=%b", y);
        #1 $display("arg_pos=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("arg_pos_following=%b", following);
        #1 deassign following;
        #1 assign y = calc_not(random1(), random2());
        $display("arg_not_active=%b", y);
        #1 $display("arg_not=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("arg_not_following=%b", following);
        #1 deassign following;
        #1 assign y = calc_neg(random1(), random2());
        $display("arg_neg_active=%b", y);
        #1 $display("arg_neg=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("arg_neg_following=%b", following);
        #1 deassign following;
        $display("PASS pca arg tree operators");
        $finish;
    end
endmodule
