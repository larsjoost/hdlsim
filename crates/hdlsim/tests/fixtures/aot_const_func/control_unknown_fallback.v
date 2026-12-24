`timescale 1ns/1ps
module aot_const_func_control_unknown_fallback;
    function automatic [3:0] unknown_cond;
        reg tmp;
        begin
            if (tmp)
                unknown_cond = 4'h1;
            else
                unknown_cond = 4'h2;
        end
    endfunction
    initial begin
        $display("unknown_cond=%h", unknown_cond());
        $display("PASS const func control unknown fallback");
        $finish;
    end
endmodule
