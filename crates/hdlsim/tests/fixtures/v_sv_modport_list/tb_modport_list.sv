// Bug-spec fixture v_sv_modport_list: a modport direction group naming
// MULTIPLE members — `modport src (output req, payload, err, input ack);`
// (IEEE 1800-2017 25.5.4: modport_ports_list; each direction prefixes a list
// of names). Ground truth (Questa 2021.4, see v_sv_modport_list.rs):
// R1 req=1 payload=5a ack=1, DONE.
interface chan_if;

  logic req, ack, err;
  logic [7:0] payload;

  modport src (output req, payload, err, input ack);
  modport dst (input req, payload, err, output ack);

endinterface

module producer(chan_if.src c);
  initial begin
    c.req     = 1'b1;
    c.payload = 8'h5A;
    c.err     = 1'b0;
  end
endmodule

module consumer(chan_if.dst c);
  initial begin
    c.ack = 1'b1;
  end
endmodule

module tb_modport_list;

  chan_if u_if();

  producer u_p(.c(u_if));
  consumer u_c(.c(u_if));

  initial begin
    #1;
    $display("R1 req=%b payload=%h ack=%b", u_if.req, u_if.payload, u_if.ack);
    $display("DONE");
    $finish;
  end

endmodule
