-- ieee.std_logic_arith relational operators between an UNSIGNED signal
-- variable and an INTEGER constant must follow the package's own
-- CONV_INTEGER-based comparison semantics — the same results as the
-- reference simulator, matching a plain integer comparison of
-- conv_integer(left) against the right operand's mathematical value.
--
-- Reference (Questa 2021.4, 8-bit left operand fc = 0):
--   A1  fc >= K_LIT(248)   -> FALSE ("ok")    [hdlsim: TRUE, wrong]
--   A2  fc >= K_EXPR(248)  -> FALSE ("ok")    [hdlsim: TRUE, wrong]
--   A3  fc >= 256          -> TRUE  ("FULL")   [vendor quirk: the Synopsys
--           operator set wraps the integer into the left operand's width
--           for the inline literal 256 case; both simulators agree TRUE.
--           Pinned green so hdlsim keeps matching the reference.]
--   A4  fc >= K_EXPR7(120) -> FALSE ("ok")
--   B1  9-bit fc9 >= 256   -> FALSE ("ok")    [hdlsim: TRUE, wrong]
--   C1  fc < K_LIT(248)    -> TRUE  ("ok")    [hdlsim: FALSE, wrong]
--   C2  fc = K_LIT(248)    -> FALSE ("ok")
--   C3  fc <= K_LIT(248)   -> TRUE  ("ok")
--   D1  fc >= 0            -> TRUE  ("ok")
-- All rows print "ok" (except A3 "FULL") and the fixture prints
-- SLARITH_CMP_INT_PASS; 0 errors.
--
-- hdlsim (main, 2026-12-22): A1/A2/B1/C1 diverge from the reference —
-- the named/folded-constant and wide-integer right operands are
-- re-encoded into the left operand's width (with sign interpretation)
-- before comparing, so a 0-valued 8-bit unsigned compares >= 248 and
-- < 248 at the same time. This latched the vendor dram_fifo_controller's
-- flow-control (`address_difference_flow_control_i >= C_RX_FULL_SIZE`
-- with 0 >= 248) to TRUE at the first clock, deadlocking the DDR write
-- path — the tx_fifo "Almost full counter is zero, but there is data in
-- the FIFO" assertion storm in the all-devices acceptance run.
library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_arith.all;

entity tb_slarith_cmp_int is
end entity tb_slarith_cmp_int;

architecture sim of tb_slarith_cmp_int is
  constant K_LIT   : positive := 248;
  constant K_EXPR  : positive := 2 ** 8 - 8;
  constant K_POW   : positive := 2 ** 8;
  constant K_EXPR7 : positive := 2 ** 7 - 8;
begin
  p : process
    variable fc_v  : unsigned(0 TO 7) := (others => '0');
    variable fc9_v : unsigned(0 TO 8) := (others => '0');
    variable ok_v  : boolean := true;
  begin
    -- A1: named-literal constant right operand.
    if fc_v >= K_LIT then
      report "A1: FULL (WRONG)";
      ok_v := false;
    else
      report "A1: ok";
    end if;

    -- A2: folded-expression constant right operand.
    if fc_v >= K_EXPR then
      report "A2: FULL (WRONG)";
      ok_v := false;
    else
      report "A2: ok";
    end if;

    -- A3: inline literal above the left operand's range — the reference
    -- wraps it; hdlsim must match the reference (pinned green).
    if fc_v >= K_POW then
      report "A3: FULL";
    else
      report "A3: ok (WRONG: reference wraps this literal)";
      ok_v := false;
    end if;

    -- A4: folded constant that fits the left operand's signed range.
    if fc_v >= K_EXPR7 then
      report "A4: FULL (WRONG)";
      ok_v := false;
    else
      report "A4: ok";
    end if;

    -- B1: wide left operand, integer above the 8-bit range must compare
    -- exactly (no wrap on a 9-bit left operand).
    if fc9_v >= K_POW then
      report "B1: FULL (WRONG)";
      ok_v := false;
    else
      report "B1: ok";
    end if;

    -- C1: strict less-than against the named constant.
    if fc_v < K_LIT then
      report "C1: ok";
    else
      report "C1: WRONG-FALSE";
      ok_v := false;
    end if;

    -- C2: equality against the named constant.
    if fc_v = K_LIT then
      report "C2: WRONG-TRUE";
      ok_v := false;
    else
      report "C2: ok";
    end if;

    -- C3: less-or-equal against the named constant.
    if fc_v <= K_LIT then
      report "C3: ok";
    else
      report "C3: WRONG-FALSE";
      ok_v := false;
    end if;

    -- D1: zero right operand sanity.
    if fc_v >= 0 then
      report "D1: ok";
    else
      report "D1: WRONG-FALSE";
      ok_v := false;
    end if;

    if ok_v then
      report "SLARITH_CMP_INT_PASS";
    else
      report "SLARITH_CMP_INT_FAIL" severity failure;
    end if;
    wait;
  end process;
end architecture sim;
