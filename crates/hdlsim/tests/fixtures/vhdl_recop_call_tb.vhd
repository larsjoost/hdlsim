-- A unary operator overload over a record-returning call must lower as a
-- call of the overload, not as the kernel's predefined unary op (which
-- negates the packed record bits). Exercises the runtime signal path and
-- the lowering-time const-eval constant path.
PACKAGE recop_pkg IS
  TYPE rec_t IS RECORD
    a : integer;
    b : integer;
  END RECORD;
  FUNCTION mkrec (
    v : integer)
    RETURN rec_t;
  FUNCTION "-" (
    arg : rec_t)
    RETURN rec_t;
END PACKAGE recop_pkg;

PACKAGE BODY recop_pkg IS
  FUNCTION mkrec (
    v : integer)
    RETURN rec_t IS
    VARIABLE r : rec_t;
  BEGIN
    r.a := v;
    r.b := v * 2;
    RETURN r;
  END FUNCTION mkrec;

  FUNCTION "-" (
    arg : rec_t)
    RETURN rec_t IS
    VARIABLE r : rec_t;
  BEGIN
    r.a := -arg.a;
    r.b := -arg.b;
    RETURN r;
  END FUNCTION "-";
END PACKAGE BODY recop_pkg;

USE work.recop_pkg.mkrec;
USE work.recop_pkg."-";

ENTITY tb_recop IS
END ENTITY tb_recop;

ARCHITECTURE sim OF tb_recop IS
  SIGNAL r_s : work.recop_pkg.rec_t;
BEGIN
  r_s <= -mkrec(7);
  PROCESS
  BEGIN
    WAIT FOR 1 ns;
    ASSERT r_s.a = -7 REPORT "signal r_s.a = " & integer'image(r_s.a) & ", expected -7"
      SEVERITY error;
    ASSERT r_s.b = -14 REPORT "signal r_s.b = " & integer'image(r_s.b) & ", expected -14"
      SEVERITY error;
    IF r_s.a = -7 AND r_s.b = -14 THEN
      REPORT "PASS: unary minus over record-returning call";
    END IF;
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
