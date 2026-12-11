-- Shift-function semantics probe (invented names, fresh from the standards).
-- Input bit pattern "110000100" (9 bits, either range direction) = -124.
--
-- Rule (Synopsys ieee.std_logic_arith): SHR(ARG : SIGNED; COUNT : UNSIGNED)
-- is an ARITHMETIC shift right - the sign bit is replicated into the
-- vacated positions - and it is range-direction agnostic (the element
-- sequence is shifted, leftmost element first).
-- Rule (IEEE 1076.3 ieee.numeric_std): SHIFT_RIGHT(ARG : SIGNED; COUNT :
-- NATURAL) is likewise arithmetic for a signed operand.
-- Rule (Synopsys ieee.std_logic_arith): SHR of an UNSIGNED operand is a
-- logical shift (zero fill); SHL of a SIGNED operand zero-fills on the
-- right and drops bits shifted out of the left end.
--
-- Expected (Questa 2021.4, all rows): R1=-31 R2=-31 R3=-31 R4=97 R5=16.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

PACKAGE shr_matrix_pkg IS
  FUNCTION shr_via_delegate (a : signed; c : integer) RETURN signed;
  FUNCTION to_i (a : signed) RETURN integer;
  FUNCTION to_i (a : unsigned) RETURN integer;
END PACKAGE;

PACKAGE BODY shr_matrix_pkg IS
  -- Direction-agnostic two's-complement reader: sign at a'left, element
  -- weight by distance from a'right (valid for both TO and DOWNTO ranges).
  FUNCTION to_i (a : signed) RETURN integer IS
    VARIABLE v : integer := 0;
  BEGIN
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

  FUNCTION to_i (a : unsigned) RETURN integer IS
    VARIABLE v : integer := 0;
  BEGIN
    FOR i IN a'range LOOP
      IF a(i) = '1' THEN
        v := v + 2 ** (abs(i - a'right));
      END IF;
    END LOOP;
    RETURN v;
  END FUNCTION;

  -- The vendor-package delegating shape: a (signed, integer) wrapper whose
  -- body calls the (signed, unsigned-count) overload.
  FUNCTION shr_via_delegate (a : signed; c : integer) RETURN signed IS
  BEGIN
    RETURN SHR(a, conv_unsigned(c, a'length));
  END FUNCTION;
END PACKAGE BODY;

ENTITY shr_signed_downto IS
END ENTITY;

ARCHITECTURE tb OF shr_signed_downto IS
  SIGNAL r_delegate : signed(8 DOWNTO 0);
  SIGNAL r_unsigned : unsigned(8 DOWNTO 0);
  SIGNAL r_shl      : signed(8 DOWNTO 0);
BEGIN
  PROCESS
    VARIABLE a9 : signed(8 DOWNTO 0) := "110000100";   -- -124
    VARIABLE u9 : unsigned(8 DOWNTO 0) := "110000100"; -- 388
  BEGIN
    r_delegate <= shr_via_delegate(a9, 2);
    r_unsigned <= SHR(u9, conv_unsigned(2, 9));
    r_shl      <= SHL(a9, conv_unsigned(2, 9));
    WAIT FOR 1 ns;
    REPORT "R1=" & integer'image(to_i(r_delegate));
    REPORT "R4=" & integer'image(to_i(r_unsigned));
    REPORT "R5=" & integer'image(to_i(r_shl));
    REPORT "SHIFT_MATRIX_DONE";
    WAIT;
  END PROCESS;
END ARCHITECTURE;

ENTITY shr_signed_upto IS
END ENTITY;

ARCHITECTURE tb OF shr_signed_upto IS
  SIGNAL r_delegate : signed(0 TO 8);
BEGIN
  PROCESS
    VARIABLE a9 : signed(0 TO 8) := "110000100"; -- -124, same sequence
  BEGIN
    r_delegate <= shr_via_delegate(a9, 2);
    WAIT FOR 1 ns;
    REPORT "R2=" & integer'image(to_i(r_delegate));
    REPORT "SHIFT_MATRIX_DONE";
    WAIT;
  END PROCESS;
END ARCHITECTURE;

-- numeric_std SHIFT_RIGHT on SIGNED is arithmetic (IEEE 1076.3).
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY shr_signed_numeric_std IS
END ENTITY;

ARCHITECTURE tb OF shr_signed_numeric_std IS
  SIGNAL r_shift_right : signed(8 DOWNTO 0);
BEGIN
  PROCESS
    VARIABLE a9 : signed(8 DOWNTO 0) := "110000100"; -- -124
  BEGIN
    r_shift_right <= SHIFT_RIGHT(a9, 2);
    WAIT FOR 1 ns;
    REPORT "R3=" & integer'image(to_integer(r_shift_right));
    REPORT "SHIFT_MATRIX_DONE";
    WAIT;
  END PROCESS;
END ARCHITECTURE;
