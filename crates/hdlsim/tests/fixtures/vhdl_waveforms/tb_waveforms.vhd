-- Probe: transport vs inertial assignment semantics. Inertial deletes
-- pending transactions at or after the new one's time; transport keeps
-- all. At t=8 ns a new '1'@12 ns must delete the pending '0'@15 ns on
-- the inertial signal but NOT on the transport signal.
-- Expected: P9=1 Q9=1 P14=1 Q14=1 P17=1 Q17=0
entity tb_transport is
end entity;

architecture sim of tb_transport is
  signal p : bit := '0';
  signal q : bit := '0';
begin
  drive : process
  begin
    p <= '1' after 5 ns;
    p <= '0' after 15 ns;
    q <= transport '1' after 5 ns;
    q <= transport '0' after 15 ns;
    wait for 8 ns;
    p <= '1' after 4 ns;
    q <= transport '1' after 4 ns;
    wait;
  end process;

  check : process
  begin
    wait for 9 ns;
    report "P9=" & bit'image(p);
    report "Q9=" & bit'image(q);
    wait for 5 ns;
    report "P14=" & bit'image(p);
    report "Q14=" & bit'image(q);
    wait for 3 ns;
    report "P17=" & bit'image(p);
    report "Q17=" & bit'image(q);
    wait;
  end process;
end architecture;
