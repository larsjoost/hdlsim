-- Minimal VITAL_Timing stub for the Xilinx UNISIM VHDL corpus group
-- (`unisim_VPKG.vhd` does `library IEEE_dummy; use IEEE_dummy.VITAL_Timing.all;`).
-- Vivado maps IEEE_dummy onto its bundled VITAL packages; the corpus keeps a
-- trimmed copy of just the table-symbol enum (the only part VPKG uses).
package vital_timing is
  type VitalTableSymbolType is (
    '/', '\', 'P', 'N', 'r', 'f', 'p', 'n', 'R', 'F', '^', 'v', 'E', 'A',
    'D', '*', 'X', '0', '1', '-', 'B', 'Z', 'S');
end package vital_timing;
