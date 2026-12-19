-- An element of a mem-backed one-dimensional array whose elements are
-- themselves arrays (multi-word elements) is a legal assignment
-- target: a concurrent assignment to it lands every bit and
-- re-evaluates when the signals its right-hand side reads change, and
-- a full-index read of the element returns the stored image (LRM
-- 1076-2008 8.3/11.6: an indexed name denotes the selected element,
-- whatever its type; concurrent assignments are sensitive to their
-- right-hand side signals).
--
-- Reference (Questa 2021.4, -2008):
--   ROW_READ=6
--   ROW_AFTER=3
-- Regressed: the multi-word element target lowered to an unresolved
-- call form that the kernel's write path silently dropped, and the
-- concurrent assign never re-triggered after the source changed.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;

PACKAGE row_sel_pkg IS
  TYPE cell_t IS ARRAY (integer RANGE <>, integer RANGE <>) OF std_ulogic;
  TYPE row_t IS ARRAY (integer RANGE <>) OF std_ulogic;
  SUBTYPE row3_t IS row_t(0 TO 2);
  TYPE row_arr_t IS ARRAY (integer RANGE <>) OF row3_t;

  CONSTANT C_ZERO_ROW : row3_t := (OTHERS => '0');

  FUNCTION row_of (g : cell_t; r : integer) RETURN row_t;
  FUNCTION flat_row (g : row_t) RETURN std_ulogic_vector;
END PACKAGE row_sel_pkg;

PACKAGE BODY row_sel_pkg IS
  FUNCTION row_of (g : cell_t; r : integer) RETURN row_t IS
    VARIABLE v : row_t(0 TO g'length(2) - 1);
  BEGIN
    FOR c IN 0 TO g'length(2) - 1 LOOP
      v(c) := g(r, c);
    END LOOP;
    RETURN v;
  END FUNCTION row_of;

  FUNCTION flat_row (g : row_t) RETURN std_ulogic_vector IS
    VARIABLE v : std_ulogic_vector(0 TO g'length - 1);
  BEGIN
    FOR c IN 0 TO g'length - 1 LOOP
      v(c) := g(c);
    END LOOP;
    RETURN v;
  END FUNCTION flat_row;
END PACKAGE BODY row_sel_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;
USE work.row_sel_pkg.ALL;

ENTITY row_select_tb IS
END ENTITY row_select_tb;

ARCHITECTURE sim OF row_select_tb IS
  SIGNAL src : cell_t(0 TO 1, 0 TO 2) := (('1', '1', '0'), ('0', '1', '1'));
  SIGNAL dst : row_arr_t(0 TO 1) := (OTHERS => C_ZERO_ROW);
  SIGNAL row : std_ulogic_vector(0 TO 2);
BEGIN
  -- Concurrent element (whole-row) assigns with a function RHS: both
  -- the write landing and the re-trigger on src's change.
  dst(0) <= row_of(src, 1);
  dst(1) <= row_of(src, 0);

  stim : PROCESS IS
  BEGIN
    -- Swap the rows: dst(1) tracks src row 0, so 110 -> 011.
    WAIT FOR 5 ns;
    src <= (('0', '1', '1'), ('1', '1', '0'));
    WAIT;
  END PROCESS stim;

  check : PROCESS IS
  BEGIN
    WAIT FOR 2 ns;
    row <= flat_row(dst(1));
    WAIT FOR 0 ns;
    REPORT "ROW_READ=" & to_hstring(row);
    WAIT FOR 6 ns;
    row <= flat_row(dst(1));
    WAIT FOR 0 ns;
    REPORT "ROW_AFTER=" & to_hstring(row);
    finish(0);
  END PROCESS check;
END ARCHITECTURE sim;
