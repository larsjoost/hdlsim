entity too_wide_rotate_vhd is
end entity;

architecture sim of too_wide_rotate_vhd is
begin
  main : process
    variable a : unsigned(64 downto 0);
    variable b : unsigned(64 downto 0);
    variable r : unsigned(64 downto 0);
  begin
    a := (others => '0');
    b := (others => '0');
    b(0) := '1';
    r := (a & b) rol 1;
    assert r = 2 report "FAIL too wide rotate" severity failure;
    report "PASS too wide rotate fallback";
    std.env.finish;
  end process;
end architecture;
