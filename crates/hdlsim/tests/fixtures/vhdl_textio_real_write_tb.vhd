library ieee;
use ieee.std_logic_1164.all;
use std.textio.all;

entity tb is
end entity;

architecture sim of tb is
begin
  process
    variable l : line;
    variable r : real := 100.0;
  begin
    write(l, string'("pct="));
    write(l, r * 0.275);
    writeline(output, l);

    l := new string'("");
    write(l, string'("neg="));
    write(l, real(-2) * 1.25);
    writeline(output, l);

    -- The error-checker shape: a percentage computed from reals.
    l := new string'("");
    write(l, string'("err="));
    write(l, (0.9 * 100.0) / 3.0);
    writeline(output, l);
    wait;
  end process;
end architecture;
