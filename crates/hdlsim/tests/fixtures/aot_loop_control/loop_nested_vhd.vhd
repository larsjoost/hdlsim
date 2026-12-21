entity loop_nested_vhd is
end entity;

architecture sim of loop_nested_vhd is
begin
  main : process
    variable result : natural := 0;
  begin
    outer : for i in 0 to 3 loop
      wait for 5 ns;
      inner : for j in 0 to 3 loop
        wait for 1 ns;
        if j = 1 then
          next outer;
        end if;
        result := result + 1;
      end loop;
    end loop;
    assert result = 4 and now = 28 ns
      report "FAIL nested next"
      severity failure;

    outer_exit : for i in 0 to 3 loop
      wait for 2 ns;
      for j in 0 to 3 loop
        wait for 1 ns;
        if i = 1 and j = 0 then
          exit outer_exit;
        end if;
        result := result + 10;
      end loop;
    end loop;
    assert result = 44 and now = 37 ns
      report "FAIL nested exit"
      severity failure;
    std.env.finish;
  end process;
end architecture;
