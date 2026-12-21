entity now_timeout is
end entity;

architecture sim of now_timeout is
  signal idle : bit := '0';
begin
  process
  begin
    wait for 10 ns;
    wait until idle = '1' for 40 ns - now;
    assert now = 40 ns
      report "FAIL dynamic now timeout"
      severity failure;
    std.env.finish;
  end process;
end architecture;
