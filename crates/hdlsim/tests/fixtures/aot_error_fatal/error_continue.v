`timescale 1ns/1ps
module aot_error_continue;
    initial begin
        $warning("expected warning");
        $info("expected info");
        $error("expected error");
        $display("PASS error continue");
        $finish;
    end
endmodule
