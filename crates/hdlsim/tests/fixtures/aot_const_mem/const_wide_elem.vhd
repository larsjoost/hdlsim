library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

-- Const memory with 129-bit elements (>128). The lowering materializes
-- a __const_ memory signal and folds accesses into $const_idx calls over
-- a flat literal wider than 128 bits. AOT stores the base as chunked
-- data; static indices fold at compile time, dynamic indices use the
-- hdl_const_idx_wide helper. Only part-selects (<=128 bits) of wide
-- elements are supported; bare element reads fall back to the interpreter.
entity aot_const_wide_elem is
end entity;

architecture tb of aot_const_wide_elem is
    type wide_arr_t is array (natural range <>) of unsigned(128 downto 0);
    constant c_test_vector : wide_arr_t(0 to 3) := (others => (others => '0'));
begin
    process
        variable lo : unsigned(127 downto 0);
    begin
        -- Static index, static part-select (128 bits from 129-bit element)
        lo := c_test_vector(0)(127 downto 0);
        assert lo = (others => '0') report "FAIL elem0" severity failure;
        lo := c_test_vector(3)(127 downto 0);
        assert lo = (others => '0') report "FAIL elem3" severity failure;

        -- Dynamic index via loop with part-select
        for i in 0 to 3 loop
            lo := c_test_vector(i)(127 downto 0);
            assert lo = (others => '0') report "FAIL dyn" severity failure;
        end loop;

        -- Bit-select from wide element (Idx wrapper around $const_idx)
        assert c_test_vector(0)(128) = '0' report "FAIL bit128" severity failure;
        assert c_test_vector(1)(0) = '0' report "FAIL bit0" severity failure;

        report "PASS wide const elem";
        finish;
    end process;
end architecture;
