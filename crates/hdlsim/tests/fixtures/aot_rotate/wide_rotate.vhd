entity wide_rotate_vhd is
end entity;

architecture sim of wide_rotate_vhd is
begin
  main : process
    variable a65 : unsigned(64 downto 0);
    variable r65 : unsigned(64 downto 0);
    variable a128 : unsigned(127 downto 0);
    variable r128 : unsigned(127 downto 0);
  begin
    a65 := x"10000000000000001";
    r65 := a65 rol 1;
    assert r65 = x"00000000000000002" report "FAIL wide rol65 one" severity failure;
    r65 := a65 ror 1;
    assert r65 = x"08000000000000000" report "FAIL wide ror65 one" severity failure;
    r65 := a65 rol 64;
    assert r65 = x"00000000000000001" report "FAIL wide rol65 64" severity failure;
    r65 := a65 rol 65;
    assert r65 = x"00000000000000002" report "FAIL wide rol65 65" severity failure;
    a128 := x"80000000000000010000000000000001";
    r128 := a128 rol 1;
    assert r128 = x"00000000000000000000000000000002" report "FAIL wide rol128 one" severity failure;
    r128 := a128 ror 1;
    assert r128 = x"00000000000000008000000000000000" report "FAIL wide ror128 one" severity failure;
    r128 := a128 rol 64;
    assert r128 = x"00000000000000000000000000000001" report "FAIL wide rol128 64" severity failure;
    report "PASS wide rotate";
    std.env.finish;
  end process;
end architecture;
