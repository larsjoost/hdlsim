-- Integer-class signals without an initializer take their subtype's left
-- bound (LRM 14.4.2): `natural` 0, `positive` 1, plain `integer`
-- integer'LEFT, and `range A to/downto B` re-declares it as A. Integers
-- have no metavalue; an X default poisons every `idx <= idx + 1` counter
-- (X+1 stays X), which left the math design's log_add_log checker with a
-- stuck index and a permanently-wrong expected value.
library ieee;
use ieee.std_logic_1164.all;

entity tb is
end entity;

architecture sim of tb is
  signal cnt      : natural;
  signal cnt_pos  : positive;
  signal cnt_rng  : natural range 5 to 9;
  signal cnt_desc : natural range 7 downto 3;
  signal cnt_int  : integer;
  signal clk_i    : std_ulogic := '0';
begin
  clk_i <= not clk_i after 5 ns;

  process (clk_i)
  begin
    if rising_edge(clk_i) then
      cnt      <= cnt + 1;
      cnt_pos  <= cnt_pos + 1;
      cnt_rng  <= cnt_rng + 1;
      cnt_desc <= cnt_desc - 1;
    end if;
  end process;

  process
    variable neg32 : integer := -2147483648;
  begin
    wait for 1 ns;
    report "cnt0=" & natural'image(cnt);
    report "pos0=" & positive'image(cnt_pos);
    report "rng0=" & natural'image(cnt_rng);
    report "desc0=" & natural'image(cnt_desc);
    report "int0_neg=" & boolean'image(cnt_int = neg32);
    wait until rising_edge(clk_i);
    wait until rising_edge(clk_i);
    report "cnt2=" & natural'image(cnt);
    report "pos2=" & positive'image(cnt_pos);
    report "rng2=" & natural'image(cnt_rng);
    report "desc2=" & natural'image(cnt_desc);
    wait;
  end process;
end architecture;
