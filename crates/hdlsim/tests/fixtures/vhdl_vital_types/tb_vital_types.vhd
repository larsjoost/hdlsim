-- Builtin ieee VITAL type packages: a vendor-style primitive package uses
-- `VitalTableSymbolType` constants and a 2-D `VitalStateTableType` constant,
-- then indexes the table (state-table symbols are the '/'..'S' subtype).
library ieee;
use ieee.std_logic_1164.all;
use ieee.vital_timing.all;
use ieee.vital_primitives.all;

package vital_demo_pkg is
  -- The table-symbol constants every VENDOR primitive package declares.
  constant L : VitalTableSymbolType := '0';
  constant H : VitalTableSymbolType := '1';
  constant x : VitalTableSymbolType := '-';
  constant S : VitalTableSymbolType := 'S';
  constant R : VitalTableSymbolType := '/';

  -- A 2-D state table: (2 inputs, 1 output) per row.
  constant demo_tab : VitalStateTableType := (
    ( L,  L,  L ),
    ( L,  H,  H ),
    ( H,  x,  S ));

  -- A board-level wrapper built on the table (what unisim_VPKG does).
  function demo_lookup(row : natural; col : natural) return VitalTableSymbolType;
end package vital_demo_pkg;

package body vital_demo_pkg is
  function demo_lookup(row : natural; col : natural) return VitalTableSymbolType is
  begin
    return demo_tab(row, col);
  end function;
end package body vital_demo_pkg;

library ieee;
use ieee.std_logic_1164.all;
use work.vital_demo_pkg.all;

entity tb_vital_types is
end entity tb_vital_types;

architecture sim of tb_vital_types is
  signal sym : VitalTableSymbolType;
begin
  p : process
    variable r0 : natural;
    variable r1 : natural;
    variable r2 : natural;
  begin
    sym := demo_lookup(0, 0);
    r0  := VitalTableSymbolType'pos(sym);
    sym := demo_lookup(1, 1);
    r1  := VitalTableSymbolType'pos(sym);
    sym := demo_lookup(2, 2);
    r2  := VitalTableSymbolType'pos(sym);
    report "vital table: pos(0,0)=" & integer'image(r0)
      & " pos(1,1)=" & integer'image(r1)
      & " pos(2,2)=" & integer'image(r2);
    -- '/' is the first enumeration literal (pos 0), '1' follows '0' (pos 18
    -- in the symbol list: '/','\','P','N','r','f','p','n','R','F','^','v',
    -- 'E','A','D','*','X','0','1',... so pos('0')=17, pos('1')=18, pos('S')=22.
    assert r0 = 17 and r1 = 18 and r2 = 22
      report "vital table symbols wrong" severity error;
    if r0 = 17 and r1 = 18 and r2 = 22 then
      report "PASS: vital table";
    end if;
    wait;
  end process;
end architecture sim;
