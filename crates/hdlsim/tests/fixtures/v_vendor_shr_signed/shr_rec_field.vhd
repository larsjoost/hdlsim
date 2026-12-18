-- Vendor SHR/SHL on a signed operand is an arithmetic shift: ieee
-- std_logic_arith's SHR(SIGNED, UNSIGNED) sign-fills; only the unsigned
-- overload zero-fills. The fixture drives a negative and a positive
-- fixed-point value through the delegating (signed, integer) overload
-- shape onto a record's signed field.
--
-- Questa 2021.4 (-2008) ground truth:
--   shr(rec.data,1) = -131072
--   shr(rec.data,1) pos = 131072

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

ENTITY shr_rec_field IS
END ENTITY shr_rec_field;

ARCHITECTURE sim OF shr_rec_field IS
  TYPE fixed_t IS RECORD
    data : signed(0 TO 19);
  END RECORD fixed_t;

  -- The delegating (signed, integer) overload shape: it forwards to
  -- ieee.std_logic_arith's (signed, unsigned) SHR, exactly like the
  -- vendor math packages' own shr helpers.
  FUNCTION SHR (arg : signed; count : integer) RETURN signed IS
  BEGIN
    RETURN SHR(arg, conv_unsigned(count, arg'length));
  END FUNCTION SHR;

  -- Fixed-point divide-by-2: shr on the record's signed field.
  FUNCTION half (l : fixed_t) RETURN fixed_t IS
    VARIABLE r : fixed_t;
  BEGIN
    r.data := SHR(l.data, 1);
    RETURN r;
  END FUNCTION half;

  SIGNAL neg  : fixed_t;
  SIGNAL pos  : fixed_t;
  SIGNAL negq : fixed_t;
  SIGNAL posq : fixed_t;
BEGIN
  neg.data <= conv_signed(-262144, 20);  -- -1.0 in 2^18 fixed point
  pos.data <= conv_signed(262144, 20);   -- +1.0

  negq <= half(neg);
  posq <= half(pos);

  PROCESS BEGIN
    WAIT FOR 1 ns;
    REPORT "shr(rec.data,1) = " & integer'image(conv_integer(negq.data));
    REPORT "shr(rec.data,1) pos = " & integer'image(conv_integer(posq.data));
    WAIT;
  END PROCESS;
END ARCHITECTURE sim;
