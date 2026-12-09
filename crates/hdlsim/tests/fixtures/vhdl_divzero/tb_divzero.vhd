-- Probe: integer division by zero must abort the run with an error —
-- statements after the fault must not execute.
-- Expected: BEFORE prints; neither Q= nor AFTER prints (fatal).
entity tb_divzero is
end entity;

architecture sim of tb_divzero is
begin
  process
    variable z : integer := 0;
  begin
    report "BEFORE";
    report "Q=" & integer'image(7 / z);
    report "AFTER";
    wait;
  end process;
end architecture;
