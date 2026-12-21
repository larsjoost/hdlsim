entity now_basic is
end entity;

architecture sim of now_basic is
  signal stamp : time := 0 ns;
begin
  process
  begin
    wait for 10 ns;
    stamp <= now;
    assert now = 10 ns report "FAIL" severity failure;
    std.env.finish;
  end process;
end architecture;
