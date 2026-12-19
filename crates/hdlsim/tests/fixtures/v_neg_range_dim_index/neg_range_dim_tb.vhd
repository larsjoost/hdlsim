-- An array dimension may have a NEGATIVE index range in a subtype
-- constraint (LRM 1076-2008 5.3.2: an index constraint's discrete
-- ranges may be any discrete ranges). Flat element addressing of such
-- an array must rebase the negative lower bound, so reads and writes
-- through multi-dimensional indices reach the right element instead
-- of wrapping.
--
-- Reference (Questa 2021.4, -2008):
--   SEL_MID=207
--   READ_NEG=207
-- Regressed: the lowerer's per-dim ordinal math cast the negative
-- lower bound through an unsigned wrap, the flat address math went
-- unsigned-wrap, and the kernel crashed on add-with-overflow.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE std.env.ALL;

PACKAGE negdim_pkg IS
  TYPE cube_t IS ARRAY (integer RANGE <>, integer RANGE <>, integer RANGE <>) OF integer;
END PACKAGE negdim_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE std.env.ALL;
USE work.negdim_pkg.ALL;

ENTITY neg_range_dim_tb IS
END ENTITY neg_range_dim_tb;

ARCHITECTURE sim OF neg_range_dim_tb IS
  SIGNAL out_v : integer := 0;
BEGIN
  drive : PROCESS IS
    VARIABLE c : cube_t(0 TO 1, -4 TO 3, 0 TO 2) := (OTHERS => (OTHERS => (OTHERS => 0)));
    VARIABLE sel : integer := 0;
  BEGIN
    -- Dimension 2's base is -4: element (0, -4+j, 1) encodes 100*j + 7.
    FOR j IN 0 TO 7 LOOP
      c(0, -4 + j, 1) := 100 * j + 7;
    END LOOP;
    sel := c(0, -2, 1);
    REPORT "SEL_MID=" & integer'image(sel);
    out_v <= c(0, -2, 1);
    WAIT FOR 1 ns;
    REPORT "READ_NEG=" & integer'image(out_v);
    finish(0);
  END PROCESS drive;
END ARCHITECTURE sim;
