entity for_wait_until_vhd is
end entity;

architecture sim of for_wait_until_vhd is
  signal trig : bit := '0';
  signal result : integer := 0;
begin
  stim : process
  begin
    wait for 10 ns;
    trig <= '1';
    wait for 10 ns;
    trig <= '0';
    wait for 10 ns;
    trig <= '1';
    wait;
  end process;

  main : process
  begin
    for i in 0 to 1 loop
      wait until trig = '1';
      result <= result + 1;
    end loop;
    wait for 1 ns;
    assert result = 2 and now = 31 ns
      report "FAIL VHDL for wait until"
      severity failure;
    std.env.finish;
  end process;
end architecture;
