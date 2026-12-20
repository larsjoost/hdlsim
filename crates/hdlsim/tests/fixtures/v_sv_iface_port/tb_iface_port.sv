// Bug-spec fixture v_sv_iface_port: a module port of INTERFACE type with a
// modport (`pkt_bus_if.dst b`), connected by passing the interface instance
// (IEEE 1800-2017 25.2 interface ports, 25.3 port connection; members are
// selected through the port: `b.data`). The interface itself carries
// parameters, as vendor bus interfaces do. Ground truth (Questa 2021.4, see
// v_sv_iface_port.rs): R1 got=c3 valid=1, DONE.
interface pkt_bus_if #(parameter W = 8);

  logic valid, ready;
  logic [W-1:0] data;

  modport src (output valid, data, input ready);
  modport dst (input valid, data, output ready);

endinterface

module sink(pkt_bus_if.dst b);
  assign b.ready = 1'b1;
  initial begin
    #2 $display("R1 got=%h valid=%b", b.data, b.valid);
  end
endmodule

module tb_iface_port;

  pkt_bus_if #(.W(8)) u_bus();

  sink u_sink(.b(u_bus));

  initial begin
    u_bus.valid = 1'b1;
    u_bus.data  = 8'hC3;
    #3 $display("DONE");
    $finish;
  end

endmodule
