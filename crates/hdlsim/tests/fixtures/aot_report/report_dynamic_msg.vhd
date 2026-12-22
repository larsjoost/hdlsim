entity report_dynamic_msg is
end entity;

architecture sim of report_dynamic_msg is
begin
  process
    variable msg : string(1 to 7);
    variable long_msg : string(1 to 16);
  begin
    msg := "dynamic";
    report msg;
    long_msg := "abcdefghijklmnop";
    report long_msg;
    std.env.finish;
  end process;
end architecture;
