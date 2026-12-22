entity assert_dynamic_msg is
end entity;

architecture sim of assert_dynamic_msg is
begin
  process
    variable msg : string(1 to 7);
    variable cond : boolean;
  begin
    msg := "dynamic";
    cond := false;
    assert cond report msg severity note;
    cond := true;
    assert cond report msg severity note;
    report "PASS assert dynamic";
    std.env.finish;
  end process;
end architecture;
