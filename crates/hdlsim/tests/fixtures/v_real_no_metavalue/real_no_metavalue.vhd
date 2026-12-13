-- A REAL value never carries a metavalue: real'image is always numeric
-- and every REAL equals itself (invented names, fresh from IEEE
-- 1076-1993/2008 scalar type semantics).
--
-- Rule: type REAL is a purely numeric scalar type — it has no metavalues.
-- Whatever numeric value an expression produces (including one computed
-- from operands whose bits are unknown), the resulting REAL is a number:
-- real'image of it is a decimal string (never 'x'), and a REAL compares
-- equal to itself. The numeric result of computing from unknown operand
-- bits is implementation-defined, but a metavalue on a REAL is not —
-- there is no such value.
--
-- Expected (Questa 2021.4, all rows passing): R1img=0.000000e+00,
-- R2=true, R3img=0.000000e+00, R4=true, R5img=0.000000e+00, R6=true,
-- R7=true, R8=true, REAL_NO_METAVALUE_DONE.
--
-- hdlsim currently attaches its internal unknown flag to the REAL itself
-- when the value is computed from x-carrying operands: real'image prints
-- 'x' (R1img/R3img/R5img — hence R2img/R4img/R5img must not read 'x') and
-- the value compares unequal to itself (R2/R4), for variables, signals
-- and through a REAL IN port alike. Controls: the same conversion of a
-- fully defined record is numeric and self-equal (R6/R7), and an
-- integer-to-REAL conversion is numeric (R8).
--
-- Census context: a floating-point atan2 unit's debug checker feeds
-- conv_real of an uninitialized float record through REAL signals into a
-- two-argument arctan; under hdlsim the arguments print 'x' and a
-- zero-guard built on REAL equality misfires on every debug sample,
-- while the reference simulator produces numeric values and reports the
-- zero-sample case exactly once.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY real_no_metavalue_probe IS
END ENTITY real_no_metavalue_probe;

ARCHITECTURE sim OF real_no_metavalue_probe IS

  TYPE item_t IS RECORD
    mnt : std_ulogic_vector(23 DOWNTO 0);
    exp : std_ulogic_vector(7 DOWNTO 0);
  END RECORD;

  -- mnt = 0xAAAAAA = 11184810, exp = 0x84 = 132:
  -- 11184810 * 2**(132 - 150) = 42.666656494140625
  CONSTANT C_DEFINED_ITEM : item_t :=
    item_t'(mnt => x"AAAAAA", exp => x"84");
  CONSTANT C_DEFINED_VALUE : real := 11184810.0 * (2.0 ** (132 - 150));

  -- The design-shaped conversion: slv fields -> integer arithmetic -> real.
  FUNCTION conv_item (
    item : item_t)
    RETURN real IS
  BEGIN
    RETURN real(to_integer(unsigned(item.mnt)))
           * (2.0 ** (to_integer(unsigned(item.exp)) - 150));
  END FUNCTION conv_item;

  -- Uninitialized record: every bit unknown.
  SIGNAL item_i : item_t;
  SIGNAL r_s    : real;

  SIGNAL rp_o : real;
  SIGNAL done : boolean := false;

  COMPONENT passthrough IS
    PORT (
      a : IN real;
      q : OUT real);
  END COMPONENT;

BEGIN

  r_s <= conv_item(item_i);

  dut : passthrough
    PORT MAP (a => r_s, q => rp_o);

  chk : PROCESS
    VARIABLE r_v : real;
  BEGIN
    WAIT FOR 1 ns;

    r_v := conv_item(item_i);
    REPORT "R1img=" & real'image(r_v);

    IF r_v = r_v THEN
      REPORT "R2=true";
    ELSE
      REPORT "R2=false (a REAL compared unequal to itself)";
    END IF;

    REPORT "R3img=" & real'image(r_s);

    IF r_s = r_s THEN
      REPORT "R4=true";
    ELSE
      REPORT "R4=false (a REAL signal compared unequal to itself)";
    END IF;

    REPORT "R5img=" & real'image(rp_o);

    -- Controls: defined operands produce numeric, self-equal REALs.
    IF ABS(conv_item(C_DEFINED_ITEM) - C_DEFINED_VALUE) < 1.0e-6 THEN
      REPORT "R6=true";
    ELSE
      REPORT "R6=false got real'image="
             & real'image(conv_item(C_DEFINED_ITEM));
    END IF;

    IF conv_item(C_DEFINED_ITEM) = conv_item(C_DEFINED_ITEM) THEN
      REPORT "R7=true";
    ELSE
      REPORT "R7=false";
    END IF;

    IF real(7) = 7.0 THEN
      REPORT "R8=true";
    ELSE
      REPORT "R8=false got real'image=" & real'image(real(7));
    END IF;

    REPORT "REAL_NO_METAVALUE_DONE";
    done <= true;
    WAIT;
  END PROCESS;

END ARCHITECTURE sim;

ENTITY passthrough IS
  PORT (
    a : IN real;
    q : OUT real);
END ENTITY passthrough;

ARCHITECTURE sim OF passthrough IS
BEGIN
  q <= a;
END ARCHITECTURE sim;
