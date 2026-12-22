entity report_dynamic_concat is
end entity;

architecture sim of report_dynamic_concat is
begin
  process
    variable msg : string(1 to 7);
  begin
    msg := "dynamic";
    report msg & "!";
    std.env.finish;
  end process;
end architecture;
