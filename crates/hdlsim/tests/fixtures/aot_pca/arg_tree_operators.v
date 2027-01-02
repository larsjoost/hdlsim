`timescale 1ns/1ps
module aot_pca_arg_tree_operators;
    reg [1:0] y = 2'd0;
    reg [1:0] following = 2'd0;
    reg [7:0] sar_y = 8'd0;
    reg [7:0] sar_following = 8'd0;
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
    function [7:0] random8;
        begin
            random8 = $random;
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
    function [7:0] sar_zero(input [7:0] value);
        sar_zero = value >>> 8'h00;
    endfunction
    function [7:0] sar_one(input [7:0] value);
        sar_one = value >>> 8'h01;
    endfunction
    function [7:0] sar_seven(input [7:0] value);
        sar_seven = value >>> 8'h07;
    endfunction
    function [7:0] sar_eight(input [7:0] value);
        sar_eight = value >>> 8'h08;
    endfunction
    function [7:0] sar_64(input [7:0] value);
        sar_64 = value >>> 8'h40;
    endfunction
    function [7:0] sar_big(input [7:0] value);
        sar_big = value >>> 8'hff;
    endfunction
    function signed [1:0] sar_signed(input signed [1:0] value);
        sar_signed = value >>> 2'b01;
    endfunction
    function [7:0] sar_tree_callee;
        begin
            sar_tree_callee = random8() >>> 8'h01;
        end
    endfunction
    function [7:0] sar_tree_nested(input [7:0] value);
        sar_tree_nested = (value + 8'h01) >>> 8'h01;
    endfunction
    function [7:0] sar_tree_pair(input [7:0] a, input [7:0] b);
        sar_tree_pair = (a - b) >>> 8'h01;
    endfunction
    function [7:0] sar_tree_triple(input [7:0] a, input [7:0] b, input [7:0] c);
        sar_tree_triple = ((a - b) + c) >>> 8'h01;
    endfunction
    function [7:0] sar_tree_nested_64(input [7:0] value);
        sar_tree_nested_64 = (value + 8'h01) >>> 8'h40;
    endfunction
    function [7:0] pow_zero(input [7:0] value);
        pow_zero = value ** 8'h00;
    endfunction
    function [7:0] pow_one(input [7:0] value);
        pow_one = value ** 8'h01;
    endfunction
    function [7:0] pow_two(input [7:0] value);
        pow_two = value ** 8'h02;
    endfunction
    function [7:0] pow_big(input [7:0] value);
        pow_big = value ** 8'hff;
    endfunction
    function [63:0] random64;
        begin
            random64 = $random;
        end
    endfunction
    function [63:0] pow64_two(input [63:0] value);
        pow64_two = value ** 64'd2;
    endfunction
    function [63:0] pow64_huge(input [63:0] value);
        pow64_huge = value ** 64'hffffffffffffffff;
    endfunction
    function [7:0] random_pow;
        begin
            random_pow = random8() ** 8'h03;
        end
    endfunction
    function [7:0] pow_nested(input [7:0] a, input [7:0] b);
        pow_nested = (a - b) ** 8'h02;
    endfunction
    function signed [7:0] pow_signed(input signed [7:0] value);
        pow_signed = value ** 8'sh02;
    endfunction
    function [7:0] callee_shl;
        begin
            callee_shl = random8() << random8();
        end
    endfunction
    function [7:0] callee_shr;
        begin
            callee_shr = random8() >> random8();
        end
    endfunction
    function [7:0] callee_nested_shr;
        begin
            callee_nested_shr = (random8() + 8'd1) >> (random8() ^ 8'd1);
        end
    endfunction
    function [7:0] callee_shl64;
        begin
            callee_shl64 = random64() << (random64() & 64'd7);
        end
    endfunction
    function [7:0] callee_shr64;
        begin
            callee_shr64 = random64() >> (random64() & 64'd7);
        end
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
        #1 assign sar_y = sar_zero(random8());
        $display("sar_zero_active=%h", sar_y);
        #1 $display("sar_zero=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sar_zero_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_one(random8());
        $display("sar_one_active=%h", sar_y);
        #1 $display("sar_one=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sar_one_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_seven(random8());
        $display("sar_seven_active=%h", sar_y);
        #1 $display("sar_seven=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sar_seven_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_eight(random8());
        $display("sar_eight_active=%h", sar_y);
        #1 $display("sar_eight=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sar_eight_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_64(random8());
        $display("sar_64_active=%h", sar_y);
        #1 $display("sar_64=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sar_64_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_big(random8());
        $display("sar_big_active=%h", sar_y);
        #1 $display("sar_big=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sar_big_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign y = sar_signed(random1());
        $display("sar_signed_active=%b", y);
        #1 $display("sar_signed=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("sar_signed_following=%b", following);
        #1 deassign following;
        #1 assign sar_y = $random >>> 32'h00000001;
        $display("tree_top_active=%h", sar_y);
        #1 $display("tree_top=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("tree_top_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_tree_callee();
        $display("tree_callee_active=%h", sar_y);
        #1 $display("tree_callee=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("tree_callee_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_tree_nested(random8());
        $display("tree_nested_active=%h", sar_y);
        #1 $display("tree_nested=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("tree_nested_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_tree_pair(random8(), random8());
        $display("tree_pair_active=%h", sar_y);
        #1 $display("tree_pair=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("tree_pair_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_tree_triple(random8(), random8(), random8());
        $display("tree_triple_active=%h", sar_y);
        #1 $display("tree_triple=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("tree_triple_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = sar_tree_nested_64(random8());
        $display("tree_nested_64_active=%h", sar_y);
        #1 $display("tree_nested_64=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("tree_nested_64_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = ($random * 32'hffffffff) >>> 65'd63;
        $display("wide63_active=%h", sar_y);
        #1 $display("wide63=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("wide63_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = ($random * 32'hffffffff) >>> 65'd64;
        $display("wide64_active=%h", sar_y);
        #1 $display("wide64=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("wide64_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = ($random * 32'hffffffff) >>> 65'd65;
        $display("wide65_active=%h", sar_y);
        #1 $display("wide65=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("wide65_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = ($random * 32'hffffffff) >>> 65'd127;
        $display("wide127_active=%h", sar_y);
        #1 $display("wide127=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("wide127_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = (($random * 32'hffffffff) | 65'h10000000000000000) >>> 65'd63;
        $display("sign63_active=%h", sar_y);
        #1 $display("sign63=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sign63_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = (($random * 32'hffffffff) | 65'h10000000000000000) >>> 65'd64;
        $display("sign64_active=%h", sar_y);
        #1 $display("sign64=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sign64_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = (($random * 32'hffffffff) | 65'h10000000000000000) >>> 65'd65;
        $display("sign65_active=%h", sar_y);
        #1 $display("sign65=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("sign65_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = pow_zero(random8());
        $display("pow_zero_active=%h", sar_y);
        #1 $display("pow_zero=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("pow_zero_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = pow_one(random8());
        $display("pow_one_active=%h", sar_y);
        #1 $display("pow_one=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("pow_one_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = pow_two(random8());
        $display("pow_two_active=%h", sar_y);
        #1 $display("pow_two=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("pow_two_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = pow_big(random8());
        $display("pow_big_active=%h", sar_y);
        #1 $display("pow_big=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("pow_big_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = random_pow();
        $display("callee_pow_active=%h", sar_y);
        #1 $display("callee_pow=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("callee_pow_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = pow_nested(random8(), random8());
        $display("nested_pow_active=%h", sar_y);
        #1 $display("nested_pow=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("nested_pow_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = pow_signed(random8());
        $display("signed_pow_active=%h", sar_y);
        #1 $display("signed_pow=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("signed_pow_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = $random ** 32'd2;
        $display("top_pow_active=%h", sar_y);
        #1 $display("top_pow=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("top_pow_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = pow64_two(random64());
        $display("pow64_two_active=%h", sar_y);
        #1 $display("pow64_two=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("pow64_two_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = pow64_huge(random64());
        $display("pow64_huge_active=%h", sar_y);
        #1 $display("pow64_huge=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("pow64_huge_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = random64() ** 64'd2;
        $display("top64_pow_active=%h", sar_y);
        #1 $display("top64_pow=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("top64_pow_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = $random ** 32'hffffffff;
        $display("top_huge_pow_active=%h", sar_y);
        #1 $display("top_huge_pow=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("top_huge_pow_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = $random << $random;
        $display("top_shl_two_active=%h", sar_y);
        #1 $display("top_shl_two=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("top_shl_two_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = $random >> $random;
        $display("top_shr_two_active=%h", sar_y);
        #1 $display("top_shr_two=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("top_shr_two_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = callee_shl();
        $display("callee_shl_active=%h", sar_y);
        #1 $display("callee_shl=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("callee_shl_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = callee_shr();
        $display("callee_shr_active=%h", sar_y);
        #1 $display("callee_shr=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("callee_shr_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = callee_nested_shr();
        $display("callee_nested_shr_active=%h", sar_y);
        #1 $display("callee_nested_shr=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("callee_nested_shr_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = callee_shl64();
        $display("callee_shl64_active=%h", sar_y);
        #1 $display("callee_shl64=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("callee_shl64_following=%h", sar_following);
        #1 deassign sar_following;
        #1 assign sar_y = callee_shr64();
        $display("callee_shr64_active=%h", sar_y);
        #1 $display("callee_shr64=%h", sar_y);
        #1 deassign sar_y;
        #1 assign sar_following = $random;
        #1 $display("callee_shr64_following=%h", sar_following);
        #1 deassign sar_following;
        $display("PASS pca arg tree operators");
        $finish;
    end
endmodule
