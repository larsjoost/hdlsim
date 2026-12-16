-- Regression fixture: overload resolution in the elaboration-time
-- constant fold must honor VHDL's lack of implicit integer<->real
-- conversion (IEEE 1076-2008 4.3.3/9.3.1: an actual of type integer
-- can only bind a formal of an integer subtype; a formal of a real
-- subtype requires a real actual).
--
-- Rule: with two same-name overloads f(x : real) and f(x : integer;
-- v : boolean := false), a call f(A * B) over two positive constants
-- resolves to the INTEGER overload. The elaboration-time fold
-- computes the multiply in a widened 64-bit representation (an
-- internal overflow guard mirroring the simulator's signed multiply),
-- but the widened value is still an integer value: it must not bind
-- the 64-bit `real` formal on an exact width match and run the real
-- body on the raw bit pattern. That mispick made the constant unfold
-- (the generic actuals derived from it then dropped out of the
-- module-variant key and downstream port widths collapsed).
--
-- Rows (reference = Questa 2021.4, same fixture, all passing):
--   R1  f(C_SIZE * C_FACT)   -> integer overload -> 6
--   R2  f(2.5)               -> real overload    -> 25
--   R3  f(7)                 -> integer overload -> 2

PACKAGE size_pkg IS
  FUNCTION fsize(x : real) RETURN integer;
  FUNCTION fsize(x : integer; verbose : boolean := false) RETURN integer;
END PACKAGE;

PACKAGE BODY size_pkg IS
  FUNCTION fsize(x : real) RETURN integer IS
  BEGIN
    RETURN integer(x * 10.0);
  END FUNCTION;

  FUNCTION fsize(x : integer; verbose : boolean := false) RETURN integer IS
    VARIABLE v : integer := x;
    VARIABLE n : integer := 0;
  BEGIN
    WHILE v > 1 LOOP
      n := n + 1;
      v := v / 2;
    END LOOP;
    RETURN n;
  END FUNCTION;
END PACKAGE BODY;

ENTITY ce_overload_real_probe IS
END ENTITY;

ARCHITECTURE sim OF ce_overload_real_probe IS
  CONSTANT C_SIZE : positive := 40;
  CONSTANT C_FACT : positive := 3;
  CONSTANT C_W    : integer  := work.size_pkg.fsize(C_SIZE * C_FACT);
  CONSTANT C_R    : integer  := work.size_pkg.fsize(2.5);
  CONSTANT C_I    : integer  := work.size_pkg.fsize(7);
BEGIN
  MAIN : PROCESS
  BEGIN
    REPORT "R1: " & integer'image(C_W);
    REPORT "R2: " & integer'image(C_R);
    REPORT "R3: " & integer'image(C_I);
    REPORT "CE_OVERLOAD_REAL_DONE";
    WAIT;
  END PROCESS;
END ARCHITECTURE;
