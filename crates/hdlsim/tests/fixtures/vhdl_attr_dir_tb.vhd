-- 'right/'left must follow the declared range's direction (LRM 1076
-- 16.2.2): an ascending (0 TO n) range has 'right = n, not 0. The
-- attribute-bound slice w(0 TO w'right - 1) is the high end of w.
LIBRARY ieee;
USE ieee.std_logic_1164.all;

ENTITY tb_attr_dir IS
END ENTITY;

ARCHITECTURE sim OF tb_attr_dir IS
  SIGNAL done : boolean := false;
BEGIN
  PROCESS
    VARIABLE w    : signed(0 TO 11) := "111111111111";
    VARIABLE top  : signed(0 TO 10);
    VARIABLE dsc  : signed(11 DOWNTO 0) := "111111111111";
    VARIABLE hi   : signed(10 DOWNTO 0);
  BEGIN
    -- ascending w: 'right = 11, so the slice is the high 11 bits (0x7FF)
    top := w(0 TO w'right - 1);
    IF to_hstring(top) /= "7FF" THEN
      REPORT "FAIL: ascending 'right slice = " & to_hstring(top) & " (expected 7FF)" SEVERITY error;
    ELSE
      REPORT "PASS: ascending 'right slice = " & to_hstring(top);
    END IF;
    -- 'left/'right values themselves, both directions
    IF integer'image(w'right) /= "11" OR integer'image(w'left) /= "0"
       OR integer'image(dsc'right) /= "0" OR integer'image(dsc'left) /= "11" THEN
      REPORT "FAIL: w'right=" & integer'image(w'right) & " w'left=" & integer'image(w'left)
           & " dsc'right=" & integer'image(dsc'right) & " dsc'left=" & integer'image(dsc'left) SEVERITY error;
    ELSE
      REPORT "PASS: 'left/'right follow both directions";
    END IF;
    -- descending dsc: 'left = 11, so the slice is the high 11 bits too
    hi := dsc(dsc'left DOWNTO dsc'left - 10);
    IF to_hstring(hi) /= "7FF" THEN
      REPORT "FAIL: descending 'left slice = " & to_hstring(hi) & " (expected 7FF)" SEVERITY error;
    ELSE
      REPORT "PASS: descending 'left slice = " & to_hstring(hi);
    END IF;
    done <= true;
    WAIT;
  END PROCESS;
END ARCHITECTURE;
