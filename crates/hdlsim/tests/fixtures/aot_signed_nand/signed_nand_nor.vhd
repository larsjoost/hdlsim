entity signed_nand_vhd is
end entity;

architecture sim of signed_nand_vhd is
begin
  main : process
    variable a : signed(3 downto 0);
    variable b : signed(3 downto 0);
    variable r : signed(3 downto 0);
  begin
    a := "1001";
    b := "0011";
    r := a nand b;
    assert r = "1110" report "FAIL nand" severity failure;
    r := a nor b;
    assert r = "0100" report "FAIL nor" severity failure;
    r := a xnor b;
    assert r = "0101" report "FAIL xnor" severity failure;
    report "PASS nand nor";
    std.env.finish;
  end process;
end architecture;
