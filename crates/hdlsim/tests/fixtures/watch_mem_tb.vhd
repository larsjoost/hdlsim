-- Regression fixture for --watch on a memory-backed (array-of-vector)
-- signal: element writes bypass `set_sig`, so the whole-signal watch hook
-- never fired and `--watch arr` printed nothing. Element writes must print
-- `name(k) old->new` lines, and `--watch-deltas` snapshots must read the
-- whole-value view (the flat mirror is stale for mems).
library ieee;
use ieee.std_logic_1164.all;

entity watch_mem_tb is
end entity;

architecture sim of watch_mem_tb is
  type state_t is array (natural range <>) of std_logic_vector(0 downto 0);
  signal done_i : state_t(0 to 2) := (others => (others => '0'));
begin

  main : process
  begin
    wait for 10 ns;
    done_i(1) <= (others => '1');  -- element write, middle element
    wait for 10 ns;
    done_i(0) <= (others => '1');  -- element write, first element
    wait for 10 ns;
    wait;
  end process;

end architecture;
