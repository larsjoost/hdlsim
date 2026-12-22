entity signed_wide_rotate_vhd is
end entity;

architecture sim of signed_wide_rotate_vhd is
begin
  main : process
    variable a65 : signed(64 downto 0);
    variable r65 : signed(64 downto 0);
    variable a128 : signed(127 downto 0);
    variable r128 : signed(127 downto 0);
    variable count : integer;
  begin
    a65 := x"18000000000000001";
    r65 := a65 rol 1;
    assert r65 = x"00000000000000003" report "FAIL signed rol65 one" severity failure;
    r65 := a65 ror 1;
    assert r65 = x"0c000000000000000" report "FAIL signed ror65 one" severity failure;
    r65 := a65 rol 64;
    assert r65 = x"08000000000000001" report "FAIL signed rol65 64" severity failure;
    count := 65;
    r65 := a65 rol count;
    assert r65 = x"00000000000000003" report "FAIL signed rol65 count" severity failure;
    a128 := x"80000000000000018000000000000001";
    r128 := a128 rol 1;
    assert r128 = x"00000000000000000000000000000003" report "FAIL signed rol128 one" severity failure;
    r128 := a128 ror 1;
    assert r128 = x"0000000000000000c000000000000000" report "FAIL signed ror128 one" severity failure;
    count := 64;
    r128 := a128 rol count;
    assert r128 = x"00000000000000008000000000000001" report "FAIL signed rol128 count" severity failure;
    report "PASS signed wide rotate";
    std.env.finish;
  end process;
end architecture;
