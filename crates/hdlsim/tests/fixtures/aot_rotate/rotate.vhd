entity rotate_vhd is
end entity;

architecture sim of rotate_vhd is
begin
  main : process
    variable a : unsigned(3 downto 0);
    variable r : unsigned(3 downto 0);
    variable bit1 : unsigned(0 downto 0);
    variable bitres : unsigned(0 downto 0);
    variable w : unsigned(63 downto 0);
    variable wres : unsigned(63 downto 0);
    variable wide : unsigned(64 downto 0);
  begin
    wide := (others => '0');
    a := "1001";
    r := a rol 1;
    assert r = "0011" report "FAIL rol1" severity failure;
    r := a ror 1;
    assert r = "1100" report "FAIL ror1" severity failure;
    r := a rol 4;
    assert r = "1001" report "FAIL rol4" severity failure;
    r := a ror 4;
    assert r = "1001" report "FAIL ror4" severity failure;
    r := a rol 5;
    assert r = "0011" report "FAIL rol5" severity failure;
    r := a ror 5;
    assert r = "1100" report "FAIL ror5" severity failure;
    r := a rol 3;
    assert r = "1100" report "FAIL rol3" severity failure;
    r := a ror 3;
    assert r = "0011" report "FAIL ror3" severity failure;
    bit1 := "1";
    bitres := bit1 rol 1;
    assert bitres = "1" report "FAIL bit rol" severity failure;
    bitres := bit1 ror 2;
    assert bitres = "1" report "FAIL bit ror" severity failure;
    w := x"8000000000000001";
    wres := w rol 64;
    assert wres = w report "FAIL rol64" severity failure;
    wres := w ror 64;
    assert wres = w report "FAIL ror64" severity failure;
    wres := w rol 65;
    assert wres = x"0000000000000003" report "FAIL rol65" severity failure;
    wres := w ror 65;
    assert wres = x"c000000000000000" report "FAIL ror65" severity failure;
    report "PASS rotate";
    std.env.finish;
  end process;
end architecture;
