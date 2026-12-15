library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity tb_rec_subtype is
end entity;

architecture sim of tb_rec_subtype is
  type t_config is record
    param_a : std_logic_vector;
    param_b : std_logic_vector;
  end record;
  constant s_config : t_config(param_a(31 downto 0), param_b(31 downto 0)) :=
    (std_logic_vector(to_unsigned(34, 32)), std_logic_vector(to_unsigned(55, 32)));
begin
  process
  begin
    wait for 1 ns;
    assert s_config.param_a = std_logic_vector(to_unsigned(34, 32))
      report "FAIL param_a=" & integer'image(to_integer(unsigned(s_config.param_a)))
      severity failure;
    assert s_config.param_b = std_logic_vector(to_unsigned(55, 32))
      report "FAIL param_b=" & integer'image(to_integer(unsigned(s_config.param_b)))
      severity failure;
    report "PASS: vhdl record subtype constraint";
    wait;
  end process;
end architecture;
