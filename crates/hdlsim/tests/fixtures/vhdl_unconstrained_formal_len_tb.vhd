LIBRARY ieee;
USE ieee.std_logic_1164.ALL;

ENTITY tb_unconstrained_formal_len IS
END ENTITY tb_unconstrained_formal_len;

ARCHITECTURE sim OF tb_unconstrained_formal_len IS
  SIGNAL a12 : std_ulogic_vector(0 TO 11) := "000000000000";
  SIGNAL l1  : natural;
  SIGNAL l2  : natural;

  -- An unconstrained formal's subtype is inferred from the actual: the
  -- frame value must keep the actual's width so `'length` inside the
  -- function reports the actual's element count (regression: the frame
  -- padded the value up to the declared slot width, so `'length` read 32).
  FUNCTION len_of(data : std_ulogic_vector) RETURN natural IS
    VARIABLE n : natural := 0;
  BEGIN
    n := data'length;
    RETURN n;
  END FUNCTION;

  FUNCTION len_slice(data : std_ulogic_vector) RETURN natural IS
    VARIABLE n : natural := 0;
  BEGIN
    -- Same property driving a dynamic slice: the range must fit the
    -- actual, not the declared slot width.
    FOR i IN 0 TO data'length - 1 LOOP
      n := n + 1;
    END LOOP;
    RETURN n;
  END FUNCTION;
BEGIN

  l1 <= len_of(a12);
  l2 <= len_slice(a12);

  PROCESS IS
  BEGIN
    WAIT FOR 1 ns;
    IF l1 = 12 AND l2 = 12 THEN
      REPORT "PROBE PASS" SEVERITY note;
    ELSE
      REPORT "PROBE FAIL" SEVERITY error;
    END IF;
    WAIT;
  END PROCESS;

END ARCHITECTURE;
