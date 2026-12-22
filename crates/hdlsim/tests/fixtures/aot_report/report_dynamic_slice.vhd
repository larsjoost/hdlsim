entity report_dynamic_slice is
end entity;

architecture sim of report_dynamic_slice is
begin
  process
    variable msg : string(1 to 7);
  begin
    msg := "dynamic";
    report msg(2 to 4);
    std.env.finish;
  end process;
end architecture;
