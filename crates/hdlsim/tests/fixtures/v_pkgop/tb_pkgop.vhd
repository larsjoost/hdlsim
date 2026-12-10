USE work.pkg2_pkg.ALL;

ENTITY tb_pkgop IS
END ENTITY tb_pkgop;

ARCHITECTURE sim OF tb_pkgop IS
  TYPE tv_t IS RECORD
    a : cplx;
    b : cplx;
  END RECORD;
  TYPE tvs_t IS ARRAY (natural RANGE <>) OF tv_t;
  CONSTANT C_K : real := 0.99;
  CONSTANT C_A : cplx := cplx'(2.0, 1.0);
  CONSTANT C_B : cplx := cplx'(3.0, -1.0);
  CONSTANT C_V : tvs_t := (
    0 => tv_t'(a => cplx'(re => C_K, im => 0.0), b => cplx'(re => C_K, im => 0.0)),
    1 => tv_t'(a => cplx'(re => 0.7, im => 0.2), b => cplx'(re => 0.5, im => -0.3)));
BEGIN
  probe : PROCESS
    VARIABLE e, av, bv : cplx;
  BEGIN
    e := C_A * C_B;
    REPORT "CON=" & real'image(e.re) & "," & real'image(e.im);
    e := cplx'(1.5, -2.0) * cplx'(3.0, 4.0);
    REPORT "LIT=" & real'image(e.re) & "," & real'image(e.im);
    av := C_V(0).a;
    bv := C_V(0).b;
    e := av * bv;
    REPORT "VAR=" & real'image(e.re) & "," & real'image(e.im);
    e := "*"(C_V(0).a, C_V(0).b);
    REPORT "DIR=" & real'image(e.re) & "," & real'image(e.im);
    e := C_V(1).a * C_V(1).b;
    REPORT "ARR=" & real'image(e.re) & "," & real'image(e.im);
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
