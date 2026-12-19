-- 'left / 'right on a shape-bound (unconstrained) subprogram formal must
-- follow the ACTUAL's range direction at each call (LRM 1076-2008 5.2.1:
-- the attribute takes the actual's constraint), not a fixed ascending
-- convention. A downto-ranged actual gives left=hi/right=lo; an
-- upto-ranged actual gives left=lo/right=hi. The formal's element count
-- comes from the actual's width in both cases.
--
-- Reference (Questa 2021.4, -2008):
--   F_D: right=0 left=8 len=9
--   F_U: right=8 left=0 len=9
--   DONE
--
-- Regressed: the formal's dimension-attribute fold mapped left->low and
-- right->high without the direction remap, so a downto actual reported
-- the ascending bounds and every reader walking the formal's range with
-- index weights mirrored its result.

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

PACKAGE form_dir_pkg IS
  -- Two's-complement read over the formal's own range: element weights
  -- from the distance to 'right, sign from 'left. Only correct when
  -- 'left/'right follow the actual's direction.
  FUNCTION dir_read (a : signed) RETURN integer;
END PACKAGE;

PACKAGE BODY form_dir_pkg IS
  FUNCTION dir_read (a : signed) RETURN integer IS
    VARIABLE v : integer := 0;
  BEGIN
    REPORT "F_" & integer'image(a'length) & ": right=" &
           integer'image(a'right) & " left=" & integer'image(a'left) &
           " len=" & integer'image(a'length);
    FOR i IN a'range LOOP
      IF a(i) = '1' THEN
        v := v + 2 ** (abs(i - a'right));
      END IF;
    END LOOP;
    IF a(a'left) = '1' THEN
      v := v - 2 ** a'length;
    END IF;
    RETURN v;
  END FUNCTION;
END PACKAGE BODY;

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;
USE work.form_dir_pkg.ALL;

ENTITY form_dir_tb IS
END ENTITY;

ARCHITECTURE sim OF form_dir_tb IS
  SIGNAL r_d : signed(8 DOWNTO 0) := "110000100";  -- -124
  SIGNAL r_u : signed(0 TO 8)    := "110000100";  -- -124 (same value)
BEGIN
  PROCESS
  BEGIN
    REPORT "F_D=" & integer'image(dir_read(r_d));
    REPORT "F_U=" & integer'image(dir_read(r_u));
    REPORT "DONE";
    WAIT;
  END PROCESS;
END ARCHITECTURE;
