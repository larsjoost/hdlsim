`timescale 1ns/1ps
module aot_sva_scope_child;
    reg value = 0;
    initial begin
        value = 1;
        assert (value == 0);
        $display("PASS sva scope");
        $finish;
    end
endmodule
module aot_sva_scope;
    aot_sva_scope_child child();
endmodule
