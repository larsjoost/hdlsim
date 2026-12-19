-- An array index definition may be a subtype INDICATION
-- (`natural RANGE 0 TO 1`), not only a bare range (LRM 1076-2008
-- 5.3.2.1). A multi-dimensional variable of a fully-constrained array
-- type whose index definitions are subtype indications carries the
-- declared dimensions: element writes and reads address the real
-- flat ordinal space.
--
-- Reference (Questa 2021.4, -2008):
--   MARK_DIMS=121
-- Regressed: constraint_range_dim returned a size-1 placeholder for a
-- subtype-mark index definition, so the variable registered with
-- collapsed dimensions and every non-first element read garbage.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;

PACKAGE markdims_pkg IS
  SUBTYPE small_n IS natural RANGE 0 TO 1;
  SUBTYPE thin_w IS natural RANGE 0 TO 2;
  TYPE cube_t IS ARRAY (small_n RANGE <>, thin_w RANGE <>, small_n RANGE <>) OF integer;
END PACKAGE markdims_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;
USE work.markdims_pkg.ALL;

ENTITY subtype_mark_dims_tb IS
END ENTITY subtype_mark_dims_tb;

ARCHITECTURE sim OF subtype_mark_dims_tb IS
BEGIN
  drive : PROCESS IS
    VARIABLE c : cube_t(0 TO 1, 0 TO 2, 0 TO 1) := (OTHERS => (OTHERS => (OTHERS => 0)));
  BEGIN
    -- 2*3*2 = 12 cells; cell (1,2,1) encodes its own ordinal.
    c(1, 2, 1) := 121;
    REPORT "MARK_DIMS=" & integer'image(c(1, 2, 1));
    finish(0);
  END PROCESS drive;
END ARCHITECTURE sim;
