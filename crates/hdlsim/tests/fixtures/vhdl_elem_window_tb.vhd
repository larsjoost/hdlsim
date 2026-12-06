-- A slice over one element of a memory-backed array of constrained
-- ascending vectors must index the ELEMENT's value layout: element k of an
-- ascending (0 to W-1) element is value bit W-1-k, so the window
-- (16 to 47) of a 64-bit element covers value bits [47..16] and the
-- windows (0 to 31) / (32 to 63) land in the element's high / low halves.
-- An LSB-placed (descending-container) mapping mirrors them.
library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_arith.all;
use std.env.all;

entity tb_elemwin is
end entity;

architecture sim of tb_elemwin is
  type data_array_t is array (natural range <>) of
    std_ulogic_vector(0 to 63);

  signal data_array_i : data_array_t(0 to 2);
begin
  process
  begin
    data_array_i(0) <= (others => '0');
    data_array_i(1) <= (others => '0');
    data_array_i(2) <= (others => '0');
    data_array_i(0)(0 to 31) <= conv_unsigned(16#11111111#, 32);
    data_array_i(1)(16 to 47) <= conv_unsigned(16#22222222#, 32);
    data_array_i(2)(32 to 63) <= conv_unsigned(16#33333333#, 32);
    wait for 2 ns;
    assert to_hstring(data_array_i(0)) = "1111111100000000"
      report "window (0 to 31) mirrored" severity error;
    assert to_hstring(data_array_i(1)) = "0000222222220000"
      report "window (16 to 47) misplaced" severity error;
    assert to_hstring(data_array_i(2)) = "0000000033333333"
      report "window (32 to 63) mirrored" severity error;
    report "PASS: element window placement";
    std.env.finish;
    wait;
  end process;
end architecture;
