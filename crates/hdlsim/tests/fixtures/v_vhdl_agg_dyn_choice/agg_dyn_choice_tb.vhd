-- Array aggregates may use DYNAMIC index choices. LRM 1076-1993 7.3.2.2 /
-- 1076-2008 9.3.3: in an array aggregate the choices may be any expression
-- of the index subtype; local staticness is only required when the aggregate
-- must determine the subtype itself (e.g. an unconstrained context). When
-- the target subtype is constrained — here by the variable declaration —
-- a choice may be a formal parameter, a local variable, or an arbitrary
-- expression evaluated at run time.
--
-- This shape occurs constantly in vendor VHDL: sizing tables built as
-- (addr_width => '1', OTHERS => '0') inside parameter functions.
--
-- Bug being pinned (found running the memory_component all-devices tb,
-- which died at t=0 with `C_ADDR_WIDTH = 0 is not larger than zero` in
-- three instances): hdlsim evaluates an aggregate element whose index
-- choice is non-static as if the OTHERS choice covered it — the '1' never
-- lands and the whole aggregate reads as zero. Static index choices and
-- dynamic VALUES on static choices work; every non-static CHOICE drops.
--
-- Questa 2021.4 ground truth (`vcom` + `vsim -c "run 1ns; quit -f"`, fresh
-- dir): `R1 literal idx = 256`, `R2 param idx = 256`, `R3 local idx = 256`,
-- `R4 expr idx = 256`, `R5 dyn value = 256`, exit 0, 0 compile errors.
-- hdlsim today prints 0 for R2/R3/R4 (R1/R5 pass).

LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.std_logic_arith.ALL;

ENTITY agg_dyn_choice_tb IS
END ENTITY agg_dyn_choice_tb;

ARCHITECTURE sim OF agg_dyn_choice_tb IS

  -- R2: the choice is the enclosing function's formal parameter.
  FUNCTION bit_at_param (
    CONSTANT idx : INTEGER)
    RETURN NATURAL IS
    VARIABLE bits : UNSIGNED(30 DOWNTO 0);
  BEGIN
    bits := (idx => '1', OTHERS => '0');
    RETURN conv_integer(bits);
  END FUNCTION;

  -- R3: the choice is a local variable.
  FUNCTION bit_at_local (
    CONSTANT idx : INTEGER)
    RETURN NATURAL IS
    VARIABLE bits : UNSIGNED(30 DOWNTO 0);
    VARIABLE pos  : INTEGER;
  BEGIN
    pos  := idx;
    bits := (pos => '1', OTHERS => '0');
    RETURN conv_integer(bits);
  END FUNCTION;

  -- R4: the choice is an arbitrary expression.
  FUNCTION bit_at_expr (
    CONSTANT idx : INTEGER)
    RETURN NATURAL IS
    VARIABLE bits : UNSIGNED(30 DOWNTO 0);
  BEGIN
    bits := (idx + 0 => '1', OTHERS => '0');
    RETURN conv_integer(bits);
  END FUNCTION;

  -- R5 (control): dynamic VALUE on a static choice must keep working.
  FUNCTION dyn_value_on_static (
    CONSTANT bitval : INTEGER)
    RETURN NATURAL IS
    VARIABLE bits : UNSIGNED(30 DOWNTO 0);
  BEGIN
    bits := (8 => conv_std_logic_vector(bitval, 1)(0), OTHERS => '0');
    RETURN conv_integer(bits);
  END FUNCTION;

BEGIN

  PROCESS IS
    VARIABLE lit : UNSIGNED(30 DOWNTO 0);  -- R1: static choice, control
  BEGIN
    lit := (8 => '1', OTHERS => '0');
    REPORT "R1 literal idx = " & integer'image(conv_integer(lit));
    REPORT "R2 param idx = " & integer'image(bit_at_param(8));
    REPORT "R3 local idx = " & integer'image(bit_at_local(8));
    REPORT "R4 expr idx = " & integer'image(bit_at_expr(8));
    REPORT "R5 dyn value = " & integer'image(dyn_value_on_static(1));
    REPORT "DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE sim;
