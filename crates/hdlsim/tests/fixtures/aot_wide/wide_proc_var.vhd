library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity aot_wide_proc_var is
end entity;

architecture tb of aot_wide_proc_var is
begin
    process
        -- 8192-bit process variable: lowered to hidden signal __p0_var_l
        -- with mem=None, width=8192. AOT stores it as chunked Vec<u64>.
        -- Only constant part-select/bit-select access is supported.
        variable l : unsigned(8191 downto 0) := (others => '0');
        variable b : unsigned(7 downto 0);
    begin
        -- Part-select writes at various chunk boundaries
        l(7 downto 0) := x"AA";
        l(255 downto 248) := x"55";
        l(4095 downto 4088) := x"FF";
        l(8191 downto 8184) := x"01";
        wait for 1 ns;

        b := l(7 downto 0);
        assert b = x"AA" report "FAIL low byte" severity failure;
        b := l(255 downto 248);
        assert b = x"55" report "FAIL byte 31" severity failure;
        b := l(4095 downto 4088);
        assert b = x"FF" report "FAIL byte 511" severity failure;
        b := l(8191 downto 8184);
        assert b = x"01" report "FAIL top byte" severity failure;

        -- Bit-select read/write across chunk boundaries
        l(63) := '1';
        l(64) := '1';
        l(127) := '1';
        wait for 1 ns;
        assert l(63) = '1' report "FAIL bit 63" severity failure;
        assert l(64) = '1' report "FAIL bit 64" severity failure;
        assert l(127) = '1' report "FAIL bit 127" severity failure;
        assert l(62) = '0' report "FAIL bit 62" severity failure;
        assert l(65) = '0' report "FAIL bit 65" severity failure;

        -- Cross-chunk part-select: bits 60..67 span chunks 0 and 1
        l(67 downto 60) := x"A5";
        wait for 1 ns;
        b := l(67 downto 60);
        assert b = x"A5" report "FAIL cross-chunk select" severity failure;

        -- 16-bit cross-chunk select: bits 120..135 span chunks 1 and 2
        l(135 downto 120) := x"BEEF";
        wait for 1 ns;
        assert l(135 downto 120) = x"BEEF" report "FAIL 16-bit cross-chunk" severity failure;

        report "PASS wide proc var";
        finish;
    end process;
end architecture;
