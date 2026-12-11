-- Fixture for --no-abort-on-failure: two severity-failure asserts with a
-- marker report after each. Default behavior stops at the first failure
-- (AFTER_FIRST/AFTER_SECOND never print); --no-abort-on-failure must reach
-- AFTER_SECOND while still exiting 1 with both failures counted.
library ieee;
use std.env.all;

entity tb_no_abort is
end entity;

architecture sim of tb_no_abort is
begin
  process
  begin
    wait for 1 ns;
    assert false report "FIRST_FAIL" severity failure;
    report "AFTER_FIRST";
    wait for 1 ns;
    assert false report "SECOND_FAIL" severity failure;
    report "AFTER_SECOND";
    std.env.finish;
    wait;
  end process;
end architecture;
