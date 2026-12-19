-- A multi-dimensional array object's flat image is element-ordinal
-- MSB-first row-major: writing an element (directly, or through a
-- signal-parameter procedure) and copying a whole element of an array
-- of arrays transfer the same image, so a function reading a row of
-- any element of an array of two-dimensional arrays returns the
-- values that element holds (LRM 1076-2008 8.5/8.7: array aggregates
-- and indexed names address elements in index order).
--
-- Reference (Questa 2021.4, -2008):
--   SET_ROW0=2
--   GET_A1=6
--   VAR_COPY=2
-- Regressed: element accesses on a multi-dim variable slot emitted the
-- raw LSB-first flat ordinal (no mirror window), so the variable's
-- image was row-reversed and whole copies mirrored the data.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;

PACKAGE img_pkg IS
  TYPE cell_t IS ARRAY (integer RANGE <>, integer RANGE <>) OF std_ulogic;
  SUBTYPE cell2x3_t IS cell_t(0 TO 1, 0 TO 2);
  TYPE cell_arr_t IS ARRAY (integer RANGE <>) OF cell2x3_t;

  CONSTANT C_ZERO_CELL : cell2x3_t := (OTHERS => (OTHERS => '0'));

  PROCEDURE put (SIGNAL g : INOUT cell_t; r, c : integer; v : std_ulogic);
  FUNCTION row_bits (g : cell_t; r : integer) RETURN std_ulogic_vector;
  FUNCTION row_bits (g : cell_arr_t; k, r : integer) RETURN std_ulogic_vector;
END PACKAGE img_pkg;

PACKAGE BODY img_pkg IS
  PROCEDURE put (SIGNAL g : INOUT cell_t; r, c : integer; v : std_ulogic) IS
  BEGIN
    g(r, c) <= v;
  END PROCEDURE put;

  FUNCTION row_bits (g : cell_t; r : integer) RETURN std_ulogic_vector IS
    VARIABLE v : std_ulogic_vector(0 TO g'length(2) - 1);
  BEGIN
    FOR c IN 0 TO g'length(2) - 1 LOOP
      v(c) := g(r, c);
    END LOOP;
    RETURN v;
  END FUNCTION row_bits;

  FUNCTION row_bits (g : cell_arr_t; k, r : integer) RETURN std_ulogic_vector IS
    VARIABLE v : std_ulogic_vector(0 TO g(k)'length(2) - 1);
  BEGIN
    FOR c IN 0 TO g(k)'length(2) - 1 LOOP
      v(c) := g(k)(r, c);
    END LOOP;
    RETURN v;
  END FUNCTION row_bits;
END PACKAGE BODY img_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;
USE work.img_pkg.ALL;

ENTITY grid_image_tb IS
END ENTITY grid_image_tb;

ARCHITECTURE sim OF grid_image_tb IS
  SIGNAL a : cell_t(0 TO 1, 0 TO 2);
  SIGNAL arr : cell_arr_t(0 TO 1) := (OTHERS => C_ZERO_CELL);
BEGIN
  drive : PROCESS IS
    VARIABLE v : cell_t(0 TO 1, 0 TO 2);
  BEGIN
    put(a, 0, 0, '0');
    put(a, 0, 1, '1');
    put(a, 0, 2, '0');
    WAIT FOR 1 ns;
    REPORT "SET_ROW0=" & to_hstring(row_bits(a, 0));
    arr(1)(0, 0) <= '1';
    arr(1)(0, 1) <= '1';
    WAIT FOR 1 ns;
    REPORT "GET_A1=" & to_hstring(row_bits(arr, 1, 0));
    v := a;
    v(0, 0) := '0';
    REPORT "VAR_COPY=" & to_hstring(row_bits(v, 0));
    finish(0);
  END PROCESS drive;
END ARCHITECTURE sim;
