library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use std.env.all;

entity conversion_test is
end entity;

architecture tb of conversion_test is
    signal u : unsigned(7 downto 0) := x"F9";
    signal s : signed(7 downto 0) := x"F9";
    signal u4 : unsigned(3 downto 0) := x"F";
    signal u64 : unsigned(63 downto 0) := x"FFFFFFFFFFFFFFFF";
    signal s64 : signed(63 downto 0) := x"FFFFFFFFFFFFFFFF";
    signal u16 : unsigned(15 downto 0);
    signal i : integer;
begin
    u16 <= resize(u, 16);
    i <= to_integer(s);
    process
        variable uv : unsigned(15 downto 0);
        variable sv : signed(15 downto 0);
        variable uv128 : unsigned(127 downto 0);
        variable sv128 : signed(127 downto 0);
    begin
        wait for 1 ns;
        assert to_integer(u) = 249 report "FAIL to_integer unsigned" severity failure;
        assert to_integer(s) = -7 report "FAIL to_integer signed" severity failure;
        uv := resize(u, 16);
        assert uv = x"00F9" report "FAIL resize unsigned extend" severity failure;
        sv := resize(s, 16);
        assert sv = x"FFF9" report "FAIL resize signed extend" severity failure;
        uv := to_unsigned(3, 16);
        assert uv = x"0003" report "FAIL to_unsigned" severity failure;
        sv := to_signed(-3, 16);
        assert sv = x"FFFD" report "FAIL to_signed" severity failure;
        assert to_integer(resize(s, 4)) = -7 report "FAIL resize truncation" severity failure;
        assert to_integer(u4) = 15 report "FAIL to_integer narrow unsigned" severity failure;
        assert to_integer(s + 1) = -6 report "FAIL to_integer expression" severity failure;
        uv128 := resize(u64, 128);
        assert uv128 = x"0000000000000000FFFFFFFFFFFFFFFF" report "FAIL wide unsigned extend" severity failure;
        sv128 := resize(s64, 128);
        assert sv128 = x"FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF" report "FAIL wide signed extend" severity failure;
        sv128 := to_signed(-3, 128);
        assert sv128 = x"FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFD" report "FAIL wide to_signed" severity failure;
        assert to_integer(resize(s64, 32)) = -1 report "FAIL wide signed truncate" severity failure;
        assert to_integer(resize(u64, 16)) = 65535 report "FAIL wide unsigned truncate" severity failure;
        assert u16 = x"00F9" report "FAIL concurrent resize" severity failure;
        assert i = -7 report "FAIL concurrent to_integer" severity failure;
        finish;
    end process;
end architecture;
