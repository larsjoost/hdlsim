-- Testbench for the Xilinx UNISIM `unisim_VPKG.vhd` package (corpus
-- `vhdl/unisim_VPKG.vhd`, library `unisim`): exercises the package's
-- functions at simulation time. The `IEEE_dummy.VITAL_*` packages it uses
-- come from the fixture's `ieee_dummy/` dir (minimal stubs, like Vivado's
-- mapping of IEEE_dummy onto its bundled VITAL packages).
library ieee;
use ieee.std_logic_1164.all;
library unisim;
use unisim.vpkg.all;

entity tb_vpkg is
end entity;

architecture sim of tb_vpkg is
  signal slv : std_logic_vector(7 downto 0) := "10110010";
begin
  process
    variable t : string(1 to 8);
  begin
    assert SLV_TO_INT(slv) = 178 report "SLV_TO_INT wrong" severity error;
    assert ADDR_IS_VALID(slv) report "ADDR_IS_VALID wrong" severity error;
    t := SLV_TO_STR(slv);
    assert t = "10110010" report "SLV_TO_STR wrong: " & t severity error;
    assert t'length = 8 and t'low = 1 and t'high = 8
      report "string attributes wrong" severity error;
    assert HEX_TO_SLV16("A5F0") = x"A5F0" report "HEX_TO_SLV16 wrong" severity error;
    assert HEX_TO_SLV32("00FF00FF") = x"00FF00FF" report "HEX_TO_SLV32 wrong" severity error;
    assert DECODE_ADDR4("1111") = 15 report "DECODE_ADDR4 wrong" severity error;
    assert DECODE_ADDR5("10000") = 16 report "DECODE_ADDR5 wrong" severity error;
    assert SLV_TO_HEX(slv, 2) = "b2" report "SLV_TO_HEX wrong: " & SLV_TO_HEX(slv, 2) severity error;
    report "PASS: unisim vpkg functions";
    std.env.finish(0);
  end process;
end architecture;
