entity report_variable_slice is
end entity;

architecture sim of report_variable_slice is
begin
  process
    variable msg : string(1 to 7);
    variable i : integer;
    variable j : integer;
  begin
    msg := "dynamic";
    i := 2;
    j := 4;
    report msg(i to j);
    std.env.finish;
  end process;
end architecture;
