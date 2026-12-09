-- Regression fixture for `hdlsim run --optimise`: a live clocked path
-- (clk -> q, with q observed by a report) plus dead weight -- a signal
-- only a dead process drives (`dead`), a signal nothing references
-- (`unused`), and a probe target that survives only when watched
-- (`probe_me`).
library ieee;
use ieee.std_logic_1164.all;

entity optimise_tb is
end entity;

architecture sim of optimise_tb is
  signal clk      : std_logic := '0';
  signal q        : std_logic := '0';
  signal dead     : std_logic := '0';    -- driven by dead_mon only, never read
  signal unused   : std_logic := '0';    -- never referenced at all
  signal probe_me : std_logic := '0';    -- never referenced; kept when watched
begin

  clk_gen : process
    variable n : integer := 0;
  begin
    clk <= not clk;
    n := n + 1;
    if n = 20 then
      wait;                             -- no more events after t=95 ns
    end if;
    wait for 5 ns;
  end process;

  main : process
  begin
    wait until clk = '1';
    q <= not q;
    wait until clk = '1';
    q <= not q;
    wait for 20 ns;
    report "done q=" & std_logic'image(q);
    wait;
  end process;

  dead_mon : process (clk)
  begin
    dead <= not dead;                    -- drives only a dead signal
  end process;

end architecture;
