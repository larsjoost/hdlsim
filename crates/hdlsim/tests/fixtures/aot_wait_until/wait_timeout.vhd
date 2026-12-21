entity wait_timeout is
end entity;

architecture sim of wait_timeout is
  signal idle : bit := '0';
  signal phase : integer := 0;
  signal timeout : time := 20 ns;
begin
  stim : process
  begin
    wait for 10 ns;
    phase <= 1;
    wait for 20 ns;
    phase <= 2;
    wait for 10 ns;
    phase <= 3;
    wait;
  end process;

  main : process
  begin
    wait for 10 ns;
    timeout <= 50 ns;
    wait until idle = '1' for timeout;
    assert phase = 1
      report "FAIL wait timeout"
      severity failure;
    std.env.finish;
  end process;
end architecture;
