entity signed_wide_rotate_vhd is
end entity;

architecture sim of signed_wide_rotate_vhd is
begin
  main : process
    variable a : signed(64 downto 0);
    variable r : signed(64 downto 0);
  begin
    a := (others => '0');
    a(0) := '1';
    r := a rol 1;
    assert r = 2 report "FAIL signed wide rotate" severity failure;
    report "PASS signed wide rotate fallback";
    std.env.finish;
  end process;
end architecture;
