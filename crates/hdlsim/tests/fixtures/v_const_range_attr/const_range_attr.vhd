-- Attribute 'range on a constant vector must yield the full index range
-- (invented names, fresh from IEEE 1076.6/1076-1993 attribute rules).
--
-- Rule: for a constant object N of an array subtype with index range
-- 0 TO 18 (or 18 DOWNTO 0), the attribute N'range is the same discrete
-- range as the subtype (a 19-element range), and a loop
-- `FOR i IN N'range LOOP ... N(i) ...` must visit all 19 elements.
-- N'length must be 19 and direct indexing N(i) must return the element
-- at index i for every i in that range.
--
-- Expected (Questa 2021.4, all rows): R1=true R2=true R3=true R4=true
-- R5=true R6=true R7=true R8=true R9=true R10=true RANGE_COMP_DONE.
--
-- hdlsim currently evaluates 'range of a CONSTANT vector as a
-- single-element range, so an inline 'range loop sees only one element:
-- R9 prints 262144 (element 0 only) instead of 312049, R10 prints 0
-- instead of 123456, R3 (a downto-range formal inside a function)
-- prints 1 instead of 312049, and R4 prints 0 instead of 104857.
-- Controls: R1/R2 (an ascending-range formal inside a function) and
-- R5-R8 (explicit bounds, 'length, direct indexing) are correct.
-- Census context: a hyperbolic-CORDIC design builds each
-- pipeline stage's rotation constant by iterating 'range over a
-- conv_signed constant of an integer(ARCTANH(...)) expression; with only
-- element 0 visible every stage constant degenerates and the square-root
-- CORDIC diverges from the reference simulator on every sample.
LIBRARY ieee;
USE ieee.math_real.ALL;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

ENTITY const_range_attr IS
END ENTITY const_range_attr;

ARCHITECTURE sim OF const_range_attr IS

  -- integer(ARCTANH(0.5)/MATH_PI*2**24) = 2933489
  CONSTANT C_PHASE_NUM : integer := integer(ARCTANH(0.5) / MATH_PI * (2.0 ** 24));
  CONSTANT C_LIT_NUM   : integer := 123456;

  -- conv_signed(2933489, 19) assigned into a 0-to-18 subtype: element 0
  -- is the most significant bit, element 18 the least significant.
  CONSTANT C_UP_SGN : signed(0 TO 18) := conv_signed(C_PHASE_NUM, 19);
  CONSTANT C_UP_LIT : signed(0 TO 18) := conv_signed(C_LIT_NUM, 19);
  CONSTANT C_DN_SGN : signed(18 DOWNTO 0) := conv_signed(C_PHASE_NUM, 19);
  CONSTANT C_UP_SLV : std_logic_vector(0 TO 18) := "0011001100110011001";

  -- Sum bits(i)*2**(18-i) over the given ascending index range.
  FUNCTION acc_up (
    c : signed)
    RETURN integer IS
    VARIABLE v : integer := 0;
  BEGIN
    FOR i IN c'range LOOP
      IF c(i) = '1' THEN
        v := v + 2 ** (c'length - 1 - i);
      END IF;
    END LOOP;
    RETURN v;
  END FUNCTION acc_up;

  -- Sum bits(i)*2**i over the given descending index range.
  FUNCTION acc_dn (
    c : signed)
    RETURN integer IS
    VARIABLE v : integer := 0;
  BEGIN
    FOR i IN c'range LOOP
      IF c(i) = '1' THEN
        v := v + 2 ** i;
      END IF;
    END LOOP;
    RETURN v;
  END FUNCTION acc_dn;

BEGIN

  main : PROCESS
    VARIABLE v : integer := 0;
  BEGIN
    REPORT "C_PHASE_NUM=" & integer'image(C_PHASE_NUM);

    -- Red rows: 'range on a constant vector must cover all elements.
    -- R9/R10 are the design's exact shape: an inline 'range loop over a
    -- conv_signed constant of a math_real-composed / literal integer.
    REPORT "R1=" & boolean'image(acc_up(C_UP_SGN) = 312049);
    REPORT "R2=" & boolean'image(acc_up(C_UP_LIT) = 123456);
    REPORT "R3=" & boolean'image(acc_dn(C_DN_SGN) = 312049);
    v := 0;
    FOR i IN C_UP_SLV'range LOOP
      IF C_UP_SLV(i) = '1' THEN
        v := v + 2 ** (18 - i);
      END IF;
    END LOOP;
    REPORT "R4=" & boolean'image(v = 104857);
    v := 0;
    FOR i IN C_UP_SGN'range LOOP
      IF C_UP_SGN(i) = '1' THEN
        v := v + 2 ** (18 - i);
      END IF;
    END LOOP;
    REPORT "R9=" & boolean'image(v = 312049);
    v := 0;
    FOR i IN C_UP_LIT'range LOOP
      IF C_UP_LIT(i) = '1' THEN
        v := v + 2 ** (18 - i);
      END IF;
    END LOOP;
    REPORT "R10=" & boolean'image(v = 123456);

    -- Verified-clean controls.
    v := 0;
    FOR i IN 0 TO 18 LOOP
      IF C_UP_SGN(i) = '1' THEN
        v := v + 2 ** (18 - i);
      END IF;
    END LOOP;
    REPORT "R5=" & boolean'image(v = 312049);
    REPORT "R6=" & boolean'image(C_UP_SGN'length = 19);
    REPORT "R7=" & boolean'image(C_UP_SGN(0) = '1' AND C_UP_SGN(18) = '1');
    v := 0;
    FOR i IN 18 DOWNTO 0 LOOP
      IF C_DN_SGN(i) = '1' THEN
        v := v + 2 ** i;
      END IF;
    END LOOP;
    REPORT "R8=" & boolean'image(v = 312049);

    REPORT "RANGE_COMP_DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE sim;
