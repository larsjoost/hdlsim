`timescale 1ns/1ps
module report_arg_forms;
    initial begin
        $report();
        $report("extra", "note", "ignored");
        $finish;
    end
endmodule
