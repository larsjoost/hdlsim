-- A procedure must write the enclosing process's variables directly
-- (LRM 1076-1993 8.4): every assignment to an uplevel variable inside a
-- procedure designator updates that variable before the procedure
-- returns, for every type — including 1-bit types like boolean.
--
-- Reference (Questa 2021.4):
--   R1: after uplevel write ok_v=false cnt_v=5
--   R2: after inout-param ok_v=false cnt_v=10
--   UPLEVEL_VAR_PASS; 0 errors.
--
-- hdlsim (main, 2026-12-22): R1 reads ok_v=true — the procedure's write
-- to the uplevel BOOLEAN variable is silently dropped, while the same
-- procedure's write to the uplevel INTEGER variable lands (cnt_v=5).
-- The out/inout-parameter path (R2) writes both correctly. A 1-bit
-- uplevel variable's write through the uplevel frame is lost, so any
-- vendor procedure that flags a verdict/seen/state boolean in its
-- enclosing process silently loses the update.
library ieee;
use ieee.std_logic_1164.all;

entity tb_proc_uplevel_var is
end entity tb_proc_uplevel_var;

architecture sim of tb_proc_uplevel_var is
begin
  p : process
    variable demo_v   : boolean := true;  -- the procedure's demo write target
    variable cnt_v    : integer := 0;
    variable verdict_v : boolean := true;

    procedure poke is
    begin
      demo_v := false;
      cnt_v := cnt_v + 5;
    end procedure;

    procedure poke_arg (some_v : out boolean; arg_v : inout integer) is
    begin
      some_v := false;
      arg_v := arg_v + 5;
    end procedure;
  begin
    poke;
    -- R1: both uplevel writes must have landed.
    if (not demo_v) and cnt_v = 5 then
      report "R1: after uplevel write ok_v=false cnt_v=5";
    else
      report "R1: after uplevel write ok_v=" & boolean'image(demo_v)
        & " cnt_v=" & integer'image(cnt_v) & " (WRONG)";
      verdict_v := false;
    end if;

    poke_arg(demo_v, cnt_v);
    -- R2: the explicit-parameter path must keep working.
    if (not demo_v) and cnt_v = 10 then
      report "R2: after inout-param ok_v=false cnt_v=10";
    else
      report "R2: after inout-param ok_v=" & boolean'image(demo_v)
        & " cnt_v=" & integer'image(cnt_v) & " (WRONG)";
      verdict_v := false;
    end if;

    if verdict_v then
      report "UPLEVEL_VAR_PASS";
    else
      report "UPLEVEL_VAR_FAIL" severity failure;
    end if;
    wait;
  end process;
end architecture sim;
