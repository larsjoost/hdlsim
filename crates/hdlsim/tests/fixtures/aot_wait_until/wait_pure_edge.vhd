entity wait_pure_edge is
end entity;

architecture sim of wait_pure_edge is
  signal clk : bit := '0';
  signal phase : integer := 0;
begin
  stim : process
  begin
    wait for 10 ns;
    clk <= '1';
    phase <= 1;
    wait for 10 ns;
    clk <= '0';
    phase <= 2;
    wait for 10 ns;
    clk <= '1';
    phase <= 3;
    wait;
  end process;

  main : process
  begin
    wait until rising_edge(clk);
    assert phase = 1
      report "FAIL first pure edge wait"
      severity failure;
    wait until rising_edge(clk);
    assert phase = 3
      report "FAIL second pure edge wait"
      severity failure;
    std.env.finish;
  end process;
end architecture;
