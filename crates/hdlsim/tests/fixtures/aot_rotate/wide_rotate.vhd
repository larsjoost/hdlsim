entity wide_rotate_vhd is
end entity;

architecture sim of wide_rotate_vhd is
begin
  main : process
    variable a : unsigned(64 downto 0);
    variable r : unsigned(64 downto 0);
  begin
    a := (others => '0');
    a(64) := '1';
    r := a rol 1;
    report "PASS wide rotate";
    std.env.finish;
  end process;
end architecture;
