entity assert_dynamic_slice is
end entity;

architecture sim of assert_dynamic_slice is
begin
  process
    variable msg : string(1 to 7);
  begin
    msg := "dynamic";
    assert false report msg(2 to 4) severity note;
    report "PASS assert dynamic slice";
    std.env.finish;
  end process;
end architecture;
