-- A concurrent function-call signal assignment evaluates once at
-- initialization and once per event on the signals it reads — never per
-- delta cycle (invented names, fresh from IEEE 1076-1993/2008 concurrent
-- statement semantics).
--
-- Rule: a concurrent signal assignment is equivalent to a process
-- containing the assignment and a final WAIT ON the signals it reads.
-- The function executes once in the process's initial run and once per
-- event on those signals; activity on unrelated signals of the same
-- architecture must not re-run it. Function side effects (REPORT) make
-- the evaluation count observable, and the count is deterministic.
--
-- Expected (Questa 2021.4): exactly one "CALL A" evaluation (args never
-- change), exactly two "CALL B" evaluations (initial + the one event on
-- a2_s), then Q1=7, Q2=8, CONCURRENT_CALL_EVAL_DONE.
--
-- hdlsim currently re-evaluates the concurrent call on unrelated delta
-- activity: the A call runs several times with identical arguments and
-- the B call runs on every delta in addition to its event.
--
-- Census context: a floating-point atan2 unit's debug checker drives
-- `q_test_i <= arctan(b_test_i, a_test_i)` concurrently; during the t=0
-- initialization storm hdlsim re-evaluates it on every delta (hundreds of
-- calls with unchanged arguments), so the design's own zero-guard assert
-- fires ~470 times where the reference simulator fires it once.
LIBRARY ieee;
USE ieee.std_logic_1164.ALL;
USE ieee.numeric_std.ALL;

ENTITY concurrent_call_eval IS
END ENTITY concurrent_call_eval;

ARCHITECTURE sim OF concurrent_call_eval IS

  FUNCTION count_f (
    x   : std_ulogic_vector(7 DOWNTO 0);
    y   : std_ulogic_vector(7 DOWNTO 0);
    tag : string)
    RETURN integer IS
  BEGIN
    REPORT "CALL " & tag
           & " x=" & integer'image(to_integer(unsigned(x)))
           & " y=" & integer'image(to_integer(unsigned(y)));
    RETURN to_integer(unsigned(x)) + to_integer(unsigned(y));
  END FUNCTION count_f;

  SIGNAL a_s  : std_ulogic_vector(7 DOWNTO 0) := x"03";
  SIGNAL b_s  : std_ulogic_vector(7 DOWNTO 0) := x"04";
  SIGNAL a2_s : std_ulogic_vector(7 DOWNTO 0) := x"03";
  SIGNAL q_i  : integer;
  SIGNAL q2_i : integer;

  SIGNAL c_s : std_ulogic := '0';
  SIGNAL d_s : std_ulogic := '0';

BEGIN

  q_i  <= count_f(a_s, b_s, "A");
  q2_i <= count_f(a2_s, b_s, "B");

  storm : PROCESS
  BEGIN
    -- Unrelated delta activity at t=0: c_s/d_s toggle; neither is read by
    -- either concurrent call.
    c_s <= '1';
    d_s <= c_s;
    c_s <= '0';
    d_s <= c_s;

    WAIT FOR 2 ns;
    -- The one genuine event for the second call.
    a2_s <= x"05";

    WAIT FOR 2 ns;
    -- More unrelated delta activity at t=4 ns.
    c_s <= '1';
    d_s <= c_s;
    c_s <= '0';
    d_s <= c_s;

    WAIT FOR 6 ns;
    REPORT "Q1=" & integer'image(q_i);
    REPORT "Q2=" & integer'image(q2_i);
    REPORT "CONCURRENT_CALL_EVAL_DONE";
    WAIT;
  END PROCESS;

END ARCHITECTURE sim;
