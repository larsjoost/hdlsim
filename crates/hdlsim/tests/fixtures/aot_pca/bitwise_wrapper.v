`timescale 1ns/1ps
module aot_pca_bitwise_wrapper;
    reg [1:0] y = 2'd0;
    reg [1:0] following = 2'd0;
    function [1:0] land(input [1:0] value);
        land = value & 2'b01;
    endfunction
    function [1:0] lor(input [1:0] value);
        lor = value | 2'b10;
    endfunction
    function [1:0] lnand(input [1:0] value);
        lnand = ~(value & 2'b01);
    endfunction
    function [1:0] lnor(input [1:0] value);
        lnor = ~(value | 2'b10);
    endfunction
    function [1:0] lxnor(input [1:0] value);
        lxnor = value ~^ 2'b01;
    endfunction
    function [1:0] negate(input [1:0] value);
        negate = -value;
    endfunction
    function [1:0] positive(input [1:0] value);
        positive = +value;
    endfunction
    function [1:0] add(input [1:0] value);
        add = value + 2'b01;
    endfunction
    function [1:0] multiply(input [1:0] value);
        multiply = value * 2'b11;
    endfunction
    function [1:0] divide(input [1:0] value);
        divide = value / 2'b11;
    endfunction
    function [1:0] modulo(input [1:0] value);
        modulo = value % 2'b11;
    endfunction
    function [1:0] shift_left(input [1:0] value);
        shift_left = value << 2'b01;
    endfunction
    function [1:0] shift_right(input [1:0] value);
        shift_right = value >> 2'b01;
    endfunction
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
    function [1:0] random3;
        begin
            random3 = $random;
        end
    endfunction
    function [1:0] random4;
        begin
            random4 = $random;
        end
    endfunction
    function [1:0] random_or;
        begin
            random_or = random1() | 2'b10;
        end
    endfunction
    function [1:0] random_nand;
        begin
            random_nand = ~(random1() & 2'b01);
        end
    endfunction
    function [1:0] random_neg;
        begin
            random_neg = -random1();
        end
    endfunction
    function [1:0] random_pos;
        begin
            random_pos = +random1();
        end
    endfunction
    function [1:0] random_sub;
        begin
            random_sub = random1() - 2'b01;
        end
    endfunction
    function [1:0] random_mul;
        begin
            random_mul = random1() * 2'b11;
        end
    endfunction
    function [1:0] random_div;
        begin
            random_div = random1() / 2'b11;
        end
    endfunction
    function [1:0] random_mod;
        begin
            random_mod = random1() % 2'b11;
        end
    endfunction
    function [1:0] random_shl;
        begin
            random_shl = random1() << 2'b01;
        end
    endfunction
    function [1:0] random_shr;
        begin
            random_shr = random1() >> 2'b01;
        end
    endfunction
    function [1:0] dual_xor;
        begin
            dual_xor = random1() ^ random2();
        end
    endfunction
    function [1:0] dual_add;
        begin
            dual_add = random1() + random2();
        end
    endfunction
    function [1:0] dual_mul;
        begin
            dual_mul = random1() * random2();
        end
    endfunction
    function [1:0] nested_xor;
        begin
            nested_xor = (random1() ^ random2()) ^ random2();
        end
    endfunction
    function [1:0] nested_add;
        begin
            nested_add = (random1() + 2'b01) + random2();
        end
    endfunction
    function [1:0] nested_shl;
        begin
            nested_shl = (random1() << 2'b01) + random2();
        end
    endfunction
    function [1:0] mixed_forward(input [1:0] value);
        mixed_forward = value + random1();
    endfunction
    function [1:0] mixed_reverse(input [1:0] value);
        mixed_reverse = random1() + value;
    endfunction
    function [1:0] mixed_forward_sub(input [1:0] value);
        mixed_forward_sub = value - random1();
    endfunction
    function [1:0] mixed_reverse_sub(input [1:0] value);
        mixed_reverse_sub = random1() - value;
    endfunction
    function [1:0] pair_sub(input [1:0] a, input [1:0] b);
        pair_sub = a - b;
    endfunction
    function [1:0] pair_sub_reverse(input [1:0] a, input [1:0] b);
        pair_sub_reverse = b - a;
    endfunction
    function [1:0] pair_nested(input [1:0] a, input [1:0] b);
        pair_nested = (a - b) + a;
    endfunction
    function [1:0] forward_nested(input [1:0] value);
        forward_nested = (value + 2'b01) + random1();
    endfunction
    function [1:0] triple_tree(input [1:0] a, input [1:0] b, input [1:0] c);
        triple_tree = (a - b) + c;
    endfunction
    function [1:0] quad_tree(
        input [1:0] a, input [1:0] b, input [1:0] c, input [1:0] d
    );
        quad_tree = (a - b) + (c - d);
    endfunction
    initial begin
        #1 assign y = land($random);
        $display("and_active=%b", y);
        #1 $display("and=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("and_following=%b", following);
        #1 deassign following;
        #1 assign y = lor($random);
        $display("or_active=%b", y);
        #1 $display("or=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("or_following=%b", following);
        #1 deassign following;
        #1 assign y = lnand($random);
        $display("nand_active=%b", y);
        #1 $display("nand=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("nand_following=%b", following);
        #1 deassign following;
        #1 assign y = lnor($random);
        $display("nor_active=%b", y);
        #1 $display("nor=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("nor_following=%b", following);
        #1 deassign following;
        #1 assign y = lxnor($random);
        $display("xnor_active=%b", y);
        #1 $display("xnor=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("xnor_following=%b", following);
        #1 deassign following;
        #1 assign y = random_or();
        $display("callee_or_active=%b", y);
        #1 $display("callee_or=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_or_following=%b", following);
        #1 deassign following;
        #1 assign y = random_nand();
        $display("callee_nand_active=%b", y);
        #1 $display("callee_nand=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_nand_following=%b", following);
        #1 deassign following;
        #1 assign y = negate($random);
        $display("neg_active=%b", y);
        #1 $display("neg=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("neg_following=%b", following);
        #1 deassign following;
        #1 assign y = random_neg();
        $display("callee_neg_active=%b", y);
        #1 $display("callee_neg=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_neg_following=%b", following);
        #1 deassign following;
        #1 assign y = ~$random;
        $display("top_not_active=%b", y);
        #1 $display("top_not=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_not_following=%b", following);
        #1 deassign following;
        #1 assign y = -$random;
        $display("top_neg_active=%b", y);
        #1 $display("top_neg=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_neg_following=%b", following);
        #1 deassign following;
        #1 assign y = $random ^ 32'h00000001;
        $display("top_xor_active=%b", y);
        #1 $display("top_xor=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_xor_following=%b", following);
        #1 deassign following;
        #1 assign y = 32'h00000001 & $random;
        $display("top_and_active=%b", y);
        #1 $display("top_and=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_and_following=%b", following);
        #1 deassign following;
        #1 assign y = land($random ^ 32'h00000001);
        $display("arg_xor_active=%b", y);
        #1 $display("arg_xor=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("arg_xor_following=%b", following);
        #1 deassign following;
        #1 assign y = add($random);
        $display("add_active=%b", y);
        #1 $display("add=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("add_following=%b", following);
        #1 deassign following;
        #1 assign y = random_sub();
        $display("callee_sub_active=%b", y);
        #1 $display("callee_sub=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_sub_following=%b", following);
        #1 deassign following;
        #1 assign y = $random + 32'h00000001;
        $display("top_add_active=%b", y);
        #1 $display("top_add=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_add_following=%b", following);
        #1 deassign following;
        #1 assign y = $random - 32'h00000001;
        $display("top_sub_active=%b", y);
        #1 $display("top_sub=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_sub_following=%b", following);
        #1 deassign following;
        #1 assign y = positive($random);
        $display("pos_active=%b", y);
        #1 $display("pos=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("pos_following=%b", following);
        #1 deassign following;
        #1 assign y = random_pos();
        $display("callee_pos_active=%b", y);
        #1 $display("callee_pos=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_pos_following=%b", following);
        #1 deassign following;
        #1 assign y = +$random;
        $display("top_pos_active=%b", y);
        #1 $display("top_pos=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_pos_following=%b", following);
        #1 deassign following;
        #1 assign y = multiply($random);
        $display("mul_active=%b", y);
        #1 $display("mul=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("mul_following=%b", following);
        #1 deassign following;
        #1 assign y = random_mul();
        $display("callee_mul_active=%b", y);
        #1 $display("callee_mul=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_mul_following=%b", following);
        #1 deassign following;
        #1 assign y = $random * 32'h00000003;
        $display("top_mul_active=%b", y);
        #1 $display("top_mul=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_mul_following=%b", following);
        #1 deassign following;
        #1 assign y = divide(random1());
        $display("div_active=%b", y);
        #1 $display("div=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("div_following=%b", following);
        #1 deassign following;
        #1 assign y = modulo(random1());
        $display("mod_active=%b", y);
        #1 $display("mod=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("mod_following=%b", following);
        #1 deassign following;
        #1 assign y = random_div();
        $display("callee_div_active=%b", y);
        #1 $display("callee_div=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_div_following=%b", following);
        #1 deassign following;
        #1 assign y = random_mod();
        $display("callee_mod_active=%b", y);
        #1 $display("callee_mod=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_mod_following=%b", following);
        #1 deassign following;
        #1 assign y = $random / 32'h00000003;
        $display("top_div_active=%b", y);
        #1 $display("top_div=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_div_following=%b", following);
        #1 deassign following;
        #1 assign y = $random % 32'h00000003;
        $display("top_mod_active=%b", y);
        #1 $display("top_mod=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_mod_following=%b", following);
        #1 deassign following;
        #1 assign y = shift_left(random1());
        $display("shl_active=%b", y);
        #1 $display("shl=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("shl_following=%b", following);
        #1 deassign following;
        #1 assign y = shift_right(random1());
        $display("shr_active=%b", y);
        #1 $display("shr=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("shr_following=%b", following);
        #1 deassign following;
        #1 assign y = random_shl();
        $display("callee_shl_active=%b", y);
        #1 $display("callee_shl=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_shl_following=%b", following);
        #1 deassign following;
        #1 assign y = random_shr();
        $display("callee_shr_active=%b", y);
        #1 $display("callee_shr=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_shr_following=%b", following);
        #1 deassign following;
        #1 assign y = $random << 32'h00000001;
        $display("top_shl_active=%b", y);
        #1 $display("top_shl=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_shl_following=%b", following);
        #1 deassign following;
        #1 assign y = $random >> 32'h00000001;
        $display("top_shr_active=%b", y);
        #1 $display("top_shr=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_shr_following=%b", following);
        #1 deassign following;
        #1 assign y = $random ^ $random;
        $display("top_xor_two_active=%b", y);
        #1 $display("top_xor_two=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_xor_two_following=%b", following);
        #1 deassign following;
        #1 assign y = $random + $random;
        $display("top_add_two_active=%b", y);
        #1 $display("top_add_two=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_add_two_following=%b", following);
        #1 deassign following;
        #1 assign y = $random * $random;
        $display("top_mul_two_active=%b", y);
        #1 $display("top_mul_two=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_mul_two_following=%b", following);
        #1 deassign following;
        #1 assign y = dual_xor();
        $display("callee_xor_two_active=%b", y);
        #1 $display("callee_xor_two=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_xor_two_following=%b", following);
        #1 deassign following;
        #1 assign y = dual_add();
        $display("callee_add_two_active=%b", y);
        #1 $display("callee_add_two=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_add_two_following=%b", following);
        #1 deassign following;
        #1 assign y = dual_mul();
        $display("callee_mul_two_active=%b", y);
        #1 $display("callee_mul_two=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_mul_two_following=%b", following);
        #1 deassign following;
        #1 assign y = ($random ^ $random) ^ $random;
        $display("top_nested_xor_active=%b", y);
        #1 $display("top_nested_xor=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("top_nested_xor_following=%b", following);
        #1 deassign following;
        #1 assign y = nested_xor();
        $display("callee_nested_xor_active=%b", y);
        #1 $display("callee_nested_xor=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_nested_xor_following=%b", following);
        #1 deassign following;
        #1 assign y = nested_add();
        $display("callee_nested_add_active=%b", y);
        #1 $display("callee_nested_add=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_nested_add_following=%b", following);
        #1 deassign following;
        #1 assign y = nested_shl();
        $display("callee_nested_shl_active=%b", y);
        #1 $display("callee_nested_shl=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("callee_nested_shl_following=%b", following);
        #1 deassign following;
        #1 assign y = mixed_forward(random1());
        $display("forward_add_active=%b", y);
        #1 $display("forward_add=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("forward_add_following=%b", following);
        #1 deassign following;
        #1 assign y = mixed_reverse(random1());
        $display("reverse_add_active=%b", y);
        #1 $display("reverse_add=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("reverse_add_following=%b", following);
        #1 deassign following;
        #1 assign y = mixed_forward_sub(random1());
        $display("forward_sub_active=%b", y);
        #1 $display("forward_sub=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("forward_sub_following=%b", following);
        #1 deassign following;
        #1 assign y = mixed_reverse_sub(random1());
        $display("reverse_sub_active=%b", y);
        #1 $display("reverse_sub=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("reverse_sub_following=%b", following);
        #1 deassign following;
        #1 assign y = pair_sub(random1(), random2());
        $display("two_sub_active=%b", y);
        #1 $display("two_sub=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("two_sub_following=%b", following);
        #1 deassign following;
        #1 assign y = pair_sub_reverse(random1(), random2());
        $display("two_sub_reverse_active=%b", y);
        #1 $display("two_sub_reverse=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("two_sub_reverse_following=%b", following);
        #1 deassign following;
        #1 assign y = pair_nested(random1(), random2());
        $display("pair_nested_active=%b", y);
        #1 $display("pair_nested=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("pair_nested_following=%b", following);
        #1 deassign following;
        #1 assign y = forward_nested(random1());
        $display("forward_nested_active=%b", y);
        #1 $display("forward_nested=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("forward_nested_following=%b", following);
        #1 deassign following;
        #1 assign y = triple_tree(random1(), random2(), random3());
        $display("triple_tree_active=%b", y);
        #1 $display("triple_tree=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("triple_tree_following=%b", following);
        #1 deassign following;
        #1 assign y = quad_tree(random1(), random2(), random3(), random4());
        $display("quad_tree_active=%b", y);
        #1 $display("quad_tree=%b", y);
        #1 deassign y;
        #1 assign following = $random;
        #1 $display("quad_tree_following=%b", following);
        #1 deassign following;
        $display("PASS pca bitwise wrapper");
        $finish;
    end
endmodule
