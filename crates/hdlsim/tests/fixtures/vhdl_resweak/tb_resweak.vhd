-- Probe: std_logic multi-driver resolution must follow the LRM table at
-- its edges ('H'/'L' dominating, 'W' weakness, X-vs-0 fights).
-- Expected: R1='0' R2='1' R3='X' R4='L' R5='H' R6='W'
library ieee;
use ieee.std_logic_1164.all;

entity tb_resweak is
end entity;

architecture sim of tb_resweak is
  signal d0 : std_logic;
  signal d1 : std_logic;
  signal dx : std_logic;
  signal dl : std_logic;
  signal dh : std_logic;
  signal dw : std_logic;
begin
  d0 <= '0';
  d0 <= 'H';                       -- 0 wins over weak H
  d1 <= 'L';
  d1 <= '1';                       -- 1 wins over weak L
  dx <= 'X';
  dx <= 'H';                       -- X wins over weak H
  dl <= 'L';
  dl <= 'Z';                       -- L survives Z
  dh <= 'H';
  dh <= 'Z';                       -- H survives Z
  dw <= 'W';
  dw <= 'Z';                       -- W survives Z
  process
  begin
    wait for 1 ns;
    report "R1=" & std_logic'image(d0);
    report "R2=" & std_logic'image(d1);
    report "R3=" & std_logic'image(dx);
    report "R4=" & std_logic'image(dl);
    report "R5=" & std_logic'image(dh);
    report "R6=" & std_logic'image(dw);
    wait;
  end process;
end architecture;
