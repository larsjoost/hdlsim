library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

-- Sub-component holding a large constant array. When flattened, the
-- hidden __const_ memory signal gets a hierarchical name like
-- "tb.uut.__const_c_lut", so the __const_ prefix is NOT at the start
-- of the full flat name.
entity lut_holder is
    port (
        idx    : in  natural range 0 to 19;
        result : out unsigned(7 downto 0)
    );
end entity;

architecture rtl of lut_holder is
    type byte_arr_t is array (natural range <>) of unsigned(7 downto 0);
    -- 8 bits * 20 elements = 160 bits total flat width (>128).
    constant c_lut : byte_arr_t(0 to 19) := (
        x"00", x"11", x"22", x"33", x"44", x"55", x"66", x"77", x"88", x"99",
        x"AA", x"BB", x"CC", x"DD", x"EE", x"FF", x"01", x"23", x"45", x"67"
    );
begin
    result <= c_lut(idx);
end architecture;

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_const_mem_hier is
end entity;

architecture tb of aot_const_mem_hier is
    signal idx    : natural range 0 to 19 := 0;
    signal result : unsigned(7 downto 0);
begin
    uut : entity work.lut_holder
        port map (idx => idx, result => result);

    process
    begin
        wait for 1 ns;
        assert result = x"00" report "FAIL idx 0" severity failure;
        idx <= 5;
        wait for 1 ns;
        assert result = x"55" report "FAIL idx 5" severity failure;
        idx <= 10;
        wait for 1 ns;
        assert result = x"AA" report "FAIL idx 10" severity failure;
        idx <= 15;
        wait for 1 ns;
        assert result = x"FF" report "FAIL idx 15" severity failure;
        idx <= 19;
        wait for 1 ns;
        assert result = x"67" report "FAIL idx 19" severity failure;
        report "PASS hierarchical const array";
        finish;
    end process;
end architecture;
