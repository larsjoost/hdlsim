-- conv_signed over a record-field slice of an unsigned field must
-- zero-extend: the field's declared signedness answers, not the
-- slice's set MSB. conv_float's value path depends on it.
LIBRARY ieee;
USE ieee.std_logic_1164.all;
USE ieee.std_logic_arith.all;

ENTITY tb_convs_field IS
END ENTITY;

ARCHITECTURE sim OF tb_convs_field IS
  TYPE rec_t IS RECORD
    sign     : std_ulogic;
    mantissa : unsigned(0 TO 23);
  END RECORD;
  SIGNAL q : signed(0 TO 31);
  SIGNAL ok : boolean := false;
BEGIN
  PROCESS
    VARIABLE v : rec_t;
  BEGIN
    -- ascending field + ascending slice (the design's own shape):
    -- Questa 2021_4 gives 131064 (0x1FFF8, slice MSB set) for this
    -- exact fixture; the old sign-extend fallback gave -8
    v.sign     := '0';
    v.mantissa := x"FFFC00";
    q <= conv_signed(v.mantissa(0 TO 16), 32);
    WAIT FOR 1 ns;
    IF conv_integer(q) /= 131064 THEN
      REPORT "FAIL: conv_signed(field slice) = " & integer'image(conv_integer(q))
           & " (expected 131064)" SEVERITY error;
    ELSE
      REPORT "PASS: conv_signed(field slice) zero-extends";
    END IF;
    ok <= true;
    WAIT;
  END PROCESS;
END ARCHITECTURE;
