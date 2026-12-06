-- A function frame slot must never resolve as a memory-backed flat
-- signal: the element read's memory arm (tree eval and bytecode compile
-- alike) tested the memory table without checking whether the id is a
-- frame slot, so a slot whose id collided with a memory's flat id read
-- a foreign memory word instead of slicing the slot's own bits. The
-- memories are declared first (low flat ids) and the function's frame
-- is long enough to cover them; the args are all-'0' vectors while the
-- memory words are all-'1', so a foreign-word read flips the verdict.
library ieee;
use ieee.std_logic_1164.all;

entity tb_slotmem is
end entity;

architecture sim of tb_slotmem is
  type slv_t is array (natural range <>) of std_ulogic;
  type mem_t is array (0 to 3) of std_ulogic_vector(7 downto 0);

  -- Memories first: their flat ids sit low, where frame slots land.
  signal m0 : mem_t := (others => (others => '1'));
  signal m1 : mem_t := (others => (others => '1'));
  signal m2 : mem_t := (others => (others => '1'));

  -- Long frame: every arg slot is element-read, so any memory id below
  -- the frame length collides with some read.
  function all_zero(a : slv_t; b : slv_t; c : slv_t; d : slv_t)
    return boolean is
  begin
    for i in a'range loop
      if a(i) /= '0' then
        return false;
      end if;
    end loop;
    for i in b'range loop
      if b(i) /= '0' then
        return false;
      end if;
    end loop;
    for i in c'range loop
      if c(i) /= '0' then
        return false;
      end if;
    end loop;
    for i in d'range loop
      if d(i) /= '0' then
        return false;
      end if;
    end loop;
    return true;
  end function;

  signal r1, r2 : boolean := true;
begin
  main : process
    variable v1, v2 : boolean;
  begin
    v1 := all_zero("0000", "0000", "0000", "0000");
    v2 := all_zero("00", "000", "0000", "00000");
    assert v1 and v2
      report "slot element reads: " & boolean'image(v1) & " " &
             boolean'image(v2)
      severity error;
    r1 <= v1;
    r2 <= v2;
    assert v1 and v2
      report "FAIL: frame slot element reads" severity error;
    if v1 and v2 then
      report "PASS: frame slot element reads" severity note;
    end if;
    wait;
  end process;
end architecture;
