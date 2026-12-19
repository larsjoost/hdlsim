-- A subprogram-local variable of a multi-dimensional array type with
-- RUNTIME (signal-derived) index bounds supports whole-array copy,
-- element read and element write, and an inner call may pass that
-- local as an array actual — the callee's shape (dim attributes and
-- element addressing) comes from the local's runtime constraint.
--
-- Reference (Questa 2021.4, -2008):
--   LOC_COPY=3E
--   LOC_ELEM='1'
--   INNER_CALL=2B
-- Regressed: a runtime-bounds 2-D local recorded no dimensions and its
-- dynamic width folded to a constant metavalue, so the whole copy and
-- element reads returned X and shape binds on the local actual missed.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;

PACKAGE loc2d_pkg IS
  TYPE grid_t IS ARRAY (integer RANGE <>, integer RANGE <>) OF std_ulogic;

  FUNCTION twice (g : grid_t) RETURN std_ulogic_vector;
  FUNCTION pass_through (g : grid_t) RETURN std_ulogic_vector;
END PACKAGE loc2d_pkg;

PACKAGE BODY loc2d_pkg IS
  FUNCTION twice (g : grid_t) RETURN std_ulogic_vector IS
    VARIABLE v : std_ulogic_vector(0 TO g'length(1) * g'length(2) - 1);
  BEGIN
    FOR r IN 0 TO g'length(1) - 1 LOOP
      FOR c IN 0 TO g'length(2) - 1 LOOP
        v(r * g'length(2) + c) := g(r, c);
      END LOOP;
    END LOOP;
    RETURN v;
  END FUNCTION twice;

  FUNCTION pass_through (g : grid_t) RETURN std_ulogic_vector IS
    VARIABLE w : grid_t(0 TO g'length(1) - 1, 0 TO g'length(2) - 1) := g;
    VARIABLE sum : integer := 0;
  BEGIN
    FOR r IN 0 TO w'length(1) - 1 LOOP
      FOR c IN 0 TO w'length(2) - 1 LOOP
        IF w(r, c) = '1' THEN
          sum := sum + r * 10 + c;
        END IF;
      END LOOP;
    END LOOP;
    RETURN twice(w);
  END FUNCTION pass_through;
END PACKAGE BODY loc2d_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;
USE work.loc2d_pkg.ALL;

ENTITY grid_dyn_local_tb IS
END ENTITY grid_dyn_local_tb;

ARCHITECTURE sim OF grid_dyn_local_tb IS
  SIGNAL n : integer := 2;
  SIGNAL m : integer := 3;
  SIGNAL src : grid_t(0 TO 1, 0 TO 2) := (('1', '0', '1'), ('0', '1', '1'));
  SIGNAL through : std_ulogic_vector(0 TO 5);

BEGIN
  through <= pass_through(src);

  drive : PROCESS IS
    VARIABLE g : grid_t(0 TO n - 1, 0 TO m - 1);
    VARIABLE all_set : grid_t(0 TO n - 1, 0 TO m - 1) := (OTHERS => (OTHERS => '1'));
  BEGIN
    g := all_set;
    g(1, 2) := '0';
    REPORT "LOC_COPY=" & to_hstring(twice(g));
    REPORT "LOC_ELEM=" & std_ulogic'image(g(1, 0));
    WAIT FOR 1 ns;
    REPORT "INNER_CALL=" & to_hstring(through);
    finish(0);
  END PROCESS drive;
END ARCHITECTURE sim;
