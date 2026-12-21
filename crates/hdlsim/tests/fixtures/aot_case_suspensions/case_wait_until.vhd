entity case_wait_until_vhd is
end entity;

architecture sim of case_wait_until_vhd is
  signal sel : integer := 0;
  signal trig : bit := '0';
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
    case sel is
      when 0 =>
        wait until trig = '1';
        result <= 1;
      when others =>
        wait for 20 ns;
        result <= 2;
    end case;
    wait for 1 ns;
    assert result = 1 and now = 11 ns
      report "FAIL VHDL case wait until"
      severity failure;
    std.env.finish;
  end process;
end architecture;
