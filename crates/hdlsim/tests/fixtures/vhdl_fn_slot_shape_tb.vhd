LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY tb_fn_slot_shape IS
END ENTITY tb_fn_slot_shape;

ARCHITECTURE sim OF tb_fn_slot_shape IS
  TYPE vec_arr_t IS ARRAY (0 TO 2) OF std_ulogic_vector(31 DOWNTO 0);
  SIGNAL a : vec_arr_t := (X"00000001", X"00000002", X"00000004");
  SIGNAL input : std_ulogic_vector(31 DOWNTO 0) := X"000000F0";
  SIGNAL o : std_ulogic_vector(31 DOWNTO 0);

  FUNCTION lead(pre : std_ulogic_vector(31 DOWNTO 0);
                acc : vec_arr_t) RETURN std_ulogic_vector IS
    VARIABLE r : std_ulogic_vector(31 DOWNTO 0) := pre;
  BEGIN
    FOR i IN acc'RANGE LOOP
      r := r OR acc(i);
    END LOOP;
    RETURN r;
  END FUNCTION;
BEGIN

  o <= lead(input, a);

  PROCESS IS
    VARIABLE sh : vec_arr_t;
  BEGIN
    WAIT FOR 1 ns;
    -- The array-of-vector signal must keep its 32-bit element width after
    -- the function call installs its slot widths (regression: the slot
    -- install clobbered sig_width for the aliased ids, so this concat
    -- produced 0-width elements).
    sh := input & a(0 TO 1);
    WAIT FOR 1 ns;
    IF o = X"000000F7" AND sh(1) = X"00000001" AND a(2) = X"00000004" THEN
      REPORT "PROBE PASS" SEVERITY note;
    ELSE
      REPORT "PROBE FAIL" SEVERITY error;
    END IF;
    WAIT;
  END PROCESS;

END ARCHITECTURE;
