library ieee;
use ieee.std_logic_1164.all;

entity repro_case_qm is
  port (
    CLK        : in  std_logic;
    the_input  : in  std_logic_vector(2 downto 0);
    the_output : out std_logic_vector(1 downto 0)
  );
end entity;

architecture rtl of repro_case_qm is
begin
  process(CLK)
  begin
    if rising_edge(CLK) then
      the_output <= the_input(2 downto 1);
    end if;
  end process;
end architecture;
