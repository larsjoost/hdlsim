library ieee;
use ieee.std_logic_1164.all;

package view04_pkg is
  type channel_t is record
    data  : std_logic_vector(7 downto 0);
    valid : std_logic;
    ready : std_logic;
  end record;

  type tx_array_t is array(1 to 2) of channel_t;

  type bus_t is record
    tx : tx_array_t;
    rx : channel_t;
  end record;
end package;
