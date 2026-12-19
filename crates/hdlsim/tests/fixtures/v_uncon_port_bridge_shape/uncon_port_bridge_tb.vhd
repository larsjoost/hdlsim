-- A port of an UNCONSTRAINED array type bound to a mem-backed
-- array-element actual gets a bridge sized and shaped from the
-- ACTUAL: the direction assigns must carry every bit and the
-- callee-side reads of the bridge must see the actual's dimensions
-- (LRM 1076-2008 4.6: a formal's subtype is taken from the actual's
-- when the formal is unconstrained).
--
-- Reference (Questa 2021.4, -2008):
--   ENT_ROW=2
--   DIR_ROW=2
--   ENT_ELEM='1'
--   DIR_ELEM='1'
-- Regressed: the hidden bridge was sized from the port's placeholder
-- declaration (1 bit) and copied the port's (empty) dimensions, so
-- every bit past the first truncated and inner row reads returned X.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;

PACKAGE bridge_pkg IS
  TYPE cell_t IS ARRAY (integer RANGE <>, integer RANGE <>) OF std_ulogic;
  SUBTYPE cell3x3_t IS cell_t(0 TO 2, 0 TO 2);
  TYPE cell_arr_t IS ARRAY (integer RANGE <>) OF cell3x3_t;

  CONSTANT C_ZERO_CELL : cell3x3_t := (OTHERS => (OTHERS => '0'));

  FUNCTION row_bits (g : cell_t; r : integer) RETURN std_ulogic_vector;
END PACKAGE bridge_pkg;

PACKAGE BODY bridge_pkg IS
  FUNCTION row_bits (g : cell_t; r : integer) RETURN std_ulogic_vector IS
    VARIABLE v : std_ulogic_vector(0 TO g'length(2) - 1);
  BEGIN
    FOR c IN 0 TO g'length(2) - 1 LOOP
      v(c) := g(r, c);
    END LOOP;
    RETURN v;
  END FUNCTION row_bits;
END PACKAGE BODY bridge_pkg;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE work.bridge_pkg.ALL;

-- Passes its 3x3 cell input through a clocked whole-array copy.
ENTITY cell_pipe IS
  PORT (
    a : IN cell_t;
    q : OUT cell_t
  );
END ENTITY cell_pipe;

ARCHITECTURE rtl OF cell_pipe IS
BEGIN
  PROCESS (a) IS
  BEGIN
    q <= a;
  END PROCESS;
END ARCHITECTURE rtl;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE std.env.ALL;
USE work.bridge_pkg.ALL;

ENTITY uncon_port_bridge_tb IS
END ENTITY uncon_port_bridge_tb;

ARCHITECTURE sim OF uncon_port_bridge_tb IS
  SIGNAL src : cell_t(0 TO 2, 0 TO 2) := (OTHERS => (OTHERS => '0'));
  SIGNAL arr : cell_arr_t(0 TO 1) := (OTHERS => C_ZERO_CELL);
  SIGNAL direct : cell_t(0 TO 2, 0 TO 2) := (OTHERS => (OTHERS => '0'));
BEGIN
  src(2, 1) <= '1'; -- row 2 = 001 (LSB-left layout in row_bits order)
  arr(1) <= src;
  direct <= src;

  u_pipe : ENTITY work.cell_pipe
    PORT MAP(a => arr(1), q => arr(0));

  check : PROCESS IS
  BEGIN
    WAIT FOR 2 ns;
    REPORT "ENT_ROW=" & to_hstring(row_bits(arr(0), 2));
    REPORT "DIR_ROW=" & to_hstring(row_bits(direct, 2));
    REPORT "ENT_ELEM=" & std_ulogic'image(arr(0)(2, 1));
    REPORT "DIR_ELEM=" & std_ulogic'image(direct(2, 1));
    finish(0);
  END PROCESS check;
END ARCHITECTURE sim;
