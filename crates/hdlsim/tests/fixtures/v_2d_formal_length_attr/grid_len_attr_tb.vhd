-- A 'LENGTH(N) (and 'RANGE(N)) attribute on a subprogram formal of an
-- unconstrained multi-dimensional array type reads the ACTUAL's index
-- subtype (LRM 1076-2008 14.1: T'LENGTH(N) is the number of values in
-- index range N of T; a formal's base type is constrained by the
-- actual at call time).
--
-- Reference (Questa 2021.4, -2008):
--   PACKED=15
--   LEN_DIM1=2
--   LEN_DIM2=3
-- Regressed: the 'length(N) reads on a formal folded to constant
-- metavalue literals, so length-driven indexing inside the function
-- produced an all-X vector and X'd the caller.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

PACKAGE grid_pkg IS
  TYPE grid_t IS ARRAY (integer RANGE <>, integer RANGE <>) OF std_ulogic;

  FUNCTION pack_grid (g : grid_t) RETURN std_ulogic_vector;
END PACKAGE grid_pkg;

PACKAGE BODY grid_pkg IS
  FUNCTION pack_grid (g : grid_t) RETURN std_ulogic_vector IS
    VARIABLE v : std_ulogic_vector(0 TO g'length(1) * g'length(2) - 1);
  BEGIN
    FOR r IN 0 TO g'length(1) - 1 LOOP
      FOR c IN 0 TO g'length(2) - 1 LOOP
        v(r * g'length(2) + c) := g(r, c);
      END LOOP;
    END LOOP;
    RETURN v;
  END FUNCTION pack_grid;
END PACKAGE BODY grid_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_textio.ALL;
USE std.env.ALL;
USE work.grid_pkg.ALL;

ENTITY grid_len_attr_tb IS
END ENTITY grid_len_attr_tb;

ARCHITECTURE sim OF grid_len_attr_tb IS
  SIGNAL s : grid_t(0 TO 1, 0 TO 2);
  SIGNAL packed : std_ulogic_vector(0 TO 5);
BEGIN
  drive : PROCESS IS
  BEGIN
    s <= (('0', '1', '0'), ('1', '0', '1'));
    WAIT FOR 1 ns;
    REPORT "PACKED=" & to_hstring(packed);
    REPORT "LEN_DIM1=" & integer'image(s'length(1));
    REPORT "LEN_DIM2=" & integer'image(s'length(2));
    finish(0);
  END PROCESS drive;

  packed <= pack_grid(s);
END ARCHITECTURE sim;
