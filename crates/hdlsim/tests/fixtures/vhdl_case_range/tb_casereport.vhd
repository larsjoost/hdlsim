-- Probe: report statements inside case branches (in a plain process,
-- no procedure) must execute; range choices must match.
-- Expected: W1=A W2=B W3=C
entity tb_casereport is
end entity;

architecture sim of tb_casereport is
begin
  process
    variable x : integer := 2;
  begin
    case x is
      when 0 =>
        report "W1=A";
      when 1 to 3 =>
        report "W2=B";
      when others =>
        report "W3=C";
    end case;
    wait;
  end process;
end architecture;
