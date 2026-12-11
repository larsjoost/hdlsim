#!/usr/bin/env python3
"""Seeded random VHDL fixture generator for scripts/diff-fuzz.sh.

Each generated fixture is a self-contained testbench `tb` that REPORTs a
series of `R<i>=<value>` lines and finishes. Two simulators running the
same fixture must print the same R-lines; a mismatch is a semantic
divergence.

Areas:
  arith  integer/signed/unsigned arithmetic and conv_* conversions
  ctrl   if/case/for control flow over a random variable
  conv   std_logic_vector/signed/unsigned/integer type conversions

Usage: diff_fuzz_gen.py AREA SEED OUTDIR COUNT
Writes OUTDIR/case_<i>.vhd for i in [0, COUNT).
"""

import random
import sys
from pathlib import Path

HEADER = """library ieee;
use ieee.std_logic_1164.all;
use ieee.std_logic_arith.all;
use std.env.all;

entity tb is
end entity;

architecture sim of tb is
begin
  process
    variable a, b : integer;
    variable s, t : signed(7 downto 0);
    variable u, v : unsigned(7 downto 0);
  begin
    a := {a};
    b := {b};
    s := conv_signed({s}, 8);
    t := conv_signed({t}, 8);
    u := conv_unsigned({u}, 8);
    v := conv_unsigned({v}, 8);
"""

FOOTER = """    std.env.finish;
    wait;
  end process;
end architecture;
"""


def gen_arith(rng):
    exprs = [
        'integer\'image(conv_integer(s))',
        'integer\'image(conv_integer(u))',
        'integer\'image(to_integer(s))',
        'integer\'image(to_integer(u))',
        'integer\'image(a + b)',
        'integer\'image(a - b)',
        'integer\'image(a * b)',
        'integer\'image(a / b)',
        'integer\'image(conv_integer(s + t))',
        'integer\'image(conv_integer(u + v))',
        'integer\'image(conv_integer(s * t))',
        'integer\'image(conv_integer(resize(s, 16)))',
        'integer\'image(conv_integer(resize(u, 16)))',
        'integer\'image(conv_integer(s(3 downto 0)))',
        'boolean\'image(s < t)',
        'boolean\'image(u < v)',
        'boolean\'image(s = -t)',
        'integer\'image(conv_integer(conv_signed(a, 8)))',
        'integer\'image(conv_integer(conv_unsigned(a, 8)))',
    ]
    lines = [f'    report "R{i}=" & {e};' for i, e in enumerate(rng.sample(exprs, 8))]
    return lines


def gen_ctrl(rng):
    lines = []
    lines.append('    if a < 0 then')
    lines.append('      report "R0=neg";')
    lines.append('    elsif a = 0 then')
    lines.append('      report "R0=zero";')
    lines.append('    else')
    lines.append('      report "R0=pos";')
    lines.append('    end if;')
    lines.append('    case a mod 4 is')
    for k in range(4):
        lines.append(f'      when {k} => report "R1={k}";')
    lines.append('      when others => report "R1=other";')
    lines.append('    end case;')
    lines.append('    declare')
    lines.append('      variable acc : integer := 0;')
    lines.append('    begin')
    lines.append('      for i in 0 to b mod 5 loop')
    lines.append('        acc := acc + i;')
    lines.append('      end loop;')
    lines.append('      report "R2=" & integer\'image(acc);')
    lines.append('    end;')
    lines.append('    if s < 0 then report "R3=sneg"; else report "R3=spos"; end if;')
    return lines


def gen_conv(rng):
    exprs = [
        'integer\'image(conv_integer(std_logic_vector(u)))',
        'integer\'image(conv_integer(signed(std_logic_vector(u))))',
        'integer\'image(to_integer(unsigned\'(std_logic_vector(s))))',
        'integer\'image(conv_integer(conv_std_logic_vector(a, 8)))',
        'integer\'image(conv_integer(unsigned(s)))',
        'integer\'image(conv_integer(signed(u)))',
        'std_logic_vector\'image(conv_std_logic_vector(s, 8))',
        'integer\'image(conv_integer(resize(signed(u), 12)))',
        'integer\'image(conv_integer(resize(unsigned(s), 12)))',
    ]
    return [f'    report "R{i}=" & {e};' for i, e in enumerate(rng.sample(exprs, 6))]


GENS = {"arith": gen_arith, "ctrl": gen_ctrl, "conv": gen_conv}


def main():
    if len(sys.argv) != 5:
        sys.exit(__doc__)
    area, seed, outdir, count = sys.argv[1], int(sys.argv[2]), sys.argv[3], int(sys.argv[4])
    if area not in GENS:
        sys.exit(f"unknown area {area!r}; choose from {sorted(GENS)}")
    out = Path(outdir)
    out.mkdir(parents=True, exist_ok=True)
    for i in range(count):
        rng = random.Random(seed * 100003 + i)
        vals = dict(
            a=rng.randint(-300, 300),
            b=rng.randint(1, 50),
            s=rng.randint(-128, 127),
            t=rng.randint(-128, 127),
            u=rng.randint(0, 255),
            v=rng.randint(0, 255),
        )
        body = GENS[area](rng)
        text = HEADER.format(**vals) + "\n".join(body) + "\n" + FOOTER
        (out / f"case_{i}.vhd").write_text(text)


if __name__ == "__main__":
    main()
