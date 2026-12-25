`timescale 1ns/1ps
module aot_log_origin_fallback;
    // Reads an uninitialized reg: the body proof rejects the unwritten
    // slot read, so this stays an interpreter-fallback canary.
    function automatic [63:0] uninit_sel;
        reg pick;
        begin
            if (pick)
                uninit_sel = 64'h1;
            else
                uninit_sel = 64'h2;
        end
    endfunction
    initial begin
        $display("uninit_sel=%h", uninit_sel());
        $display("PASS log origin fallback");
        $finish;
    end
endmodule
