-- Discriminator for the 2-D element defect: the same writes as
-- settle_probe, but inline in the process (no signal parameter,
-- no procedure). If this reads correctly while settle_probe reads
-- X, the defect is the 2-D signal-parameter write path; if this
-- also reads X, the 2-D element read/write path is broken generally.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY settle_direct IS
END ENTITY;

ARCHITECTURE sim OF settle_direct IS
  TYPE mat_t IS ARRAY (0 TO 1, 0 TO 3) OF std_ulogic;
  SIGNAL mat : mat_t;
  SIGNAL src : std_ulogic_vector(3 DOWNTO 0) := "0101";
  SHARED VARIABLE fires : natural := 0;
BEGIN
  wr : PROCESS (src, mat)
  BEGIN
    fires := fires + 1;
    IF fires > 5 THEN
      REPORT "process re-fired >5 times with no value change" SEVERITY failure;
    END IF;
    FOR r IN 0 TO 1 LOOP
      FOR c IN 0 TO 3 LOOP
        mat(r, c) <= src(c);
      END LOOP;
    END LOOP;
  END PROCESS;

  stim : PROCESS
    VARIABLE s : std_ulogic;
  BEGIN
    WAIT FOR 5 ns;
    s := mat(0, 0);
    REPORT "AT5 mat(0,0)=" & to_string(s);
    WAIT FOR 15 ns;
    src <= "1010";
    WAIT FOR 5 ns;
    s := mat(1, 1);
    REPORT "AT25 mat(1,1)=" & to_string(s) & " fires=" & natural'image(fires);
    WAIT;
  END PROCESS;
END ARCHITECTURE;
