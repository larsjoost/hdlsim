entity wait_stale is
end entity;

architecture sim of wait_stale is
  signal trig : bit := '0';
  signal trig2 : bit := '0';
  signal phase : integer := 0;
begin
  stim : process
  begin
    wait for 10 ns;
    phase <= 1;
    wait for 10 ns;
    trig <= '1';
    phase <= 2;
    wait for 20 ns;
    phase <= 3;
    wait for 20 ns;
    trig2 <= '1';
    phase <= 4;
    wait;
  end process;

  main : process
  begin
    wait for 10 ns;
    wait until trig = '1' for 30 ns;
    assert phase = 2
      report "FAIL early edge wake"
      severity failure;
    wait until trig2 = '1' for 100 ns;
    assert phase = 4
      report "FAIL stale timeout resumed the second wait"
      severity failure;
    std.env.finish;
  end process;
end architecture;
