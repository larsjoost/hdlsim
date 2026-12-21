entity wait_timeout_only is
end entity;

architecture sim of wait_timeout_only is
  signal phase : integer := 0;
  signal timeout : time := 20 ns;
begin
  stim : process
  begin
    wait for 10 ns;
    phase <= 1;
    wait for 20 ns;
    phase <= 2;
    wait;
  end process;

  main : process
  begin
    wait for 10 ns;
    timeout <= 50 ns;
    wait for timeout;
    assert phase = 1
      report "FAIL timeout-only wait"
      severity failure;
    std.env.finish;
  end process;
end architecture;
