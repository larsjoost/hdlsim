-- A generate-context element slice whose bounds go through an integer
-- variable seeded from the generate constant (`arr(i)(lo_v to lo_v + 31)`)
-- must lower as a slice over the element — not as a slice over the bound
-- variable with the element select demoted into a bound slot.
library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_arith.all;
use std.env.all;

entity tb_depgen is
end entity;

architecture sim of tb_depgen is
  constant G_MAX_SHIFT : natural := 16;

  type data_array_t is array (natural range <>) of
    std_ulogic_vector(0 to 4*G_MAX_SHIFT - 1);

  signal data_array_i : data_array_t(0 to 2);
  signal trigger_i    : std_ulogic := '0';
begin
  g : for i in 0 to 2 generate
    process (trigger_i)
      variable lo_v : integer;
    begin
      lo_v := i * G_MAX_SHIFT;
      data_array_i(i) <= (others => '0');
      data_array_i(i)(lo_v to lo_v + 2*G_MAX_SHIFT - 1)
        <= conv_unsigned(16#11111111# * (i+1), 2*G_MAX_SHIFT);
    end process;
  end generate;

  process
  begin
    wait for 2 ns;
    assert to_hstring(data_array_i(0)) = "1111111100000000"
      report "g0 deposit missing" severity error;
    assert to_hstring(data_array_i(1)) = "0000222222220000"
      report "g1 deposit missing" severity error;
    assert to_hstring(data_array_i(2)) = "0000000033333333"
      report "g2 deposit missing" severity error;
    report "PASS: generate variable-bound deposit";
    std.env.finish;
    wait;
  end process;
end architecture;
