entity assert_literal_resize is
end entity;

architecture sim of assert_literal_resize is
begin
  process
    variable cond : boolean;
  begin
    cond := false;
    assert cond report "literal" severity note;
    report "PASS assert literal resize";
    std.env.finish;
  end process;
end architecture;
