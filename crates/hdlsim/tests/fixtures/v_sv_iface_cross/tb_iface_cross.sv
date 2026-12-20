// Regression fixture v_sv_iface_cross (users of the .svh interface): an
// interface-typed port's member access across file boundaries — see
// pkg/fxt_stream.svh for the rule and Questa pin. R1 q=c0de, DONE.
module fx_xsrc(fxt_stream.src p);
  assign p.tdata  = 16'hC0DE;
  assign p.tvalid = 1'b1;
endmodule

module fx_xsnk(fxt_stream.snk p, output logic [15:0] q);
  assign q        = p.tdata;
  assign p.tready = p.tvalid;
endmodule

module tb_fx_cross;
  logic [15:0] q;
  fxt_stream #(.DW(16)) u_s();
  fx_xsrc u_a(.p(u_s));
  fx_xsnk u_b(.p(u_s), .q(q));
  initial begin
    #1 $display("R1 q=%h", q);
    #1 $display("DONE");
    $finish;
  end
endmodule
