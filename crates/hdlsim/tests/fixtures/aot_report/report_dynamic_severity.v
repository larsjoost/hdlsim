`timescale 1ns/1ps
module report_dynamic_severity;
    reg [8*7:1] sev;
    initial begin
        sev = "warning";
        $report("dyn warning", sev);
        sev = "bogus";
        $report("dyn unknown", sev);
        $finish;
    end
endmodule
