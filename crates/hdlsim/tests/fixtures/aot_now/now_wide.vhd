entity now_wide is
end entity;

architecture sim of now_wide is
  signal stamp : time := 0 ns;
begin
  process
  begin
    wait for 30 ms;
    stamp <= now;
    assert now = 30 ms
      report "FAIL wide now"
      severity failure;
    wait for 1 ns;
    assert stamp = 30 ms
      report "FAIL wide now assignment"
      severity failure;
    std.env.finish;
  end process;
end architecture;
