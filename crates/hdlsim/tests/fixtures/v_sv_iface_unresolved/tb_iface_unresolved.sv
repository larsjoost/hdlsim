// Regression fixture v_sv_iface_unresolved: an interface-typed port whose
// interface is defined NOWHERE (no mapped file provides it). The file must
// fail loudly — its diagnostics reported and its modules registered — never
// be silently dropped from the design (which surfaces later as an
// "unknown design unit" at elaboration, hiding the real error).
module fx_ghost_user(fxt_ghost.src p, output logic [7:0] q);
  assign q = p.tdata;
endmodule
