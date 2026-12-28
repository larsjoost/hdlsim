`timescale 1ns/1ps
module report_dynamic_failure;
    reg [8*7:1] sev;
    initial begin
        sev = "failure";
        $report("boom", sev);
        $display("unreachable");
        $finish;
    end
endmodule
