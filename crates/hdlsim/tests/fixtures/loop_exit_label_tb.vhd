-- Fixture: labeled loop-exit semantics. `exit L1` from inside a nested
-- loop must unwind both loops (LRM 1076 §10.11 — the label names the
-- enclosing loop); a regression lowered it to a plain break, which left
-- only the inner loop and hung the outer one.
entity loop_exit_label_tb is
end entity;

architecture sim of loop_exit_label_tb is
begin
  main : process
    variable both_v : natural := 0;
    variable after_v : natural := 0;
    variable plain_v : natural := 0;
  begin
    -- exit L1 from inside the nested loop: both loops end (i reaches 2).
    outer : for i in 0 to 9 loop
      both_v := i;
      for j in 0 to 9 loop
        exit outer when (i = 2);
      end loop;
    end loop;

    -- exit L1 from the outer level (inner loop already finished): the
    -- labeled exit still names the outer loop (i reaches 1).
    outer2 : for i in 0 to 9 loop
      after_v := i;
      for j in 0 to 9 loop
        null;
      end loop;
      exit outer2 when (i = 1);
    end loop;

    -- Unlabeled exit: innermost loop only (inner runs 0..1, i runs on).
    for i in 0 to 9 loop
      plain_v := plain_v + 1;
      for j in 0 to 9 loop
        exit when (j = 1);
      end loop;
    end loop;

    report "EXITLBL both=" & integer'image(both_v)
      & " after=" & integer'image(after_v)
      & " plain=" & integer'image(plain_v);
    wait;
  end process;
end architecture;
