LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY tb_arr_vec_elem IS
END ENTITY tb_arr_vec_elem;

ARCHITECTURE sim OF tb_arr_vec_elem IS
  TYPE vec_arr_t IS ARRAY (0 TO 2) OF std_ulogic_vector(31 DOWNTO 0);
  SIGNAL s  : vec_arr_t := (X"00000001", X"00000002", X"00000003");
  SIGNAL o0 : std_ulogic_vector(31 DOWNTO 0);
  SIGNAL o1 : std_ulogic_vector(31 DOWNTO 0);
BEGIN

  o0 <= s(1);

  PROCESS IS
    VARIABLE sh : vec_arr_t;
  BEGIN
    WAIT FOR 1 ns;
    sh := X"00000000" & s(0 TO 1);
    o1 <= sh(1);
    WAIT FOR 1 ns;
    IF o0 = X"00000002" AND s(2) = X"00000003" AND o1 = X"00000001" THEN
      REPORT "PROBE PASS" SEVERITY note;
    ELSE
      REPORT "PROBE FAIL" SEVERITY error;
    END IF;
    WAIT;
  END PROCESS;

END ARCHITECTURE;
