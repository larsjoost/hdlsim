-- A process sensitive to a signal it assigns must settle when the
-- assigned values stop changing: an event is a VALUE change (LRM 11.3
-- / VHDL-2008 15.5.2), not a scheduled assignment. Element-wise
-- updates through a procedure that rewrites every element with the
-- same value produce no event on the second pass, so the process runs
-- exactly twice (once at t=0 initialization, once after the first
-- value change) and the simulation settles.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY settle_probe IS
END ENTITY;

ARCHITECTURE sim OF settle_probe IS
  TYPE row_t IS ARRAY (0 TO 3) OF std_ulogic;
  TYPE mat_t IS ARRAY (0 TO 1, 0 TO 3) OF std_ulogic;

  SIGNAL mat : mat_t;
  SIGNAL src : std_ulogic_vector(3 DOWNTO 0) := "0101";
  SIGNAL vec : std_ulogic_vector(3 DOWNTO 0);

  -- The writer mirrors the LRM shape under test: sensitive to mat,
  -- assigns every element of mat every activation, through a
  -- procedure (signal parameter), same values after the first pass.
  PROCEDURE fill (
    SIGNAL m : INOUT mat_t;
    v        : IN    row_t) IS
  BEGIN
    FOR r IN 0 TO 1 LOOP
      FOR c IN 0 TO 3 LOOP
        m(r, c) <= v(c);
      END LOOP;
    END LOOP;
  END PROCEDURE;

  SHARED VARIABLE fires : natural := 0;
BEGIN
  wr : PROCESS (src, mat)
    VARIABLE v : row_t;
  BEGIN
    fires := fires + 1;
    IF fires > 5 THEN
      REPORT "process re-fired >5 times with no value change" SEVERITY failure;
    END IF;
    FOR c IN 0 TO 3 LOOP
      v(c) := src(c);
    END LOOP;
    fill(mat, v);
    vec <= src;
  END PROCESS;

  -- A second source change at 20 ns must restart the cycle cleanly:
  -- two more fires (value change on src, then no-op re-check).
  stim : PROCESS
    VARIABLE s : row_t;
  BEGIN
    WAIT FOR 5 ns;
    REPORT "AT5 row0(0,0)=" & to_string(mat(0, 0));
    WAIT FOR 15 ns;
    src <= "1010";
    WAIT FOR 5 ns;
    FOR c IN 0 TO 3 LOOP
      s(c) := mat(0, c);
    END LOOP;
    REPORT "AT25 row0=" & to_string(s) & " vec=" & to_string(vec);
    WAIT FOR 15 ns;
    FOR c IN 0 TO 3 LOOP
      s(c) := mat(1, c);
    END LOOP;
    REPORT "FINAL row1=" & to_string(s) & " fires=" & natural'image(fires);
    WAIT; -- end of stimulus; simulation ends when no events remain
  END PROCESS;
END ARCHITECTURE;
