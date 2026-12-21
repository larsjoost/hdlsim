entity if_wait_until_vhd is
end entity;

architecture sim of if_wait_until_vhd is
  signal trig : bit := '0';
  signal sel : bit := '0';
  signal result : integer := 0;
begin
  stim : process
  begin
    wait for 10 ns;
    trig <= '1';
    wait;
  end process;

  main : process
  begin
    if sel = '0' then
      wait until trig = '1' for 40 ns - now;
      result <= 1;
    else
      wait for 20 ns;
      result <= 2;
    end if;
    wait for 1 ns;
    assert result = 1 and now = 11 ns
      report "FAIL VHDL conditional wait until"
      severity failure;
    std.env.finish;
  end process;
end architecture;
