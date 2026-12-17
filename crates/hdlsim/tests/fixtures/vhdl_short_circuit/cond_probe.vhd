-- LRM 1076 §8.1: predefined `and`/`or` on BOOLEAN/BIT operands are
-- short-circuit control forms — the right operand is not evaluated when
-- the left decides the result. Two concurrent-assign conditions carry a
-- side-effecting impure function (report) in the right operand:
--   o_skip : left is definitively FALSE for the whole run -> the function
--            body must never execute (zero report lines)
--   o_eval : left is FALSE at t=0 and TRUE from t=1 ns -> the function
--            body must execute at least once and the selected value must
--            equal the function's return
-- Reference behavior (Questa 2021.4): o_skip's function is never called;
-- o_eval's is called after the enable.

library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_unsigned.all;

entity cond_probe is end entity;

architecture sim of cond_probe is
  signal skip_en : std_logic := '0';
  signal eval_en : std_logic := '0';
  signal val     : std_logic_vector(7 downto 0) := "00000010";
  signal o_skip, o_eval : std_logic_vector(7 downto 0);

  impure function peek_skip return std_logic_vector is
  begin
    report "peek_skip body";
    return val;
  end function;

  impure function peek_eval return std_logic_vector is
  begin
    report "peek_eval body";
    return val;
  end function;

begin
  o_skip <= "00000000" when skip_en = '1' and peek_skip = "00000010" else "00000000";
  o_eval <= peek_eval when eval_en = '1' and val = "00000010" else "00000000";

  process begin
    wait for 1 ns;
    eval_en <= '1';
    wait for 1 ns;
    wait;
  end process;

  checker : process
  begin
    wait for 5 ns;
    report "o_skip=" & to_string(o_skip);
    report "o_eval=" & to_string(o_eval);
    if o_eval = "00000010" then
      report "PASS";
    else
      report "FAIL selected value";
    end if;
    wait;
  end process;
end architecture;
