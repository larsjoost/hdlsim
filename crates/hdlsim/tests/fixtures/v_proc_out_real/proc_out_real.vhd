-- VHDL LRM 1076 §2.1.1/§2.3.1.1: a formal of mode OUT/INOUT with a scalar
-- subtype carries that subtype's value semantics — an OUT REAL formal
-- receives real values, and the body's assignments to it are real
-- assignments regardless of the surrounding design's signal kinds.
--
-- The procedure body runs on a call frame whose local slots shadow the
-- design's flat signal ids: the frame path must type an assignment target
-- from the slot's own value (the IEEE-754 marker a scalar-real formal
-- carries), not from the unrelated flat signal that happens to share the
-- small slot index.

library std;
use std.env.all;

entity proc_out_real_probe is
end entity;

architecture sim of proc_out_real_probe is
  signal done : boolean := false;
  signal step : integer := 0;
  -- Flat signal ids the frame slots share: keep the small ids integer-kind
  -- so a frame-path target that consults the flat table instead of its own
  -- slot value would mis-type a real assignment (the defect's shape).
  signal pad0 : integer := 0;
  signal acc : real := 0.0;

  -- Writes a fresh real each call and mirrors the seed so both modes of a
  -- mixed-mode call are exercised.
  procedure advance (
    seed : inout integer;
    step_real : out real) is
  begin
    seed := seed + 7;
    step_real := 1.5 * real(seed);
  end procedure;

  -- Same body with a signal-class OUT formal writing the real signal:
  -- exercises the flat-signal copy-back path, which must stay correct
  -- (the discriminator for the frame-variable path).
  procedure advance_sig (
    seed : inout integer;
    signal step_real : out real) is
  begin
    seed := seed + 7;
    step_real <= 1.5 * real(seed);
  end procedure;
begin
  main : process
    variable s1 : integer := 1;
    variable r1 : real := 0.0;
  begin
    -- R1..R3: OUT REAL into a process-local variable across zero-delay
    -- re-invocations (the reported regression shape). Each row carries the
    -- inout integer's copy-back as well.
    for k in 1 to 3 loop
      advance(s1, r1);
      report "R" & integer'image(k) & ": " & integer'image(s1)
        & " " & real'image(r1);
      wait for 0 ns;
    end loop;
    -- R4: the same procedure body through a real signal actual (the
    -- signal assignment settles in the same delta).
    advance_sig(s1, acc);
    wait for 0 ns;
    report "R4: " & real'image(acc);
    report "DONE";
    done <= true;
    finish(0);
    wait;
  end process;
end architecture;
