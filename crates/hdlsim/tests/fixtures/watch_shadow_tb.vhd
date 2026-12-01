-- Regression fixture for --watch name precedence: a top-level signal whose
-- name also exists one level down inside the instantiated unit. The
-- unqualified --watch name must arm the top-level signal only, not fan out
-- to every instance's internal signal of the same name.

entity shadow_probe is
end entity;

architecture rtl of shadow_probe is
  signal done : bit := '0';
begin

  finisher : process
  begin
    wait for 10 ns;
    done <= '1';
    wait;
  end process;

end architecture;

entity watch_shadow_tb is
end entity;

architecture sim of watch_shadow_tb is
  signal done : bit := '0';
  signal clk  : bit := '0';
begin

  dut : entity work.shadow_probe;

  drive : process
  begin
    clk <= not clk after 5 ns;
    wait for 30 ns;
  end process;

end architecture;
