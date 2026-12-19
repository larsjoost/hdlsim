-- An element of a two-dimensional CONSTANT declared in a package is
-- readable through a full postfix chain: literal indices (C.M(r)(c))
-- and runtime (loop-variable) indices alike resolve to the element's
-- value (LRM 1076-2008 8.3: indexed names of a constant follow the
-- same element addressing as any array object).
--
-- Reference (Questa 2021.4, -2008):
--   LIT_R1C1=1
--   LIT_R3C0=0
--   LIT_VEC=10
--   LOOP_WALK=1
-- Regressed: a constant-rooted postfix chain lowered to a whole-word
-- constant fetch, so the inner index read bits of one scalar instead
-- of the row, and a trailing loop index misrouted as a callee,
-- transposing the element/index operands.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE std.env.ALL;

PACKAGE constmat_pkg IS
  TYPE row_t IS ARRAY (integer RANGE <>) OF integer;
  SUBTYPE row4_t IS row_t(0 TO 3);
  TYPE mat_t IS ARRAY (integer RANGE <>) OF row4_t;

  CONSTANT C_M : mat_t(0 TO 3) := (OTHERS => (0 => 0, 1 => 1, 2 => 2, 3 => 3));
  CONSTANT C_V : row_t(0 TO 3) := (4, 10, 6, 1);
END PACKAGE constmat_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE std.env.ALL;
USE work.constmat_pkg.ALL;

ENTITY constmat_index_tb IS
END ENTITY constmat_index_tb;

ARCHITECTURE sim OF constmat_index_tb IS
BEGIN
  check : PROCESS IS
    VARIABLE w : integer := 0;
  BEGIN
    REPORT "LIT_R1C1=" & integer'image(C_M(1)(1));
    REPORT "LIT_R3C0=" & integer'image(C_M(3)(0));
    REPORT "LIT_VEC=" & integer'image(C_V(1));
    -- Walk row 3 to its first non-minimal entry: row 3 of C_M is
    -- (0,1,2,3), so the walk stops at column 1 and reads 1.
    FOR c IN 0 TO 3 LOOP
      IF C_M(3)(c) > w THEN
        w := C_M(3)(c);
        EXIT;
      END IF;
    END LOOP;
    REPORT "LOOP_WALK=" & integer'image(w);
    finish(0);
  END PROCESS check;
END ARCHITECTURE sim;
