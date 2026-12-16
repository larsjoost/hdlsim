library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity rom02 is
  port (
    addr  : in  std_logic_vector(3 downto 0);
    paddr : in  std_logic_vector(3 downto 0);
    dat   : out std_logic
  );
end entity;

architecture rtl of rom02 is
  type rom_t is array(0 to 15) of std_logic_vector(0 to 14);
  constant rom : rom_t := (
    0  => b"111_101_101_101_111",
    2  => b"111_001_111_100_111",
    7  => b"111_001_001_001_001",
    others => b"000_000_000_000_000"
  );
begin
  dat <= rom(to_integer(unsigned(addr)))(to_integer(unsigned(paddr)));
end architecture;
